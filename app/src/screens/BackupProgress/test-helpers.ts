/** What Rust says about a backup, for tests. */
import { act } from "@testing-library/react";

import {
  events,
  type BackupPhase,
  type BackupResultDto,
  type LockedAppDto,
  type LockedRetryDto,
} from "../../bindings";

export const BACKUP = "22222222-0000-4000-8000-000000000002";

/** Everything is saved into a folder, verified, and there is nothing to say. */
export const complete: BackupResultDto = {
  outcome: "complete",
  error: null,
  path: "E:\\SaveKeeper-PC",
  unencrypted_copy: null,
  leftovers: [],
  has_report: true,
  archive: false,
  verified: true,
  encrypted: false,
  findings: 412,
  bytes: 5.8 * 1024 ** 3,
  not_saved: [],
  not_saved_total: 0,
  drivers_missing: false,
};

export async function phase(name: BackupPhase): Promise<void> {
  await act(() =>
    events.skEvent.emit({
      job: BACKUP,
      kind: "backup",
      event: { type: "backup_phase_started", phase: name },
    }),
  );
}

export async function written(done: number, total: number, current: string | null = null) {
  await act(() =>
    events.skEvent.emit({
      job: BACKUP,
      kind: "backup",
      event: {
        type: "backup_progress",
        bytes_done: done,
        bytes_total: total,
        files_done: 0,
        files_total: 1,
        current,
      },
    }),
  );
}

export async function lock(apps: LockedAppDto[], retried: LockedRetryDto | null = null) {
  await act(() => events.skBackupLocked.emit({ job: BACKUP, apps, retried }));
}

/** The result and the end of the job, in this order. */
export async function finish(more: Partial<BackupResultDto> = {}, job = BACKUP): Promise<void> {
  const result = { ...complete, ...more };
  await act(async () => {
    await events.skBackupFinished.emit({ job, result });
    const { outcome, error } = result;
    await events.skJobFinished.emit({
      job,
      kind: "backup",
      outcome: outcome === "cancelled" ? "cancelled" : error ? "error" : "ok",
      error,
    });
  });
}
