import { useTranslation } from "react-i18next";

import { errorText } from "../../api/errors";
import type { BackupResultDto } from "../../bindings";
import { Button } from "../../components/Button";
import { ErrorText } from "../../components/ErrorText";
import { OpenPath } from "../../components/OpenPath";
import { PathText } from "../../components/PathText";
import { ScreenLayout } from "../../components/ScreenLayout";
import { Warning } from "../../components/Warning";
import { formatBytes } from "../../lib/format";
import { useTaskbarError } from "../../lib/taskbar";
import { useAppStore } from "../../store/app";
import { useBackupStore } from "../../store/backup";
import { useJournalStore } from "../../store/journal";
import { NotSaved } from "./NotSaved";
import { hasBackup, isError, isReady, verdict } from "./verdict";

/** How the backup ended (SPEC-11 §4.14). */
export function Summary() {
  const { t } = useTranslation();
  const backup = useBackupStore((state) => state.backup);
  const result = backup?.result;
  const { go } = useAppStore.getState();
  useTaskbarError(result !== undefined && isError(result));
  // Nobody comes here without a result, but the way out must be there.
  const retry = result !== undefined && !hasBackup(result.outcome);
  const title = result ? t(`screen.summary.verdict.${verdict(result)}`) : t("screen.summary.title");
  return (
    <ScreenLayout
      hero
      wide
      title={title}
      footer={
        <div className="flex justify-end gap-2">
          <Button
            onClick={() => {
              go("results");
            }}
          >
            {t("screen.summary.to_results")}
          </Button>
          {retry && (
            <Button
              variant="primary"
              onClick={() => {
                go("backup-setup");
              }}
            >
              {t("screen.summary.retry")}
            </Button>
          )}
        </div>
      }
    >
      {backup && result && <Result job={backup.job} result={result} />}
    </ScreenLayout>
  );
}

function Result({ job, result }: { job: string; result: BackupResultDto }) {
  const { t, i18n } = useTranslation();
  const { error, path, unencrypted_copy: copy, leftovers, has_report } = result;
  const warnings = useJournalStore((state) => state.backupAttention);
  const written = !["failed", "cancelled"].includes(result.outcome);
  const facts = [
    t("screen.summary.findings", { count: result.findings }),
    formatBytes(result.bytes, i18n.language),
    result.verified && t("screen.summary.verified"),
    // Whoever finds the copy does not need the password.
    result.encrypted && copy === null && t("screen.summary.encrypted"),
  ];
  return (
    <div className="mt-2 flex flex-col gap-6">
      <div className="flex flex-col gap-3">
        {error && <p className="select-text">{errorText(error)}</p>}
        {written && <p className="tabular-nums">{facts.filter(Boolean).join(" · ")}</p>}
        {path !== null && path !== copy && <PathText path={path} />}
        <div className="flex flex-wrap gap-2 empty:hidden">
          {path !== null && (
            <OpenPath
              target={{ kind: "backup_output", job }}
              label={t("screen.common.open_folder")}
            />
          )}
          {has_report && (
            <OpenPath target={{ kind: "report", job }} label={t("screen.common.open_report")} />
          )}
        </div>
      </div>
      {copy !== null && (
        <div className="flex flex-col items-start gap-2">
          <ErrorText error={t("screen.backup.encryption.copy_left", { path: copy })} />
          {copy !== path && <Leftover job={job} path={copy} />}
        </div>
      )}
      {leftovers.length > 0 && (
        <div className="flex flex-col gap-2">
          <Warning>{t("screen.summary.leftovers")}</Warning>
          <ul className="flex flex-col gap-2">
            {leftovers.map((left) => (
              <li key={left} className="flex flex-wrap items-center gap-3">
                <PathText path={left} />
                <Leftover job={job} path={left} />
              </li>
            ))}
          </ul>
        </div>
      )}
      {result.not_saved_total > 0 && <NotSaved job={job} result={result} />}
      {warnings > 0 && (
        <p>
          <Button
            variant="link"
            data-return-focus="warnings"
            onClick={() => {
              useAppStore.getState().openJournal("backup");
            }}
          >
            {t("screen.summary.warnings", { count: warnings })}
          </Button>
        </p>
      )}
      {isReady(result.outcome) && <BeforeReinstall result={result} />}
    </div>
  );
}

function Leftover({ job, path }: { job: string; path: string }) {
  const { t } = useTranslation();
  const label = t("screen.common.open_folder");
  return (
    <OpenPath
      target={{ kind: "backup_leftover", job, path }}
      label={label}
      accessibleName={`${label}: ${path}`}
    />
  );
}

/** Not check boxes: there is nowhere to keep them. The whole list is in the report. */
function BeforeReinstall({ result }: { result: BackupResultDto }) {
  const { t } = useTranslation();
  const items = [
    result.encrypted && t("screen.backup.encryption.summary_reminder"),
    t("screen.summary.before.bitlocker"),
    t("screen.summary.before.two_factor"),
    result.drivers_missing && t("screen.summary.before.network_driver"),
    t("screen.summary.before.other_device"),
  ];
  return (
    <section aria-labelledby="before-reinstall">
      <h2 id="before-reinstall" className="text-panel font-semibold">
        {t("screen.summary.before.title")}
      </h2>
      <ul className="mt-2 flex list-disc flex-col gap-1 pl-5 select-text">
        {items.map((item) => item !== false && <li key={item}>{item}</li>)}
      </ul>
    </section>
  );
}
