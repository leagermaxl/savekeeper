import { create } from "zustand";

import type { JournalChanged } from "../bindings";

export interface JournalStore {
  /** Records of the scan that need attention: «Warnings: N». */
  scanAttention: number;
  /** The same for the last backup. */
  backupAttention: number;
  /** Number of `sk://journal-changed` so far. An answer asked for before the last is old. */
  changes: number;

  /** `sk://journal-changed`. */
  takeChange: (change: JournalChanged) => void;
  /** An answer of `get_journal` that was asked for after `changes` events. */
  restore: (answer: JournalChanged, changes: number) => void;
}

export const useJournalStore = create<JournalStore>()((set) => ({
  scanAttention: 0,
  backupAttention: 0,
  changes: 0,

  takeChange: (change) => {
    set(({ changes }) => ({ ...attention(change), changes: changes + 1 }));
  },
  restore: (answer, asked) => {
    set(({ changes }) => (changes === asked ? attention(answer) : {}));
  },
}));

function attention({ scan_attention, backup_attention }: JournalChanged) {
  return { scanAttention: scan_attention, backupAttention: backup_attention };
}
