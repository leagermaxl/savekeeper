import { commands, type ScanOptionsDto } from "../bindings";
import { useAppStore } from "../store/app";
import { useJobStore } from "../store/job";
import { useResultsStore } from "../store/results";
import { driveOptions, llmMode, scanOptions } from "../screens/Welcome/scan-options";
import { DEFAULT_CHOICE, useScanChoice, type ScanChoice } from "../store/scan-choice";
import { isCmdError } from "./errors";
import { whenListening } from "./events";
import { configQuery, drivesQuery, queryClient, startInfoQuery } from "./queries";
import { forgetResults } from "./results";

/** Key of every mutation that starts a scan. */
export const START_SCAN = ["start-scan"];

/** Starts a scan and opens its screen. */
export async function startScan(options: ScanOptionsDto): Promise<void> {
  await whenListening();
  const job = await commands.startScan(options);
  useScanChoice.setState({ lastOptions: options });
  useJobStore.getState().begin(job);
}

/** Options of a scan of `choice`, even if the drives are still being read. */
export async function chosenOptions(choice: ScanChoice): Promise<ScanOptionsDto> {
  const [drives, config] = await Promise.all([
    queryClient.query({ ...drivesQuery, staleTime: "static" }),
    queryClient.query({ ...configQuery, staleTime: "static" }),
  ]);
  // Not waited for: Rust adds the system drive and skips a cloud without a key by itself.
  const info = queryClient.getQueryData(startInfoQuery.queryKey);
  return scanOptions(
    choice.collectors,
    driveOptions(drives, info?.system_drive ?? null, config, choice.drives),
    llmMode(config, choice.llm, info?.cloud_key ?? true),
  );
}

/** Scans again like the last time or, if there was none, everything (SPEC-11 §4.17). */
export async function rescan(): Promise<void> {
  const { lastOptions } = useScanChoice.getState();
  await startScan(lastOptions ?? (await chosenOptions(DEFAULT_CHOICE)));
}

/** Whether the open report has a selection of the user, which a new scan would replace. */
export async function hasOwnSelection(): Promise<boolean> {
  // The last clicks may still be on their way.
  await useResultsStore.getState().saved();
  try {
    return (await commands.getSelection()).changed;
  } catch (error) {
    if (isCmdError(error) && error.code === "no_report") {
      return false;
    }
    throw error;
  }
}

/**
 * Opens a saved scan with the selection of the user. A large one takes a while: whoever has left
 * the start screen or started a scan meanwhile is not taken away from there.
 */
export async function openScan(id: string): Promise<void> {
  await useResultsStore.getState().saved();
  await commands.loadScan(id);
  forgetResults();
  const { screen, activeJob, go } = useAppStore.getState();
  const starting = queryClient.isMutating({ mutationKey: START_SCAN }) > 0;
  if (screen === "welcome" && activeJob?.kind !== "scan" && !starting) {
    go("results");
  }
}
