/** What the backup screens ask the backend. No query or mutation ever gets a password. */
import { queryOptions } from "@tanstack/react-query";

import {
  commands,
  type BackupOptionsDto,
  type BackupTargetDto,
  type Finding,
  type ScanReport,
} from "../bindings";
import type { SetupChoice } from "../screens/Backup/choice";
import { useBackupStore } from "../store/backup";
import { whenListening } from "./events";
import { queryClient } from "./queries";

/**
 * An answer nobody waits for any more is dropped, because the signal is used. Otherwise a new
 * visit would get the answer to the old question: for the selection of that time, and for a
 * folder whose leftovers the backend no longer has.
 */
function fresh<T>(ask: () => Promise<T>) {
  return async ({ signal }: { signal: AbortSignal }): Promise<T> => {
    const answer = await ask();
    signal.throwIfAborted();
    return answer;
  };
}

/** What the backup depends on, before anything is chosen. The name has the time of the opening. */
export const setupQuery = queryOptions({
  queryKey: ["backup-setup"],
  queryFn: fresh(async () => {
    const [config, selection, info, name] = await Promise.all([
      commands.getConfig(),
      commands.getSelection(),
      commands.getStartInfo(),
      commands.defaultBackupName(),
    ]);
    return { config, totals: selection.totals, info, name };
  }),
  staleTime: "static",
  gcTime: 0,
});

/** Everything below is asked again by «Refresh». */
const BACKUP = "backup";

/** Size of the backup before there is a target. */
export function sizeQuery(options: BackupOptionsDto) {
  const { format, encrypt } = options;
  return queryOptions({
    queryKey: [BACKUP, "size", format, encrypt],
    queryFn: fresh(() => commands.estimateSize(options)),
    gcTime: 0,
  });
}

const ESTIMATE = [BACKUP, "estimate"];

/**
 * Whether the backup fits into `dir`. Every folder has an answer of its own, so a late one is
 * never shown for another folder. The name changes nothing and is not a part of the key.
 */
export function estimateQuery(dir: string, name: string, options: BackupOptionsDto) {
  const { format, encrypt } = options;
  return queryOptions({
    queryKey: [...ESTIMATE, dir, format, encrypt],
    queryFn: fresh(() => commands.estimateBackup({ parent_dir: dir, name }, options)),
    gcTime: 0,
    // The user may have made room.
    refetchOnWindowFocus: "always",
  });
}

/** Asked again when the user comes back to the window: they may have closed some. */
export const runningAppsQuery = queryOptions({
  queryKey: [BACKUP, "running-apps"],
  queryFn: fresh(() => commands.getRunningApps()),
  gcTime: 0,
  refetchOnWindowFocus: "always",
});

function byId(report: ScanReport): Map<string, Finding> {
  return new Map(report.findings.map((finding) => [finding.id, finding]));
}

/** The findings of the open report. It can be large: only for messages that name a finding. */
export const findingsQuery = queryOptions({
  queryKey: ["backup-findings"],
  queryFn: fresh(() => commands.getReport(null)),
  select: byId,
  structuralSharing: false,
  staleTime: "static",
  gcTime: 0,
});

/**
 * Starts a backup and opens its screen. Not a mutation of React Query: that would keep the
 * password in its cache (SPEC-11 §4.8).
 */
export async function startBackup(
  target: BackupTargetDto,
  options: BackupOptionsDto,
  password: string | null,
  verify: boolean,
  choice: SetupChoice,
): Promise<void> {
  useBackupStore.setState({ starting: true });
  try {
    await whenListening();
    const job = await commands.startBackup(target, options, password);
    useBackupStore.getState().begin(job, { verify, encrypt: options.encrypt }, choice);
  } finally {
    useBackupStore.setState({ starting: false });
  }
}

/** Looks at the target again. */
export function refreshEstimate(): Promise<void> {
  return queryClient.invalidateQueries({ queryKey: ESTIMATE });
}

/** Looks at everything outside the program again. */
export function refreshBackup(): Promise<void> {
  return queryClient.invalidateQueries({ queryKey: [BACKUP] });
}
