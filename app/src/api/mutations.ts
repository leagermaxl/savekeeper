import { commands, type ScanOptionsDto } from "../bindings";
import { useAppStore } from "../store/app";
import { useJobStore } from "../store/job";
import { useScanChoice } from "../store/scan-choice";
import { whenListening } from "./events";
import { queryClient } from "./queries";

/** Key of every mutation that starts a scan. */
export const START_SCAN = ["start-scan"];

/** Starts a scan and opens its screen. */
export async function startScan(options: ScanOptionsDto): Promise<void> {
  await whenListening();
  const job = await commands.startScan(options);
  useScanChoice.setState({ lastOptions: options });
  useJobStore.getState().begin(job);
}

/**
 * Opens a saved scan with the selection of the user. A large one takes a while: whoever has left
 * the start screen or started a scan meanwhile is not taken away from there.
 */
export async function openScan(id: string): Promise<void> {
  await commands.loadScan(id);
  const { screen, activeJob, go } = useAppStore.getState();
  const starting = queryClient.isMutating({ mutationKey: START_SCAN }) > 0;
  if (screen === "welcome" && activeJob?.kind !== "scan" && !starting) {
    go("results");
  }
}
