import { commands, events } from "../bindings";
import { useJobStore } from "../store/job";

let listening: Promise<unknown> = Promise.resolve();

/** Resolves when the page receives the events of jobs: only then may one be started. */
export function whenListening(): Promise<unknown> {
  return listening;
}

/**
 * Brings the events of jobs into the store and, after a reload of the page, the scan that is
 * running (SPEC-11 §4.2). Returns how to stop.
 */
export function listenToJobs(): () => void {
  const { takeProgress, finish, restore } = useJobStore.getState();
  const listeners = Promise.all([
    events.skScanProgress.listen(({ payload }) => {
      takeProgress(payload);
    }),
    events.skJobFinished.listen(({ payload }) => {
      finish(payload);
    }),
  ]);
  listening = listeners;
  let stopped = false;
  listeners
    .then(() => commands.getScanProgress())
    .then((progress) => {
      if (!stopped) {
        restore(progress);
      }
    })
    .catch((error: unknown) => {
      // Whoever starts a job gets the same refusal from `whenListening`.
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
