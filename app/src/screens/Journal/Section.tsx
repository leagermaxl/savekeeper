import { ChevronDown, ChevronRight, TriangleAlert } from "lucide-react";
import { useId, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import type { JournalRecordDto, JournalSection } from "../../bindings";
import { Record } from "./Record";

interface Props {
  records: JournalRecordDto[];
  /** Id of the record the Journal was opened for. */
  target: string | undefined;
  scanFailed: boolean;
  /** When the Journal was read. */
  now: Date;
}

/** A section with its records; nothing if there are none. */
export function Section({ section, ...list }: Props & { section: JournalSection }) {
  const { t } = useTranslation();
  const records = list.records.filter((record) => record.section === section);
  if (records.length === 0) {
    return null;
  }
  if (section === "minor") {
    return <Minor {...list} records={records} />;
  }
  return (
    <section className="mt-6 first:mt-0">
      <h2 className={`${HEADING} flex items-center gap-2`}>
        {section === "lost" && (
          <TriangleAlert aria-hidden className="size-4 shrink-0 text-warning" />
        )}
        {t(`screen.journal.section.${section}`)}
      </h2>
      <List {...list} records={records} />
    </section>
  );
}

const HEADING = "text-panel font-semibold";

/** Closed until the user or a link to one of its records opens it. */
function Minor(props: Props) {
  const { t } = useTranslation();
  const { records, target } = props;
  const [open, setOpen] = useState(false);
  const id = useId();
  if (!open && records.some((record) => record.id === target)) {
    setOpen(true);
  }
  const Chevron = open ? ChevronDown : ChevronRight;
  return (
    <section className="mt-6 first:mt-0">
      <h2 className={HEADING}>
        <button
          type="button"
          aria-expanded={open}
          aria-controls={open ? id : undefined}
          className="flex min-h-8 items-center gap-2 rounded-control"
          onClick={() => {
            setOpen(!open);
          }}
        >
          <Chevron aria-hidden className="size-4 shrink-0" />
          {t("screen.journal.section.minor", { count: records.length })}
        </button>
      </h2>
      {open && <List {...props} id={id} />}
    </section>
  );
}

function List({ records, target, id, ...common }: Props & { id?: string }): ReactNode {
  return (
    <ul id={id}>
      {records.map((record) => (
        <Record key={record.id} record={record} target={record.id === target} {...common} />
      ))}
    </ul>
  );
}
