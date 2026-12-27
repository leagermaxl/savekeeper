import type { BackupOutcome, BackupResultDto } from "../../bindings";

export type Verdict = BackupOutcome | "not_verified";

/** Which phrase says how it ended: the first that fits (SPEC-11 §4.14). */
export function verdict({ outcome, verified }: BackupResultDto): Verdict {
  return outcome === "complete" && !verified ? "not_verified" : outcome;
}

/** There is a backup that can be relied on; else the user should try again. */
export function hasBackup(outcome: BackupOutcome): boolean {
  return !["verify_failed", "failed", "cancelled"].includes(outcome);
}

/** It is time to think about what comes next. */
export function isReady(outcome: BackupOutcome): boolean {
  return outcome === "complete" || outcome === "with_issues";
}
