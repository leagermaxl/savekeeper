import { focusManager, QueryClient, queryOptions } from "@tanstack/react-query";

import { commands } from "../bindings";
import { useJournalStore } from "../store/journal";
import { useScanChoice } from "../store/scan-choice";

/** Answers of the commands. They are local: the network and retries do not matter. */
export const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      networkMode: "always",
      retry: false,
      refetchOnReconnect: false,
      refetchOnWindowFocus: false,
    },
    mutations: { networkMode: "always" },
  },
});

// By default only `visibilitychange` counts, which a window that was merely behind another one
// does not get.
focusManager.setEventListener((onFocus) => {
  const listener = () => {
    onFocus();
  };
  window.addEventListener("focus", listener);
  return () => {
    window.removeEventListener("focus", listener);
  };
});

export const startInfoQuery = queryOptions({
  queryKey: ["start-info"],
  queryFn: () => commands.getStartInfo(),
});

export const configQuery = queryOptions({
  queryKey: ["config"],
  queryFn: () => commands.getConfig(),
});

/** Asked again when the user comes back to the window: a disk may have been plugged in. */
export const drivesQuery = queryOptions({
  queryKey: ["drives"],
  queryFn: async () => {
    const drives = await commands.listDrives();
    useScanChoice.getState().keepDrives(drives);
    return drives;
  },
  refetchOnWindowFocus: "always",
});

export const recentScansQuery = queryOptions({
  queryKey: ["recent-scans"],
  queryFn: () => commands.listRecentScans(),
});

/** Never from the cache: the server may have been started a moment ago. */
export const localHealthQuery = queryOptions({
  queryKey: ["llm-health", "local"],
  queryFn: () => commands.llmHealthCheck("local"),
  gcTime: 0,
});

/**
 * The Journal; `listenToJobs` asks again after every change. An answer that was on its way when
 * something changed is not shown: nothing would bring the change later. Opened again, the screen
 * starts without the old records.
 */
export const journalQuery = queryOptions({
  queryKey: ["journal"],
  queryFn: async () => {
    const changes = () => useJournalStore.getState().changes;
    for (;;) {
      const asked = changes();
      const journal = await commands.getJournal();
      if (changes() === asked) {
        return journal;
      }
    }
  },
  gcTime: 0,
});
