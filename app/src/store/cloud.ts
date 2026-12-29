import { create } from "zustand";

import type { CloudConfirmationDto, JobFinished, ScanProgressDto } from "../bindings";
import { useJobStore } from "./job";

export interface CloudStore {
  /** The question that waits for the user (SPEC-11 §4.12). */
  question: CloudConfirmationDto | undefined;
  /** The scan whose question has its answer. A scan asks once. */
  answered: string | undefined;

  /** `sk://cloud-confirmation`, or the answer of `get_cloud_confirmation`. */
  ask: (question: CloudConfirmationDto | null) => void;
  /** The user has answered. */
  close: () => void;
  /** `sk://scan-progress`: a scan that is being stopped sends nothing. */
  takeProgress: (progress: ScanProgressDto) => void;
  /** `sk://job-finished`. */
  finish: (end: JobFinished) => void;
}

export const useCloudStore = create<CloudStore>()((set, get) => {
  const over = (job: string) => {
    if (get().question?.job === job) {
      set({ question: undefined, answered: job });
    }
  };
  return {
    question: undefined,
    answered: undefined,

    ask: (question) => {
      // An answer to a page that has just loaded may be older than the end of the scan.
      const late = [get().answered, useJobStore.getState().ended?.job];
      if (question && !late.includes(question.job)) {
        set({ question });
      }
    },
    close: () => {
      const { question } = get();
      if (question) {
        over(question.job);
      }
    },
    takeProgress: ({ job, state }) => {
      if (state.kind === "stopping" || state.kind === "failed") {
        over(job);
      }
    },
    finish: ({ job }) => {
      over(job);
    },
  };
});
