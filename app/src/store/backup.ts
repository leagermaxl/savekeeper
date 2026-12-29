import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";

import type {
  BackupFinished,
  BackupLocked,
  BackupPhase,
  BackupResultDto,
  Event,
  JobEvent,
  JobFinished,
  LockedAppDto,
  LockedRetryDto,
} from "../bindings";
import type { SetupChoice } from "../screens/Backup/choice";
import { useAppStore, type AppStore } from "./app";

export type Numbers = Extract<Event, { type: "backup_progress" }>;

/** Numbers and when they came (`performance.now()`). */
interface Measured {
  at: number;
  numbers: Numbers;
}

/** The running phase. Its speed is counted from the first numbers: they go on from the last one. */
export interface PhaseProgress {
  phase: BackupPhase;
  startedAt: number;
  first: Measured | undefined;
  last: Measured | undefined;
}

/** The files the backup waits for. */
export interface Locked {
  apps: LockedAppDto[];
  /** What came of the last «Try again». */
  retried: LockedRetryDto | null;
  /** The user has answered, and there is nothing new yet. */
  answered: boolean;
}

/** What the settings have said about the backup: only that is not in its events. */
export interface Plan {
  verify: boolean;
  encrypt: boolean;
}

/** The running backup or the last one. */
export interface Backup {
  job: string;
  /** `undefined` until `start_backup` has answered. */
  plan: Plan | undefined;
  /** Phases that have begun. */
  seen: BackupPhase[];
  progress: PhaseProgress | undefined;
  locked: Locked | undefined;
  /** `undefined` while it is running. */
  result: BackupResultDto | undefined;
}

export interface BackupStore {
  backup: Backup | undefined;
  /** The backup that ended last: its end may come before `start_backup` answers. */
  ended: JobFinished | undefined;
  /**
   * The settings of the last backup for «Try again», or of the next one while the Journal is over
   * them; without the password.
   */
  choice: SetupChoice | undefined;
  /** This page waits for the answer of `start_backup`. */
  starting: boolean;

  /** `sk://event`. */
  takeEvent: (event: JobEvent) => void;
  /** `sk://backup-locked`. */
  takeLocked: (locked: BackupLocked) => void;
  /** `sk://backup-finished`. */
  takeResult: (finished: BackupFinished) => void;
  /** `sk://job-finished`. */
  finish: (end: JobFinished) => void;
  /** `start_backup` has answered. */
  begin: (job: string, plan: Plan, choice: SetupChoice) => void;
  /** The user has answered about the locked files, or the answer was not taken. */
  setAnswered: (answered: boolean) => void;
  /** Opens the backup of a page that was reloaded. Returns its id if there is one. */
  reopen: () => string | undefined;
  /** What Rust says about the backup of `reopen`; events that have come meanwhile are newer. */
  restore: (result: BackupResultDto | null, apps: LockedAppDto[] | null) => void;
}

/** After these phases nothing waits for the user any more. */
const NOT_WAITING: BackupPhase[] = ["verify", "encrypt", "check_encrypted", "finish"];

