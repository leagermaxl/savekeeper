import { create } from "zustand";

import type { CloseKind, CloseRequested, JobFinished } from "../bindings";

export interface CloseStore {
  /** The user closes the window during this job, and the question is open. */
  kind: CloseKind | undefined;
  /** Number of questions so far: Rust waits for an answer to each of them. */
  asked: number;

  /** `sk://close-requested`. */
  ask: (request: CloseRequested) => void;
  /** `sk://job-finished`: there is nothing to stop any more. */
  finish: (end: JobFinished) => void;
  /** The user has answered. */
  close: () => void;
}

/** The question about closing the window during a scan or a backup (SPEC-11 §4.18). */
export const useCloseStore = create<CloseStore>()((set) => ({
  kind: undefined,
  asked: 0,

  ask: ({ kind }) => {
    set(({ asked }) => ({ kind, asked: asked + 1 }));
  },
  finish: (end) => {
    set(({ kind }) => (end.kind === kind ? { kind: undefined } : {}));
  },
  close: () => {
    set({ kind: undefined });
  },
}));
