/** Opening a backup, its plan and its programs (SPEC-13 §4.7, steps 1 and 2). */
import { queryOptions } from "@tanstack/react-query";

import {
  commands,
  type FindingId,
  type JobEvent,
  type JobFinished,
  type RestoreOpened,
  type RestoreProgramsFinished,
  type RestoreStateDto,
  type RestoreStrategyDto,
} from "../bindings";
import { arrived, dependsOnOutside, lacking } from "../lib/restore/plan";
import { useAppStore, type AppStore } from "../store/app";
import {
  fromOptions,
  NO_BACKUP,
  NO_CHOICE,
  NO_EXTRAS,
  toOptions,
  useRestoreStore,
  type Installing,
  type RestoreChoice,
  type RestoreExtras,
  type RestoreStore,
} from "../store/restore";
import { isCmdError } from "./errors";
import { whenListening } from "./events";
import { drivesQuery, queryClient } from "./queries";

const get = () => useRestoreStore.getState();
type Change = Partial<RestoreStore>;
const set = (change: Change | ((state: RestoreStore) => Change)) => {
  useRestoreStore.setState(change);
};

/** Grows when somebody wants to know what is on the drives now. */
let looks = 0;

/**
 * The backups on the drives. A look takes up to half a minute, and two never run together: if
 * another one is wanted meanwhile, e.g. because a drive was plugged in, it comes after this one.
 */
export const foundBackupsQuery = queryOptions({
  queryKey: ["found-backups"],
  queryFn: async () => {
    for (;;) {
      const asked = looks;
      const found = await commands.findBackups();
      if (asked === looks) {
        return found;
      }
    }
  },
});

/** Looks at the drives again. */
export function findAgain(): void {
  looks += 1;
  const { queryKey } = foundBackupsQuery;
  void queryClient.invalidateQueries({ queryKey }, { cancelRefetch: false });
  // They tell whether a backup is gone with its drive.
  void queryClient.invalidateQueries({ queryKey: drivesQuery.queryKey }, { cancelRefetch: false });
}

/** Calls that open and close the backup, one after another: their order would not be certain. */
let last: Promise<unknown> = Promise.resolve();
function inTurn<T>(call: () => Promise<T>): Promise<T> {
  const next = last.then(call);
  last = next.catch(() => undefined);
  return next;
}

/** Events that nobody has taken: they may come before the answer that tells which job it is. */
let opened: RestoreOpened | undefined;
let finished: RestoreProgramsFinished | undefined;
let ended: JobFinished | undefined;

/**
 * Opens the backup at `path`. Not a mutation of React Query: that would keep the password in its
 * cache (SPEC-11 §4.8). An error is in the store.
 */
export async function openBackup(path: string, password: string | null): Promise<void> {
  if (get().opening) {
    return;
  }
  const opening = { job: undefined, path };
  opened = undefined;
  ended = undefined;
  set({ ...NO_BACKUP, path, opening });
  const isWanted = () => get().opening === opening;
  try {
    await whenListening();
    if (!isWanted()) {
      return;
    }
    const job = await inTurn(() => commands.restoreOpen(path, password));
    // Who has left meanwhile has closed it: `closeBackup` comes after this call in Rust.
    if (isWanted()) {
      beginOpening(job, path);
    }
  } catch (error) {
    if (isWanted()) {
      set({ opening: undefined, openError: error });
    }
  }
}

function beginOpening(job: string, path: string): void {
  set({ path, opening: { job, path } });
  useAppStore.setState({ activeJob: { id: job, kind: "restore_open" } });
  if (opened?.job === job) {
    takeOpened(opened);
  }
  if (ended?.job === job) {
    takeRestoreEnd(ended);
  }
}

/** `sk://restore-opened`. */
export function takeOpened(event: RestoreOpened): void {
  opened = event;
  if (get().opening?.job === event.job) {
    opened = undefined;
    set({ ...NO_BACKUP, backup: event.backup, outdated: true, extrasOf: event.backup.backup_id });
  }
}

/** `sk://event`: a program got to another stage. */
export function takeProgramStage({ job, kind, event }: JobEvent): void {
  const { installing } = get();
  if (kind !== "restore_programs" || event.type !== "program_install" || installing?.job !== job) {
    return;
  }
  const { id, stage } = event;
  set({
    installing: {
      job,
      programs: installing.programs.map((it) => (it.id === id ? { id, stage } : it)),
    },
  });
}

/** `sk://restore-programs-finished`. */
export function takePrograms(event: RestoreProgramsFinished): void {
  finished = event;
  const { installing, extras } = get();
  if (installing?.job !== event.job) {
    return;
  }
  finished = undefined;
  const here = arrived(event.result);
  set((state) => ({
    installed: event.result,
    arrived: new Set([...state.arrived, ...here]),
    extras: {
      ...extras,
      programs: Object.fromEntries(
        Object.entries(extras.programs).filter(([id]) => !here.includes(id)),
      ),
    },
  }));
}

