import { commands, events } from "../bindings";
import { useAddFolderStore } from "../store/add-folder";
import { useBackupStore } from "../store/backup";
import { useCloseStore } from "../store/close";
import { useCloudStore } from "../store/cloud";
import { useJobStore } from "../store/job";
import { useJournalStore } from "../store/journal";
import { useManifestStore } from "../store/manifest";
import { journalQuery, manifestInfoQuery, queryClient } from "./queries";
import {
  reopenRestore,
  takeOpened,
  takePrograms,
  takeProgramStage,
  takeRestoreEnd,
} from "./restore";
import { forgetResults, takeUserFinding } from "./results";

let listening: Promise<unknown> = Promise.resolve();

/** Resolves when the page receives the events of jobs: only then may one be started. */
export function whenListening(): Promise<unknown> {
  return listening;
}

/**
 * Brings the events of jobs and of the Journal into the stores and, after a reload of the page,
 * the scan, the backup or the restore that is open (SPEC-11 §4.2). Returns how to stop.
 */
export function listenToJobs(): () => void {
  const { takeProgress, finish, restore } = useJobStore.getState();
  const backup = useBackupStore.getState();
  const cloud = useCloudStore.getState();
  const listeners = Promise.all([
    events.skEvent.listen(({ payload }) => {
      backup.takeEvent(payload);
      takeProgramStage(payload);
    }),
    events.skBackupLocked.listen(({ payload }) => {
      backup.takeLocked(payload);
    }),
    events.skBackupFinished.listen(({ payload }) => {
      backup.takeResult(payload);
    }),
    events.skScanProgress.listen(({ payload }) => {
      takeProgress(payload);
      cloud.takeProgress(payload);
    }),
    events.skCloudConfirmation.listen(({ payload }) => {
      cloud.ask(payload.confirmation);
    }),
    events.skJobFinished.listen(({ payload }) => {
      if (payload.kind === "scan" && payload.outcome === "ok") {
        // Before the screen opens: its old report is not the open one any more.
        forgetResults();
      }
      finish(payload);
      takeRestoreEnd(payload);
      backup.finish(payload);
      cloud.finish(payload);
      useManifestStore.getState().finish(payload);
      useAddFolderStore.getState().finish(payload);
      useCloseStore.getState().finish(payload);
    }),
    events.skRestoreOpened.listen(({ payload }) => {
      takeOpened(payload);
    }),
    events.skRestoreProgramsFinished.listen(({ payload }) => {
      takePrograms(payload);
    }),
    events.skUserFinding.listen(({ payload: { outcome } }) => {
      takeUserFinding(outcome);
    }),
    events.skManifestUpdated.listen(({ payload }) => {
      useManifestStore.getState().takeOutcome(payload);
      // Another number of games or another time of the last check.
      void queryClient.invalidateQueries(manifestInfoQuery);
    }),
    events.skCloseRequested.listen(({ payload }) => {
      useCloseStore.getState().ask(payload);
    }),
    events.skJournalChanged.listen(({ payload }) => {
      useJournalStore.getState().takeChange(payload);
      // An answer that is on its way is not dropped: the query itself asks again.
      const { queryKey } = journalQuery;
      void queryClient.invalidateQueries({ queryKey }, { cancelRefetch: false });
    }),
  ]);
  listening = listeners;
  let stopped = false;
  listeners.then(restoreAttention).catch((error: unknown) => {
    // The next change of the Journal brings the numbers.
    console.error(error);
  });
  listeners
    .then(() => commands.getScanProgress())
    .then(async (progress) => {
      if (!stopped) {
        restore(progress);
        await restoreBackup();
        await reopenRestore();
      }
    })
    .catch((error: unknown) => {
      // Whoever starts a job gets the same refusal from `whenListening`.
      console.error(error);
    });
  listeners
    .then(() => commands.getCloudConfirmation())
    .then((question) => {
      if (!stopped) {
        cloud.ask(question);
      }
    })
    .catch((error: unknown) => {
      console.error(error);
    });
  return () => {
    stopped = true;
    void listeners.then(
      (all) => {
        all.forEach((stop) => {
          stop();
        });
      },
      () => undefined,
    );
  };
}

/** The running backup, or the summary of the last one, for a page that has been reloaded. */
async function restoreBackup(): Promise<void> {
  const { reopen, restore } = useBackupStore.getState();
  const job = reopen();
  if (job !== undefined) {
    const result = await commands.getBackupResult(job);
    restore(result, result ? null : await commands.getLocked(job));
  }
}

/** The numbers of warnings for a page that has been reloaded. */
async function restoreAttention(): Promise<void> {
  const { changes, restore } = useJournalStore.getState();
  restore(await commands.getJournal(), changes);
}
