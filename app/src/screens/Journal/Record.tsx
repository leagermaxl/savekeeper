import { ChevronDown, ChevronRight } from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { JournalRecordDto } from "../../bindings";
import { Button } from "../../components/Button";
import { OpenPath } from "../../components/OpenPath";
import { PathText } from "../../components/PathText";
import { Rescan } from "../../components/Rescan";
import { age, formatDate, formatTime } from "../../lib/format";
import { isBusy, useAppStore } from "../../store/app";
import { useResultsStore } from "../../store/results";
import { detailLines, nameWith, recordHint, recordTitle, type DetailLine } from "./texts";

interface Props {
  record: JournalRecordDto;
  /** The Journal was opened to show this record. */
  target: boolean;
  /** The last scan has failed: there are no results a new one would replace. */
  scanFailed: boolean;
  /** When the Journal was read. */
  now: Date;
}

/** Messages of one kind: what has happened, what it means, and the messages on request. */
export function Record({ record, target, scanFailed, now }: Props) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const heading = useRef<HTMLHeadingElement>(null);
  const details = useId();
  useEffect(() => {
    if (target) {
      heading.current?.focus({ preventScroll: true });
      heading.current?.scrollIntoView({ block: "start" });
      // Only once: later the user may be somewhere else.
      useAppStore.setState({ journalRecord: undefined });
    }
  }, [target]);

  const title = recordTitle(t, record);
  const hint = recordHint(t, record);
  const lines = detailLines(t, record);
  // Its number counts findings and is in the hint.
  const counted = record.count > 1 && record.kind !== "backup_not_saved";
  const Chevron = open ? ChevronDown : ChevronRight;
  return (
    <li className="border-b border-border py-4 last:border-b-0">
      <div className="flex items-baseline justify-between gap-4">
        <h3
          ref={heading}
          tabIndex={-1}
          className="scroll-mt-4 font-semibold outline-none select-text"
        >
          {title}
        </h3>
        {counted && (
          <span className="shrink-0 text-text-secondary tabular-nums">
            {t("screen.journal.messages", { count: record.count })}
          </span>
        )}
      </div>
      {record.at !== null && (
        <p className="text-caption text-text-secondary">
          {record.origin === "backup" && `${t("screen.journal.backup")} · `}
          <Time at={record.at} now={now} />
        </p>
      )}
      {hint !== undefined && <p className="mt-1">{hint}</p>}
      <div className="mt-2 flex flex-wrap items-center justify-between gap-3 empty:hidden">
        {lines.length > 0 && (
          <Button
            variant="link"
            aria-label={nameWith(t("screen.journal.details"), title)}
            aria-expanded={open}
            aria-controls={open ? details : undefined}
            onClick={() => {
              setOpen(!open);
            }}
          >
            <Chevron aria-hidden className="-ml-0.5 inline size-4 align-[-3px]" />
            {t("screen.journal.details")}
          </Button>
        )}
        <Action record={record} title={title} scanFailed={scanFailed} />
      </div>
      {open && lines.length > 0 && (
        <div id={details}>
          <Details
            lines={lines}
            hidden={record.details_total - record.details.length}
            buttons={record.action?.kind !== "show_finding"}
          />
        </div>
      )}
    </li>
  );
}

/** The button of the record. */
function Action({ record, title, scanFailed }: Pick<Props, "record" | "scanFailed"> & {
  title: string;
}) {
  const { t } = useTranslation();
  // Neither a scan nor the settings can be opened then.
  const busy = useAppStore(isBusy);
  const { action } = record;
  if (action?.kind === "settings" && !busy) {
    const { tab } = action;
    const label = t(tab === "ai" ? "screen.journal.ai_settings" : "screen.journal.search_settings");
    return (
      <Button
        aria-label={nameWith(label, title)}
        onClick={() => {
          useAppStore.getState().openSettings(tab);
        }}
      >
        {label}
      </Button>
    );
  }
  if (action?.kind === "open_report") {
    const label = t("screen.common.open_report");
    return (
      <OpenPath
        target={{ kind: "report", job: action.job }}
        label={label}
        accessibleName={nameWith(label, title)}
      />
    );
  }
  if (action?.kind === "show_finding" && !busy) {
    return <ShowFinding id={action.id} name={nameWith(t("screen.journal.show_finding"), title)} />;
  }
  if (action?.kind !== "rescan" || busy) {
    return null;
  }
  const label = t("screen.journal.rescan");
  return <Rescan label={label} accessibleName={nameWith(label, title)} confirmed={scanFailed} />;
}

/** Opens «Results» with the focus on a finding, whatever is hidden there. */
function ShowFinding({ id, name }: { id: string; name: string }) {
  const { t } = useTranslation();
  return (
    <Button
      aria-label={name}
      onClick={() => {
        useResultsStore.getState().reveal(id);
        useAppStore.getState().go("results");
      }}
    >
      {t("screen.journal.show_finding")}
    </Button>
  );
}

function Time({ at, now }: { at: string; now: Date }) {
  const { t, i18n } = useTranslation();
  const date = new Date(at);
  const day = age(date, now);
  return (
    <time dateTime={at}>
      {day === "old"
        ? formatDate(date, i18n.language)
        : t(`screen.journal.${day}`, { time: formatTime(date, i18n.language) })}
    </time>
  );
}

interface DetailsProps {
  lines: DetailLine[];
  hidden: number;
  /** The lines are about several findings: each one has a button of its own. */
  buttons: boolean;
}

function Details({ lines, hidden, buttons }: DetailsProps) {
  const { t } = useTranslation();
  const busy = useAppStore(isBusy);
  return (
    <ul className="mt-2 flex flex-col gap-2 pl-4">
      {lines.map(({ path, text, finding }, index) => (
        // New messages only come after the old ones.
        <li key={index} className="flex gap-4">
          {path !== null && (
            <div className="w-2/5 shrink-0 pt-0.5">
              <PathText path={path} />
            </div>
          )}
          <span className="min-w-0 flex-1 wrap-anywhere select-text">{text}</span>
          {buttons && finding !== null && !busy && (
            <ShowFinding
              id={finding}
              // A path as it is: a drive is an uppercase letter.
              name={`${t("screen.journal.show_finding")}: ${path ?? text}`}
            />
          )}
        </li>
      ))}
      {hidden > 0 && (
        <li className="text-text-secondary">{t("screen.journal.more", { count: hidden })}</li>
      )}
    </ul>
  );
}
