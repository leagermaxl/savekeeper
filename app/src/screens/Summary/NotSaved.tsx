import { useTranslation } from "react-i18next";

import type { BackupResultDto, NotSavedDto } from "../../bindings";
import { OpenPath } from "../../components/OpenPath";
import { PathText } from "../../components/PathText";
import { findingTitle } from "../../lib/finding-title";

/** What is not in the backup, by findings, with the reasons. */
export function NotSaved({ job, result }: { job: string; result: BackupResultDto }) {
  const { t } = useTranslation();
  const { not_saved: rows, not_saved_total: total, has_report, archive } = result;
  const more = total - rows.length;
  return (
    <section aria-labelledby="not-saved">
      <h2 id="not-saved" className="text-panel font-semibold">
        {t("screen.summary.not_saved", { count: total })}
      </h2>
      <ul className="mt-2 flex flex-col gap-1">
        {rows.map((row, index) => (
          <li key={row.finding ?? index} className="flex gap-4">
            <span className="w-2/5 shrink-0 wrap-anywhere select-text">
              <Title row={row} />
            </span>
            <span className="min-w-0 flex-1">
              {t(`screen.summary.reason.${row.code}`)}
              {row.files > 0 &&
                ` · ${t(row.maybe_folders ? "screen.summary.files_and_folders" : "screen.summary.files", { count: row.files })}`}
            </span>
          </li>
        ))}
      </ul>
      {more > 0 && (
        <div className="mt-2 flex flex-wrap items-center gap-3">
          <p>{t("screen.summary.more", { count: more })}</p>
          {archive && <p>{t("screen.summary.list_in_archive")}</p>}
          {has_report && (
            <OpenPath
              target={{ kind: "report", job }}
              label={t("screen.common.open_report")}
              accessibleName={t("screen.summary.more_in_report", { count: more })}
            />
          )}
        </div>
      )}
    </section>
  );
}

function Title({ row: { finding, title } }: { row: NotSavedDto }) {
  const { t } = useTranslation();
  if (finding !== null) {
    return findingTitle(t, title);
  }
  return title === "" ? t("screen.summary.whole_backup") : <PathText path={title} />;
}
