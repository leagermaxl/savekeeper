import { useQuery } from "@tanstack/react-query";
import { CircleAlert } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { errorText } from "../../api/errors";
import { journalQuery } from "../../api/queries";
import type { CmdError, JournalDto, JournalScan } from "../../bindings";
import { OpenPath } from "../../components/OpenPath";
import { Rescan } from "../../components/Rescan";
import { ScreenLayout } from "../../components/ScreenLayout";
import { formatDate } from "../../lib/format";
import { isBusy, useAppStore } from "../../store/app";
import { CopyReport } from "./CopyReport";
import { Section } from "./Section";

/** What may not be saved, and errors (SPEC-11 §4.17). It changes nothing. */
export function Journal() {
  const { t, i18n } = useTranslation();
  const goBack = useAppStore((state) => state.goBack);
  const { data: journal, error, dataUpdatedAt } = useQuery(journalQuery);
  return (
    <ScreenLayout
      title={t("screen.journal.title")}
      subtitle={journal && subtitle(journal.scan)}
      onBack={goBack}
    >
      {journal ? (
        <Content journal={journal} now={new Date(dataUpdatedAt)} />
      ) : (
        error && (
          <>
            <div role="alert" className="mb-3">
              <p className="font-semibold">{t("screen.journal.load_failed")}</p>
              <p className="mt-1 text-text-secondary select-text">{errorText(error)}</p>
            </div>
            <OpenPath target={{ kind: "log_file" }} label={t("screen.common.open_logs")} />
          </>
        )
      )}
    </ScreenLayout>
  );

  function subtitle(scan: JournalScan): string | undefined {
    switch (scan.kind) {
      case "running":
        return t("screen.scan.title");
      case "report": {
        const date = formatDate(new Date(scan.finished_at), i18n.language);
        return t(`screen.journal.${scan.reopened ? "old_scan_of" : "scan_of"}`, { date });
      }
      default:
        return undefined;
    }
  }
}

function Content({ journal, now }: { journal: JournalDto; now: Date }) {
  const { t } = useTranslation();
  const { scan, records, scan_attention } = journal;
  const asked = useAppStore((state) => state.journalRecord);
  const target = records.find(
    ({ id, origin }) => id === asked || (asked === "backup" && origin === "backup"),
  );
  const list = { records, target: target?.id, scanFailed: scan.kind === "failed", now };
  // The number of `backup_not_saved` counts findings: it is one message.
  const total = records.reduce(
    (sum, { kind, count }) => sum + (kind === "backup_not_saved" ? 1 : count),
    0,
  );
  const nothing = records.length === 0 && (scan.kind === "none" || scan.kind === "running");
  return (
    <>
      <p role="status" className="sr-only">
        {useSpoken(t("screen.journal.total", { count: total }))}
      </p>
      {scan.kind === "failed" && <FailedScan error={scan.error} />}
      {scan.kind === "report" && scan_attention === 0 && (
        <p className="mb-6">{t("screen.journal.clean")}</p>
      )}
      {nothing && <p>{t("screen.journal.empty")}</p>}
      <div>
        <Section section="lost" {...list} />
        <Section section="know" {...list} />
        <Section section="minor" {...list} />
      </div>
      {!nothing && (
        <div className="mt-6">
          <CopyReport journal={journal} />
        </div>
      )}
    </>
  );
}

/** Above the messages of the scan that has failed. */
function FailedScan({ error }: { error: CmdError }) {
  const { t } = useTranslation();
  const busy = useAppStore(isBusy);
  return (
    <div className="mb-6 rounded-panel border border-danger bg-danger-bg p-3">
      <p className="flex gap-2 text-danger">
        <CircleAlert aria-hidden className="mt-0.5 size-4 shrink-0" />
        <span className="select-text">
          {t("screen.journal.scan_failed", { reason: errorText(error) })}
        </span>
      </p>
      {!busy && (
        <div className="mt-3 flex flex-wrap gap-3">
          <Rescan primary confirmed label={t("screen.journal.rescan")} />
        </div>
      )}
    </div>
  );
}

/** Between two announcements. */
const QUIET_MS = 5_000;

/** The text for a screen reader: during a scan it changes too often to be read out. */
function useSpoken(text: string): string {
  const [spoken, setSpoken] = useState(text);
  const spokenAt = useRef<number>();
  useEffect(() => {
    spokenAt.current ??= performance.now();
    if (text === spoken) {
      return;
    }
    const wait = spokenAt.current + QUIET_MS - performance.now();
    const timer = setTimeout(
      () => {
        spokenAt.current = performance.now();
        setSpoken(text);
      },
      Math.max(0, wait),
    );
    return () => {
      clearTimeout(timer);
    };
  }, [text, spoken]);
  return spoken;
}
