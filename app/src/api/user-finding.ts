/** Findings the user adds to the open report and takes out of it (SPEC-11 §4.13). */
import { commands, type FindingId } from "../bindings";
import i18n from "../i18n";
import { pickFolder } from "../lib/pick-folder";
import { useAddFolderStore } from "../store/add-folder";
import { useResultsStore } from "../store/results";
import { useToastStore } from "../store/toast";
import { isCmdError } from "./errors";
import { whenListening } from "./events";
import { reportChanged } from "./results";

/** Asks for a folder and starts measuring it. What came of it is told by an event. */
export async function addFolder(): Promise<void> {
  const { choose, chosen, begin, fail } = useAddFolderStore.getState();
  if (!choose()) {
    return;
  }
  try {
    const folder = await pickFolder(i18n.t("screen.results.add_folder.dialog"));
    chosen(folder ?? undefined);
    if (folder !== null) {
      await whenListening();
      begin(await commands.addUserFinding(folder));
    }
  } catch (error) {
    fail(error);
  }
}

/** Takes an unknown folder out of the open report and of the next scans. */
export async function ignoreUnknown(id: FindingId): Promise<void> {
  const { showFailure } = useToastStore.getState();
  try {
    await commands.ignoreUnknown(id);
  } catch (error) {
    if (!isCmdError(error) || error.code !== "config_read_only") {
      showFailure(i18n.t("screen.results.ignore.failed"), error);
      return;
    }
    // Only the next scans will find it again.
    showFailure(
      i18n.t("screen.results.ignore.not_remembered"),
      i18n.t("screen.results.ignore.read_only"),
    );
  }
  await reportChanged();
  // To a neighbour of the row that is gone. The user may be typing by now.
  useResultsStore.setState({ grabFocus: "polite" });
}
