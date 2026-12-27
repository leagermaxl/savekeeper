import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";

import { journalQuery } from "../../api/queries";
import { Rescan } from "../../components/Rescan";
import { formatDate } from "../../lib/format";

/** The date of a saved scan and a way to a new one (SPEC-11 §5); nothing after a scan. */
export function OldScan() {
  const { t, i18n } = useTranslation();
  const { data: finished } = useQuery({
    ...journalQuery,
    select: ({ scan }) => (scan.kind === "report" && scan.reopened ? scan.finished_at : undefined),
  });
  if (finished === undefined) {
    return null;
  }
  return (
    <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 border-t border-border px-6 py-2">
      <p>{t("screen.results.old_scan", { date: formatDate(new Date(finished), i18n.language) })}</p>
      <Rescan label={t("screen.results.rescan")} />
    </div>
  );
}
