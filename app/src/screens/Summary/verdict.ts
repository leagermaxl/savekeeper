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

/** The taskbar icon shows it as an error, the same as `Jobs::end` in Rust. */
export function isError({ outcome, error }: BackupResultDto): boolean {
  return error !== null || outcome === "verify_failed";
}
