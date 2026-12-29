import { clearMocks } from "@tauri-apps/api/mocks";
import { cleanup } from "@testing-library/react";
import { afterEach, beforeEach } from "vitest";

import { queryClient } from "./api/queries";
import { useAddFolderStore } from "./store/add-folder";
import { useAppStore } from "./store/app";
import { useBackupStore } from "./store/backup";
import { useCloseStore } from "./store/close";
import { useCloudStore } from "./store/cloud";
import { useJobStore } from "./store/job";
import { useManifestStore } from "./store/manifest";
import { useJournalStore } from "./store/journal";
import { useRestoreStore } from "./store/restore";
import { useRestoreView } from "./store/restore-view";
import { useResultsStore } from "./store/results";
import { useScanChoice } from "./store/scan-choice";
import { useToastStore } from "./store/toast";

beforeEach(() => {
  useAddFolderStore.setState(useAddFolderStore.getInitialState(), true);
  // Before the screen: nothing is open that has to be closed.
  useRestoreStore.setState(useRestoreStore.getInitialState(), true);
  useRestoreView.setState(useRestoreView.getInitialState(), true);
  useAppStore.setState(useAppStore.getInitialState(), true);
  useBackupStore.setState(useBackupStore.getInitialState(), true);
  useCloseStore.setState(useCloseStore.getInitialState(), true);
  useCloudStore.setState(useCloudStore.getInitialState(), true);
  useJobStore.setState(useJobStore.getInitialState(), true);
  useJournalStore.setState(useJournalStore.getInitialState(), true);
  useManifestStore.setState(useManifestStore.getInitialState(), true);
  useScanChoice.setState(useScanChoice.getInitialState(), true);
  useResultsStore.getState().close();
  useResultsStore.setState(useResultsStore.getInitialState(), true);
  useToastStore.setState(useToastStore.getInitialState(), true);
});

afterEach(async () => {
  cleanup();
  queryClient.clear();
  // The page stops listening to events a moment later, that needs the mock.
  await new Promise((resolve) => setImmediate(resolve));
  clearMocks();
});
