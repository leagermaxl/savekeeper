import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";

import type { CollectorToggles, DriveInfo, LlmMode, ScanOptionsDto } from "../bindings";

/** What the user has changed on the start screen for the next scan. */
export interface ScanChoice {
  collectors: CollectorToggles;
  /** Drives by [`driveKey`]; the others have the default mark. */
  drives: Record<string, boolean>;
  /** `undefined`: as in the config. */
  llm: LlmMode | undefined;
}

export interface ScanChoiceStore extends ScanChoice {
  /** Options of the last scan that was started, for «Try again». */
  lastOptions: ScanOptionsDto | undefined;

  setCollector: (name: keyof CollectorToggles, on: boolean) => void;
  setDrive: (drive: DriveInfo, on: boolean) => void;
  setLlm: (mode: LlmMode) => void;
  /** Forgets the marks of the drives that are gone: one that comes back is a new one. */
  keepDrives: (present: DriveInfo[]) => void;
  /** Back to the defaults. */
  reset: () => void;
}

/** What is searched if the user has changed nothing. */
export const DEFAULT_CHOICE: ScanChoice = {
  collectors: { rules: true, games: true, system: true, heuristics: true },
  drives: {},
  llm: undefined,
};

/** Another disk under the same letter is another drive. */
export function driveKey({ letter, volume_serial }: DriveInfo): string {
  return `${letter}:${String(volume_serial)}`;
}

/**
 * The choice is valid for one scan and never gets into the config (SPEC-11 §4.15). It survives a
 * reload of the page, but not the end of the program.
 */
export const useScanChoice = create<ScanChoiceStore>()(
  persist(
    (set) => ({
      ...DEFAULT_CHOICE,
      lastOptions: undefined,

      setCollector: (name, on) => {
        set(({ collectors }) => ({ collectors: { ...collectors, [name]: on } }));
      },
      setDrive: (drive, on) => {
        set(({ drives }) => ({ drives: { ...drives, [driveKey(drive)]: on } }));
      },
      setLlm: (llm) => {
        set({ llm });
      },
      keepDrives: (present) => {
        const keys = new Set(present.map(driveKey));
        set(({ drives }) => ({
          drives: Object.fromEntries(Object.entries(drives).filter(([key]) => keys.has(key))),
        }));
      },
      reset: () => {
        set(DEFAULT_CHOICE);
      },
    }),
    { name: "scan-choice", version: 1, storage: createJSONStorage(() => sessionStorage) },
  ),
);
