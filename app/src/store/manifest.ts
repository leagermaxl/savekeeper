import { create } from "zustand";

import type { JobFinished, ManifestOutcome, ManifestUpdated } from "../bindings";

/**
 * The update of the game database. It is not `activeJob`: it may run beside another job, and a
 * scan that starts stops it.
 */
export interface ManifestStore {
  /** The update that is running. */
  job: string | undefined;
  /** What came of the last one. */
  outcome: ManifestOutcome | undefined;
  /** The one that ended last: its end may come before `update_manifest` answers. */
  ended: string | undefined;

  /** The user has asked for an update. */
  ask: () => void;
  /** `update_manifest` has answered. */
  begin: (job: string) => void;
  /** `sk://manifest-updated`. */
  takeOutcome: (update: ManifestUpdated) => void;
  /** `sk://job-finished`. */
  finish: (end: JobFinished) => void;
}

export const useManifestStore = create<ManifestStore>()((set) => ({
  job: undefined,
  outcome: undefined,
  ended: undefined,

  ask: () => {
    set({ outcome: undefined });
  },
  begin: (job) => {
    set(({ ended }) => (ended === job ? {} : { job }));
  },
  takeOutcome: ({ outcome }) => {
    set({ outcome });
  },
  finish: ({ job, kind, error }) => {
    if (kind !== "manifest") {
      return;
    }
    set(({ outcome }) => ({
      job: undefined,
      ended: job,
      // An update that crashed has told nothing.
      outcome:
        outcome ?? (error ? { kind: "failed", reason: error.args["reason"] ?? error.code } : outcome),
    }));
  },
}));