/** `sk://job-finished`. */
export function takeRestoreEnd(end: JobFinished): void {
  if (end.kind !== "restore_open" && end.kind !== "restore_programs") {
    return;
  }
  ended = end;
  if (useAppStore.getState().activeJob?.id === end.job) {
    useAppStore.setState({ activeJob: undefined });
  }
  const { opening, installing, installed, backup } = get();
  if (opening?.job === end.job) {
    ended = undefined;
    set({ opening: undefined, openError: end.error ?? undefined });
  } else if (installing?.job === end.job) {
    ended = undefined;
    set({ installing: undefined, installError: installed ? undefined : (end.error ?? undefined) });
    planSoon(0);
  } else if (backup && end.outcome === "ok" && end.kind === "restore_open") {
    ended = undefined;
    // The first plan: the place of the opening is free from now on.
    planSoon(0);
  }
}

/** How long the user has to go on choosing before the plan is made again. */
const PAUSE_MS = 400;

let timer: ReturnType<typeof setTimeout> | undefined;
let plans = 0;

/** Asks for a plan of what is chosen then. */
export function planSoon(delay = PAUSE_MS): void {
  const { backup } = get();
  clearTimeout(timer);
  plans += 1;
  set({ outdated: true });
  timer = setTimeout(() => {
    // During an installation there is no plan: it follows at the end.
    if (backup && get().backup === backup && get().installing?.job === undefined) {
      void makePlan();
    }
  }, delay);
}

async function makePlan(): Promise<void> {
  plans += 1;
  const asked = plans;
  set({ planError: undefined });
  try {
    const plan = await commands.restorePlan(toOptions(get().choice));
    if (asked !== plans) {
      return;
    }
    set(({ lacking: before }) => ({
      plan,
      outdated: false,
      ...(before && { gained: before.size - countLacking(plan, before), lacking: undefined }),
    }));
  } catch (error) {
    // `cancelled`: another plan, an installation or the end of the restore came instead.
    if (asked === plans && !(isCmdError(error) && error.code === "cancelled")) {
      set({ planError: error });
    }
  }
}

function countLacking(plan: Parameters<typeof lacking>[0], before: ReadonlySet<FindingId>): number {
  const now = lacking(plan);
  return [...before].filter((id) => now.has(id)).length;
}

/** The user is back in the window: they may have closed a program or plugged in a drive. */
export function planAfterReturn(): void {
  const { plan, planError, outdated, installing, asking, started } = get();
  const busy = installing !== undefined || asking || started;
  if (!busy && (planError !== undefined || (plan && !outdated && dependsOnOutside(plan)))) {
    planSoon(0);
  }
}

/** Another choice: the page counts at once, the plan follows after a pause. */
function choose(change: (choice: RestoreChoice) => Partial<RestoreChoice>): void {
  set(({ choice }) => ({ choice: { ...choice, ...change(choice) }, asking: false }));
  planSoon();
}

/** The user wants these findings back, or does not. */
export function want(ids: FindingId[], wanted: boolean): void {
  choose(({ excluded }) => {
    const next = new Set(excluded);
    for (const id of ids) {
      if (wanted) {
        next.delete(id);
      } else {
        next.add(id);
      }
    }
    return { excluded: next };
  });
}

export function setStrategy(strategy: RestoreStrategyDto): void {
  choose(() => ({ strategy }));
}

/** `undefined`: as for all. */
export function setStrategyOf(id: FindingId, strategy: RestoreStrategyDto | undefined): void {
  choose(({ strategies }) => {
    const next = new Map(strategies);
    if (strategy) {
      next.set(id, strategy);
    } else {
      next.delete(id);
    }
    return { strategies: next };
  });
}

/** Another place for a finding; `undefined`: the one of the backup. Who picks one wants it back. */
export function setFolder(id: FindingId, folder: string | undefined): void {
  choose(({ folders, desktop, excluded }) => {
    const next = new Map([...folders].filter(([it]) => it !== id));
    if (folder === undefined) {
      return { folders: next, desktop: new Map([...desktop].filter(([it]) => it !== id)) };
    }
    next.set(id, folder);
    return { folders: next, excluded: new Set([...excluded].filter((it) => it !== id)) };
  });
}

/** All these findings go to the desktop, into folders with these names. */
export function putOnDesktop(findings: { id: FindingId; name: string }[]): void {
  choose(({ folders, desktop, excluded }) => {
    const ids = new Set(findings.map(({ id }) => id));
    return {
      // A picked folder would win.
      folders: new Map([...folders].filter(([id]) => !ids.has(id))),
      excluded: new Set([...excluded].filter((id) => !ids.has(id))),
      desktop: new Map([...desktop, ...findings.map(({ id, name }) => [id, name] as const)]),
    };
  });
}

