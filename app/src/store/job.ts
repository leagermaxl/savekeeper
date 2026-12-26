import { create } from "zustand";

import type { CmdError, JobFinished, ScanProgressDto } from "../bindings";
import { useAppStore } from "./app";
import { useScanChoice } from "./scan-choice";

/** A snapshot of the scan and when it came (`performance.now()`): the page counts on from it. */
export interface ScanSnapshot {
  progress: ScanProgressDto;
  receivedAt: number;
}

export interface JobStore {
  /** The running scan, or the last one if it failed. */
  scan: ScanSnapshot | undefined;
  /** The scan that ended last: its end may come before `start_scan` answers with its id. */
  ended: JobFinished | undefined;
  /** The scan whose end the page has already dealt with. */
  settled: string | undefined;

  /** `sk://scan-progress`. */
  takeProgress: (progress: ScanProgressDto) => void;
  /** The answer of `get_scan_progress` to a page that has just loaded. */
  restore: (progress: ScanProgressDto | null) => void;
  /** `start_scan` has answered. */
  begin: (job: string) => void;
  /** `sk://job-finished`. */
  finish: (end: JobFinished) => void;
}

export const useJobStore = create<JobStore>()((set, get) => {
  /** The scan of the page is over (SPEC-11 §4.18, «Окончание»). */
  const settle = ({ job, outcome, error }: JobFinished) => {
    const app = useAppStore.getState();
    set({ settled: job });
    useAppStore.setState({ activeJob: undefined });
    if (outcome === "error" && error) {
      set(({ scan }) => ({ scan: failed(job, error, scan) }));
      return;
    }
    set({ scan: undefined });
    if (outcome === "ok") {
      // The choice was for this scan; after a stopped one it stays.
      useScanChoice.getState().reset();
    }
    app.replace("scanning", outcome === "ok" ? "results" : "welcome");
  };

  return {
    scan: undefined,
    ended: undefined,
    settled: undefined,

    takeProgress: (progress) => {
      const { scan, ended } = get();
      const late = ended?.job === progress.job && progress.state.kind !== "failed";
      const older =
        scan?.progress.job === progress.job && scan.progress.elapsed_ms > progress.elapsed_ms;
      if (!late && !older) {
        set({ scan: { progress, receivedAt: performance.now() } });
      }
    },
    restore: (progress) => {
      const { scan, ended, settled, takeProgress, begin } = get();
      if (useAppStore.getState().activeJob || (progress && progress.job === settled)) {
        return;
      }
      // The scan ended before the answer came: nobody has told the user yet. A scan with results
      // has left neither an answer nor, if it ended at once, a snapshot.
      const known = scan?.progress ?? progress;
      if (ended && (!known || known.job === ended.job)) {
        if (!scan && progress) {
          set({ scan: { progress, receivedAt: performance.now() } });
        }
        begin(ended.job);
        return;
      }
      // Events that have come since are newer than an answer about another scan.
      if (!progress || (scan && scan.progress.job !== progress.job)) {
        return;
      }
      takeProgress(progress);
      if (progress.state.kind !== "failed") {
        useAppStore.setState({ activeJob: { id: progress.job, kind: "scan" } });
      }
      useAppStore.getState().go("scanning");
    },
    begin: (job) => {
      const { scan, ended, settled } = get();
      if (settled === job) {
        return;
      }
      if (scan && scan.progress.job !== job) {
        set({ scan: undefined });
      }
      useAppStore.setState({ activeJob: { id: job, kind: "scan" } });
      useAppStore.getState().go("scanning");
      if (ended?.job === job) {
        settle(ended);
      }
    },
    finish: (end) => {
      if (end.kind !== "scan") {
        return;
      }
      set({ ended: end });
      const { activeJob } = useAppStore.getState();
      if (activeJob?.kind === "scan" && activeJob.id === end.job) {
        settle(end);
      }
    },
  };
});

/** The snapshot of a scan that has failed: Rust may have had no time to send it. */
function failed(job: string, error: CmdError, scan: ScanSnapshot | undefined): ScanSnapshot {
  const last = scan?.progress.job === job ? scan.progress : undefined;
  return {
    progress: {
      stages: [],
      known: { rules: true, games: true, system: true, heuristics: true },
      found: null,
      elapsed_ms: 0,
      ...last,
      job,
      state: { kind: "failed", error },
      slow: false,
    },
    receivedAt: performance.now(),
  };
}
