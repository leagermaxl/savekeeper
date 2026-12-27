import { create } from "zustand";

/** An error of an action that has no place of its own on the screen (SPEC-11 §5). */
export interface Failure {
  /** What has not worked. */
  title: string;
  error: unknown;
}

export interface ToastStore {
  /** Only the last one: it stays until the user closes it. */
  failure: Failure | undefined;

  showFailure: (title: string, error: unknown) => void;
  close: () => void;
}

export const useToastStore = create<ToastStore>()((set) => ({
  failure: undefined,

  showFailure: (title, error) => {
    set({ failure: { title, error } });
  },
  close: () => {
    set({ failure: undefined });
  },
}));