export function setExtras(change: Partial<RestoreExtras>): void {
  set(({ extras }) => ({ extras: { ...extras, ...change }, asking: false }));
}

/** Installs programs with winget; the user has agreed to it. */
export async function installPrograms(ids: string[]): Promise<void> {
  const programs = ids.map((id) => ({ id, stage: null }));
  const installing: Installing = { job: undefined, programs };
  finished = undefined;
  ended = undefined;
  set({
    installing,
    installError: undefined,
    installed: undefined,
    gained: 0,
    asking: false,
  });
  const isWanted = () => get().installing === installing;
  try {
    await whenListening();
    // Rust installs programs of the last plan only.
    await planReady();
    if (!isWanted()) {
      return;
    }
    const job = await commands.restoreInstallPrograms(ids);
    if (isWanted()) {
      // A plan that is on its way is not wanted any more.
      clearTimeout(timer);
      plans += 1;
      const { plan } = get();
      set({
        installStarted: true,
        lacking: plan && lacking(plan),
        outdated: true,
        planError: undefined,
      });
      beginInstalling(job, programs);
    }
  } catch (error) {
    if (isWanted()) {
      set({ installing: undefined, installError: error });
    }
  }
}

/** Resolves when the plan is about the choice of now, or when there will be none. */
function planReady(): Promise<void> {
  const isReady = () => {
    const { outdated, planError, backup } = get();
    return !outdated || planError !== undefined || !backup;
  };
  return new Promise((resolve) => {
    if (isReady()) {
      resolve();
      return;
    }
    const stop = useRestoreStore.subscribe(() => {
      if (isReady()) {
        stop();
        resolve();
      }
    });
  });
}

function beginInstalling(job: string, programs: Installing["programs"]): void {
  set({ installing: { job, programs } });
  useAppStore.setState({ activeJob: { id: job, kind: "restore_programs" } });
  // It may have ended before the answer came.
  replayInstallation(job);
}

function replayInstallation(job: string): void {
  if (finished?.job === job) {
    takePrograms(finished);
  }
  if (ended?.job === job) {
    takeRestoreEnd(ended);
  }
}

/**
 * «Restore», after the question about replacing files. T-13-12 calls `restore_apply` here and
 * shows the steps 3 and 4 instead of the placeholder (`screens/Restore/index.tsx`).
 */
export function startRestore(): void {
  set({ asking: false, started: true });
}

/** Back from the placeholder of step 3. */
export function backToPlan(): void {
  set({ started: false });
}

/** Another backup: back to step 1. */
export function closeBackup(): void {
  const { backup, opening } = get();
  clearTimeout(timer);
  plans += 1;
  set(NO_BACKUP);
  if (opening && useAppStore.getState().activeJob?.kind === "restore_open") {
    useAppStore.setState({ activeJob: undefined });
  }
  if (backup || opening) {
    closeInRust();
  }
}

function closeInRust(): void {
  inTurn(() => commands.restoreClose()).catch((error: unknown) => {
    // The next backup that is opened closes this one.
    console.error(error);
  });
}

const isShown = ({ screen, back }: AppStore) => [screen, ...back].includes("restore");

// The backup is open only as long as the screen; on the way to the Journal and back it stays.
useAppStore.subscribe((now, before) => {
  if (isShown(before) && !isShown(now)) {
    closeBackup();
    set({ path: undefined });
  }
});

/** The restore of a page that was reloaded. */
export async function reopenRestore(): Promise<void> {
  const state = await commands.getRestoreState();
  const { screen, activeJob, go } = useAppStore.getState();
  const { backup, opening } = get();
  if (!state || activeJob || screen !== "welcome" || backup || opening) {
    return;
  }
  go("restore");
  if (state.opening) {
    beginOpening(state.opening.job, state.opening.path);
  } else if (state.backup) {
    reopen(state, state.backup);
  }
}

function reopen(
  { options, installing, installed, install_started }: RestoreStateDto,
  backup: NonNullable<RestoreStateDto["backup"]>,
): void {
  const { extras, extrasOf } = get();
  set({
    ...NO_BACKUP,
    path: backup.path,
    backup,
    outdated: true,
    choice: options ? fromOptions(options) : NO_CHOICE,
    installed: installed ?? undefined,
    installStarted: install_started,
    arrived: new Set(installed ? arrived(installed) : []),
    extras: extrasOf === backup.backup_id ? extras : NO_EXTRAS,
    extrasOf: backup.backup_id,
  });
  if (!installing) {
    planSoon(0);
    return;
  }
  beginInstalling(installing.job, installing.programs);
}
