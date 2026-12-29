import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";

import type {
  FindingId,
  InstallStage,
  OpenedBackupDto,
  ProgramsInstalledDto,
  RestoreOptionsDto,
  RestorePlanDto,
  RestoreStrategyDto,
} from "../bindings";

/** What the user has chosen for the plan (`RestoreOptionsDto`). */
export interface RestoreChoice {
  excluded: ReadonlySet<FindingId>;
  strategy: RestoreStrategyDto;
  /** Findings with a strategy of their own. */
  strategies: ReadonlyMap<FindingId, RestoreStrategyDto>;
  /** Folders the user has picked. */
  folders: ReadonlyMap<FindingId, string>;
  /** Findings that go to the desktop, with the names of their folders there. */
  desktop: ReadonlyMap<FindingId, string>;
}

/** What is chosen without a plan. It is the only part that this page keeps for a reload. */
export interface RestoreExtras {
  /** Programs to install that the user has marked or unmarked, by their ids. */
  programs: Record<string, boolean>;
  wifi: boolean;
  drivers: boolean;
}

export interface Opening {
  /** `undefined` until `restore_open` has answered. */
  job: string | undefined;
  path: string;
}

export interface Installing {
  /** `undefined` until `restore_install_programs` has answered. */
  job: string | undefined;
  /** In the order of the installation; `null`: its turn has not come. */
  programs: { id: string; stage: InstallStage | null }[];
}

/** The steps 1 and 2 of a restore (SPEC-13 §4.7). `api/restore.ts` changes it. */
export interface RestoreStore {
  /** The backup that was opened last: it is chosen in the list of step 1. */
  path: string | undefined;
  opening: Opening | undefined;
  openError: unknown;

  /** The open backup: with it the screen is at step 2. */
  backup: OpenedBackupDto | undefined;
  choice: RestoreChoice;
  /** The last plan; it is shown until the next one comes. */
  plan: RestorePlanDto | undefined;
  /** `plan` is not about `choice` or about the programs of now. */
  outdated: boolean;
  /** Why there is no new plan. */
  planError: unknown;

  installing: Installing | undefined;
  /** What came of the last installation. */
  installed: ProgramsInstalledDto | undefined;
  /** It has not started, or it has crashed. */
  installError: unknown;
  /** Rust has started one for this backup: the computer may be changed, however it ended. */
  installStarted: boolean;
  /** Programs that all installations of this backup have brought or found. */
  arrived: ReadonlySet<string>;
  /** Findings that had no place before the installation, until the plan after it comes. */
  lacking: ReadonlySet<FindingId> | undefined;
  /** How many of them have one now. */
  gained: number;

  extras: RestoreExtras;
  /** The backup of `extras`. */
  extrasOf: string | undefined;

  /** The question about replacing files is open. */
  asking: boolean;
  /** The user has pressed «Restore». */
  started: boolean;
}

export const NO_CHOICE: RestoreChoice = {
  excluded: new Set(),
  strategy: "skip",
  strategies: new Map(),
  folders: new Map(),
  desktop: new Map(),
};

export const NO_EXTRAS: RestoreExtras = { programs: {}, wifi: true, drivers: false };

/** Everything about one backup: a new one begins with it. */
export const NO_BACKUP = {
  opening: undefined,
  openError: undefined,
  backup: undefined,
  choice: NO_CHOICE,
  plan: undefined,
  outdated: false,
  planError: undefined,
  installing: undefined,
  installed: undefined,
  installError: undefined,
  installStarted: false,
  arrived: new Set<string>(),
  lacking: undefined,
  gained: 0,
  extras: NO_EXTRAS,
  extrasOf: undefined,
  asking: false,
  started: false,
} satisfies Partial<RestoreStore>;

export const useRestoreStore = create<RestoreStore>()(
  persist((): RestoreStore => ({ ...NO_BACKUP, path: undefined }), {
    name: "restore",
    version: 1,
    storage: createJSONStorage(() => sessionStorage),
    // Rust has the rest. Paths and titles stay out of the storage.
    partialize: ({ extras, extrasOf }) => ({ extras, extrasOf }),
  }),
);

export function toOptions(choice: RestoreChoice): RestoreOptionsDto {
  return {
    excluded: [...choice.excluded],
    strategy: choice.strategy,
    strategies: [...choice.strategies].map(([id, strategy]) => ({ id, strategy })),
    folders: [...choice.folders].map(([id, folder]) => ({ id, folder })),
    to_desktop: [...choice.desktop].map(([id, name]) => ({ id, name })),
  };
}

export function fromOptions(options: RestoreOptionsDto): RestoreChoice {
  return {
    excluded: new Set(options.excluded),
    strategy: options.strategy,
    strategies: new Map(options.strategies.map(({ id, strategy }) => [id, strategy])),
    folders: new Map(options.folders.map(({ id, folder }) => [id, folder])),
    desktop: new Map(options.to_desktop.map(({ id, name }) => [id, name])),
  };
}

/** Whether the program is on this computer, as far as it is known. */
export function isThere({ id, installed }: { id: string; installed: boolean }): boolean {
  return installed || useRestoreStore.getState().arrived.has(id);
}
