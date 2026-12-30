/** A backup with something of everything, and what Rust says about it, for tests. */
import { act } from "@testing-library/react";

import {
  events,
  type FoundBackupDto,
  type InstallStage,
  type JobFinished,
  type OpenedBackupDto,
  type ProgramsInstalledDto,
  type RestoreActionsDto,
  type RestoreFindingDto,
  type RestoreOptionsDto,
  type RestorePlanDto,
} from "../../bindings";
import { cmdError, settled, type Answers } from "../../test-backend";

export const OPENING = "33333333-0000-4000-8000-000000000003";
export const INSTALLING = "44444444-0000-4000-8000-000000000004";

export const ZIP = "E:\\Backups\\SaveKeeper-DESKTOP-01-20261225-1420.zip";
export const AGE = "E:\\SaveKeeper-DESKTOP-01-20260903-1010.zip.age";

export const FOUND: FoundBackupDto[] = [
  {
    path: ZIP,
    size: 4.1 * 1024 ** 3,
    encrypted: false,
    finished_at: "2026-12-25T14:20:00",
    machine: "DESKTOP-01",
    status: "complete",
  },
  {
    path: AGE,
    size: 3.8 * 1024 ** 3,
    encrypted: true,
    finished_at: "2026-09-03T10:10:00",
    machine: null,
    status: null,
  },
];

export const OPENED: OpenedBackupDto = {
  path: ZIP,
  backup_id: "55555555-0000-4000-8000-000000000005",
  finished_at: "2026-12-25T14:20:00",
  machine: "DESKTOP-01",
  status: "complete",
};

/** Numbers of files; a file has 1 MB. */
export function actions(
  files: Partial<Record<Exclude<keyof RestoreActionsDto, "links">, number>>,
): RestoreActionsDto {
  const count = (number = 0) => ({ files: number, bytes: number * 1024 ** 2 });
  return {
    create: count(files.create),
    overwrite: count(files.overwrite),
    rename: count(files.rename),
    skip: count(files.skip),
    identical: count(files.identical),
    failed: count(files.failed),
    links: 0,
  };
}

/** A game with four new files. */
export function finding(id: string, more: Partial<RestoreFindingDto> = {}): RestoreFindingDto {
  return {
    id,
    title: id,
    category: "game_save",
    app: null,
    size: 28 * 1024 ** 2,
    saved: "complete",
    status: { kind: "ready" },
    restorable: true,
    selected: true,
    target: `C:\\Users\\Max\\${id}`,
    suggested: null,
    is_registry: false,
    registry: null,
    strategy: "skip",
    actions: actions({ create: 4 }),
    conflicts: 0,
    ...more,
  };
}

/** Without a program for it. */
export function homeless(id: string, app = "Steam"): RestoreFindingDto {
  return finding(id, {
    status: { kind: "unresolved", reason: { kind: "program_missing", app } },
    restorable: false,
    selected: false,
    target: null,
    suggested: "D:\\Games",
    actions: actions({}),
  });
}

export function plan(
  findings: RestoreFindingDto[],
  more: Partial<RestorePlanDto> = {},
): RestorePlanDto {
  const replaced = findings.reduce((sum, it) => sum + it.actions.overwrite.files, 0);
  return {
    findings,
    programs: null,
    wifi: null,
    drivers: null,
    unsaved: [],
    by_hand: [],
    // The page counts by itself; only the replaced files and their folder come from here.
    totals: {
      findings: findings.length,
      files: 1,
      bytes: 1,
      replaced,
      old_files: replaced > 0 ? ["C:\\.savekeeper-restore-backup"] : [],
    },
    warnings: [],
    ...more,
  };
}

export const PROGRAMS: NonNullable<RestorePlanDto["programs"]> = {
  packages: [
    { id: "Valve.Steam", installed: false },
    { id: "OBSProject.OBSStudio", installed: false },
    { id: "7zip.7zip", installed: true },
  ],
  manual: [{ name: "Old Tool", publisher: "Somebody", version: "1.2" }],
  damaged: false,
  manual_damaged: false,
  winget: "ready",
};

/** The plan of the tests that need nothing special. */
export const PLAN = plan(
  [
    finding("elden", { title: "ELDEN RING" }),
    finding("hades", { title: "Hades" }),
    homeless("shots"),
  ],
  { programs: PROGRAMS },
);

/** A backend that opens `ZIP` and makes `made` of whatever is chosen. */
export const restoring = (made: unknown = PLAN): Answers => ({
  find_backups: FOUND,
  restore_open: OPENING,
  restore_plan: made,
  restore_install_programs: INSTALLING,
  restore_conflicts: [],
});

export async function endJob(
  kind: "restore_open" | "restore_programs",
  outcome: JobFinished["outcome"] = "ok",
  code?: string,
): Promise<void> {
  const job = kind === "restore_open" ? OPENING : INSTALLING;
  const error = code === undefined ? null : cmdError(code);
  await act(() => events.skJobFinished.emit({ job, kind, outcome, error }));
  await settled();
}

/** The backup is open. */
export async function opened(more: Partial<OpenedBackupDto> = {}): Promise<void> {
  await act(() =>
    events.skRestoreOpened.emit({ job: OPENING, backup: { ...OPENED, ...more } }),
  );
  await endJob("restore_open");
}

export async function stage(id: string, now: InstallStage): Promise<void> {
  await act(() =>
    events.skEvent.emit({
      job: INSTALLING,
      kind: "restore_programs",
      event: { type: "program_install", id, stage: now },
    }),
  );
}

/** The installation ends: the result comes first. */
export async function installed(result: Partial<ProgramsInstalledDto>): Promise<void> {
  const programs = result.programs ?? [];
  const all: ProgramsInstalledDto = {
    outcome: "finished",
    error: null,
    installed: programs.filter((it) => /installed/.test(it.result)).length,
    programs,
    ...result,
  };
  await act(() => events.skRestoreProgramsFinished.emit({ job: INSTALLING, result: all }));
  await endJob("restore_programs", all.outcome === "finished" ? "ok" : "cancelled");
}

export const options = (args: unknown) => (args as { options: RestoreOptionsDto }).options;