export const useBackupStore = create<BackupStore>()(
  persist(
    (set, get) => {
      /** Changes the backup `job`; one that nobody knows yet has just begun. */
      const update = (job: string, change: (backup: Backup) => Partial<Backup>) => {
        set(({ backup }) => {
          const now = backup?.job === job ? backup : newBackup(job);
          return { backup: { ...now, ...change(now) } };
        });
      };
      const settle = (end: JobFinished) => {
        update(end.job, ({ result }) => ({
          result: result ?? withoutResult(end),
          locked: undefined,
        }));
        useAppStore.setState({ activeJob: undefined });
        useAppStore.getState().replace("backup-progress", "summary");
      };
      const isOpen = (job: string) => {
        const { activeJob } = useAppStore.getState();
        return activeJob?.kind === "backup" && activeJob.id === job;
      };
      const open = (job: string) => {
        useAppStore.setState({ activeJob: { id: job, kind: "backup" } });
        useAppStore.getState().go("backup-progress");
      };
      /**
       * Opens a backup that no answer will open: the page that has started it was reloaded before
       * the answer came.
       */
      const adopt = (job: string) => {
        if (!get().starting && !useAppStore.getState().activeJob && get().ended?.job !== job) {
          open(job);
        }
      };

      return {
        backup: undefined,
        ended: undefined,
        choice: undefined,
        starting: false,

        takeEvent: ({ job, kind, event }) => {
          // A restore that copies drivers sends the same progress.
          if (kind !== "backup") {
            return;
          }
          if (event.type === "backup_phase_started") {
            const { phase } = event;
            adopt(job);
            update(job, ({ seen, locked }) => ({
              seen: seen.includes(phase) ? seen : [...seen, phase],
              progress: { phase, startedAt: performance.now(), first: undefined, last: undefined },
              locked: NOT_WAITING.includes(phase) ? undefined : locked,
            }));
          } else if (event.type === "backup_progress") {
            const at = performance.now();
            const measured = { at, numbers: event };
            adopt(job);
            update(job, ({ progress, seen }) => {
              // The page was reloaded in the middle of the phase. If it has missed even its
              // name, it was most likely the longest one; the next phase puts it right.
              const phase = progress?.phase ?? seen.at(-1) ?? "files";
              const now = progress ?? { phase, startedAt: at, first: undefined, last: undefined };
              return {
                seen: seen.includes(phase) ? seen : [...seen, phase],
                progress: { ...now, first: now.first ?? measured, last: measured },
              };
            });
          }
        },
        takeLocked: ({ job, apps, retried }) => {
          adopt(job);
          update(job, () => ({ locked: { apps, retried, answered: false } }));
        },
        takeResult: ({ job, result }) => {
          adopt(job);
          update(job, () => ({ result }));
        },
        finish: (end) => {
          if (end.kind !== "backup") {
            return;
          }
          set({ ended: end });
          if (isOpen(end.job)) {
            settle(end);
          }
        },
        begin: (job, plan, choice) => {
          update(job, () => ({ plan }));
          set({ choice, starting: false });
          open(job);
          const { ended } = get();
          if (ended?.job === job) {
            settle(ended);
          }
        },
        setAnswered: (answered) => {
          set(({ backup }) =>
            backup?.locked ? { backup: { ...backup, locked: { ...backup.locked, answered } } } : {},
          );
        },
        reopen: () => {
          const { backup, ended } = get();
          // Its events may have opened it already.
          if (!backup || (useAppStore.getState().activeJob && !isOpen(backup.job))) {
            return undefined;
          }
          open(backup.job);
          if (ended?.job === backup.job) {
            settle(ended);
            return undefined;
          }
          return backup.job;
        },
        restore: (result, apps) => {
          const { backup } = get();
          if (!backup || !isOpen(backup.job)) {
            return;
          }
          if (result) {
            const { job } = backup;
            update(job, () => ({ result }));
            settle({ job, kind: "backup", outcome: "ok", error: null });
          } else if (apps && !backup.locked && !backup.progress) {
            update(backup.job, () => ({ locked: { apps, retried: null, answered: false } }));
          }
        },
      };
    },
    {
      name: "backup",
      version: 1,
      storage: createJSONStorage(() => sessionStorage),
      // Neither the numbers nor the result: Rust still has it. Paths stay out of the storage.
      partialize: ({ backup }) => ({
        backup: backup && { ...newBackup(backup.job), plan: backup.plan, seen: backup.seen },
      }),
    },
  ),
);

function newBackup(job: string): Backup {
  return {
    job,
    plan: undefined,
    seen: [],
    progress: undefined,
    locked: undefined,
    result: undefined,
  };
}

/** The backup has crashed so badly that nobody has told more. */
function withoutResult({ outcome, error }: JobFinished): BackupResultDto {
  return {
    outcome: outcome === "cancelled" ? "cancelled" : "failed",
    error,
    path: null,
    unencrypted_copy: null,
    leftovers: [],
    has_report: false,
    archive: false,
    verified: false,
    encrypted: false,
    findings: 0,
    bytes: 0,
    not_saved: [],
    not_saved_total: 0,
    drivers_missing: true,
  };
}

const isShown = ({ screen, back }: AppStore) =>
  [screen, ...back].some((it) => it === "summary" || it === "backup-progress");

// The way back from the Journal to the settings of a backup is gone, and so are their choices.
// But if a backup has begun meanwhile, they are its own: «Try again» needs them.
useAppStore.subscribe((now, before) => {
  const wasOver = before.screen === "journal" && before.back.includes("backup-setup");
  const begun = now.screen === "backup-progress";
  if (wasOver && !begun && ![now.screen, ...now.back].includes("backup-setup")) {
    useBackupStore.setState({ choice: undefined });
  }
});

// The summary is only shown once: after it the backup is forgotten, also by a reloaded page.
useAppStore.subscribe((now, before) => {
  if (isShown(before) && !isShown(now)) {
    useBackupStore.setState((state) => ({
      backup: undefined,
      choice: now.screen === "backup-setup" ? state.choice : undefined,
    }));
  }
});
