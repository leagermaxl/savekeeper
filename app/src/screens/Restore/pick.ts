import { setFolder } from "../../api/restore";
import i18n from "../../i18n";
import { pickFolder } from "../../lib/pick-folder";
import type { RestoreItem } from "../../lib/restore/tree";
import { useRestoreStore } from "../../store/restore";
import { useToastStore } from "../../store/toast";

let open = false;

/** Asks for another folder for the finding. */
export async function pickPlace({ key, title, finding }: RestoreItem): Promise<void> {
  if (open) {
    return;
  }
  open = true;
  const { backup } = useRestoreStore.getState();
  try {
    const from = finding.suggested ?? finding.target ?? undefined;
    const folder = await pickFolder(i18n.t("screen.restore.place.pick", { title }), from);
    if (folder !== null && useRestoreStore.getState().backup === backup) {
      setFolder(key, folder);
    }
  } catch (error) {
    useToastStore.getState().showFailure(i18n.t("screen.restore.place.failed"), error);
  } finally {
    open = false;
  }
}
