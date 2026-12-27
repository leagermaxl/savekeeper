import { create } from "zustand";

import type { JobFinished, UserFindingOutcome } from "../bindings";
import { useAppStore } from "./app";
import { useToastStore } from "./toast";
import i18n from "../i18n";
import { isCmdError } from "../api/errors";

/** «Add folder…» (SPEC-11 §4.13): the dialog, the measuring and what came of it. */
export interface AddFolderStore {
  /** From the click to the end of the measuring. */
  step: "choosing" | "measuring" | undefined;
  /** The measuring; it is not known until `add_user_finding` answers. */
  job: string | undefined;
  /** What came of the last one, if there is something to say. */
  outcome: UserFindingOutcome | undefined;
  /** Why it has not worked. */
  error: unknown;
  /** The one that ended last: its end may come before the answer. */
  ended: string | undefined;

  /** The user has asked for the dialog. `false` if one is open or a folder is being measured. */
  choose: () => boolean;
  /** `undefined`: the dialog was closed without a folder. */
  chosen: (folder: string | undefined) => void;
  /** `add_user_finding` has answered. */
  begin: (job: string) => void;
  /** It has not started. */
  fail: (error: unknown) => void;
  /** `sk://user-finding`. */
  takeOutcome: (outcome: UserFindingOutcome) => void;
  /** `sk://job-finished`. */
  finish: (end: JobFinished) => void;
  /** What was said is read, or was about another report. */
  forget: () => void;
}

const NOTHING = { outcome: undefined, error: undefined };

export const useAddFolderStore = create<AddFolderStore>()((set, get) => {
  /** An unexpected error has a record in the Journal: the toast leads there. */
  const say = (error: unknown) => {
    if (isCmdError(error) && error.journal_id === null) {
      set({ error });
    } else {
      useToastStore.getState().showFailure(i18n.t("screen.results.add_folder.failed"), error);
    }
  };

  return {
    ...NOTHING,
    step: undefined,
    job: undefined,
    ended: undefined,

    choose: () => {
      if (get().step) {
        return false;
      }
      set({ ...NOTHING, step: "choosing" });
      return true;
    },
    chosen: (folder) => {
      set({ step: folder === undefined ? undefined : "measuring" });
    },
    begin: (job) => {
      if (get().ended !== job) {
        set({ job });
        useAppStore.setState({ activeJob: { id: job, kind: "add_folder" } });
      }
    },
    fail: (error) => {
      set({ step: undefined });
      say(error);
    },
    takeOutcome: (outcome) => {
      set({ ...NOTHING, outcome });
    },
    finish: ({ job, kind, error }) => {
      if (kind !== "add_folder") {
        return;
      }
      set({ step: undefined, job: undefined, ended: job });
      if (useAppStore.getState().activeJob?.id === job) {
        useAppStore.setState({ activeJob: undefined });
      }
      if (error) {
        say(error);
      }
    },
    forget: () => {
      set(NOTHING);
    },
  };
});
