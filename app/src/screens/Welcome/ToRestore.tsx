import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";

import { recentScansQuery } from "../../api/queries";
import { foundBackupsQuery } from "../../api/restore";
import { Button } from "../../components/Button";
import { formatDay } from "../../lib/format";
import { useAppStore } from "../../store/app";

function toRestore() {
  useAppStore.getState().go("restore");
}

/** The way to «Restore»: beside «Start scan», which stays the main action. */
export function RestoreButton() {
  const { t } = useTranslation();
  return <Button onClick={toRestore}>{t("screen.welcome.restore")}</Button>;
}

/** A computer without scans but with a backup on a drive is most likely a new Windows. */
export function FoundBackup() {
  const { t, i18n } = useTranslation();
  const { data: scans } = useQuery(recentScansQuery);
  const isNew = scans?.length === 0;
  const { data: backups } = useQuery({ ...foundBackupsQuery, enabled: isNew });
  const date = backups?.[0]?.finished_at;
  if (!isNew || !date) {
    return null;
  }
  // «2026 г.» ends with the dot of the sentence.
  const day = formatDay(new Date(date), i18n.language).replace(/\.$/, "");
  return (
    <p className="mt-3">
      <Button variant="link" onClick={toRestore}>
        {t("screen.welcome.found_backup", { date: day })}
      </Button>
    </p>
  );
}
