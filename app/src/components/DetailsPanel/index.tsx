import { ChevronDown, ChevronRight, X } from "lucide-react";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { useEscape } from "../../lib/escape";
import { formatBytes } from "../../lib/format";
import { textOf } from "../../lib/results/rows";
import type { Group, Item, Node } from "../../lib/results/tree";
import { useResultsStore, type View } from "../../store/results";
import { EvidenceList } from "../EvidenceList";
import { ScoreBars } from "../ScoreBars";
import { Warning } from "../Warning";
import { Contents } from "./Contents";
import { Place } from "./Place";

/** Tags with a text that is not in `scoring.tag`. */
const TAG_TEXTS: Partial<Record<string, string>> = {
  "git-unsaved": "reason.git_unsaved",
  "git-no-remote": "reason.git_no_remote",
  "cloud-synced": "screen.results.mark.synced",
};

/**
 * Everything about the row with the focus (SPEC-11 FR-11-05). In a narrow window it covers a
 * part of the list, but the list still works.
 */
export function DetailsPanel({ view }: { view: View }) {
  const { t } = useTranslation();
  const title = useId();
  const scroller = useRef<HTMLElement>(null);
  const focused = useResultsStore((state) => state.focused);
  const { closeDetails } = useResultsStore.getState();
  // It stays open for the next findings too.
  const [scoreOpen, setScoreOpen] = useState(false);
  const { tree, texts } = view;
  const node: Node | undefined =
    focused === undefined
      ? undefined
      : (tree.byId.get(focused) ?? tree.groups.find(({ key }) => key === focused));

  // Also from the list, and after a click on a text; a question inside closes first.
  useEscape(closeDetails);

  useEffect(() => {
    if (scroller.current) {
      scroller.current.scrollTop = 0;
    }
  }, [focused]);

  return (
    <aside
      ref={scroller}
      aria-labelledby={title}
      className="absolute inset-y-0 right-0 z-10 w-85 overflow-y-auto border-l border-border bg-surface transition-[translate,opacity] duration-150 min-[1200px]:static min-[1200px]:shrink-0 starting:translate-x-4 starting:opacity-0"
    >
      <div className="sticky top-0 z-10 flex items-start gap-2 border-b border-border bg-surface py-2 pr-2 pl-4">
        <div className="min-w-0 flex-1 py-0.5">
          <h2 id={title} className="text-panel font-semibold wrap-anywhere select-text">
            {node ? textOf(node, texts) : t("screen.results.details.title")}
          </h2>
          {node?.kind === "item" && <Kind item={node} />}
        </div>
        <button
          type="button"
          aria-label={t("screen.results.details.close")}
          className="grid size-7 shrink-0 place-items-center rounded-control hover:bg-hover"
          onClick={closeDetails}
        >
          <X aria-hidden className="size-4" />
        </button>
      </div>
      {node?.kind === "item" ? (
        <Finding
          key={node.key}
          item={node}
          view={view}
          scoreOpen={scoreOpen}
          onScoreOpen={setScoreOpen}
        />
      ) : (
        <GroupText group={node} view={view} />
      )}
    </aside>
  );
}

/** The category and the app. */
function Kind({ item: { finding } }: { item: Item }) {
  const { t } = useTranslation();
  const parts = [t(`category.${finding.category}`), ...(finding.app ? [finding.app.name] : [])];
  return <p className="text-caption text-text-secondary">{parts.join(" · ")}</p>;
}

function GroupText({ group, view }: { group: Group | undefined; view: View }) {
  const { t, i18n } = useTranslation();
  const numbers = group && view.numbers.groups[group.index];
  return (
    <div className="flex flex-col gap-2 p-4">
      {numbers && (
        <p className="tabular-nums">
          {[
            t("screen.results.findings", { count: numbers.all }),
            formatBytes(numbers.bytes, i18n.language),
          ].join(" · ")}
        </p>
      )}
      <p className="text-text-secondary">{t("screen.results.details.choose")}</p>
    </div>
  );
}

interface FindingProps {
  item: Item;
  view: View;
  scoreOpen: boolean;
  onScoreOpen: (open: boolean) => void;
}

function Finding({ item, view, scoreOpen, onScoreOpen }: FindingProps) {
  const { t } = useTranslation();
  const { finding, sensitive, needsRights } = item;
  const { score, notes_key } = finding;
  const note = notes_key === null ? "" : t(notes_key, { defaultValue: "" });
  return (
    <div className="flex flex-col divide-y divide-border">
      <Section title={t("screen.results.details.why")}>
        <EvidenceList finding={finding} />
        {sensitive && <Warning>{t("screen.results.details.sensitive")}</Warning>}
        {needsRights && <Warning>{t("scoring.tag.needs_elevation")}</Warning>}
        {note !== "" && <p>{note}</p>}
      </Section>
      <Section title={t("screen.results.details.inside")}>
        <Contents item={item} view={view} />
      </Section>
      <Section title={t("screen.results.details.where")}>
        <Place finding={finding} />
      </Section>
      {score && (
        <Folded
          title={t("screen.results.details.score")}
          open={scoreOpen}
          onOpen={onScoreOpen}
        >
          <ScoreBars score={score} />
          <Tags tags={finding.tags} />
        </Folded>
      )}
    </div>
  );
}

/** What else has decided whether the finding is selected. */
function Tags({ tags }: { tags: string[] }) {
  const { t } = useTranslation();
  const texts = tags
    .map((tag) => t(TAG_TEXTS[tag] ?? `scoring.tag.${tag}`, { defaultValue: "" }))
    .filter((text) => text !== "");
  if (texts.length === 0) {
    return null;
  }
  return (
    <ul className="flex list-disc flex-col gap-1 pl-4">
      {texts.map((text) => (
        <li key={text}>{text}</li>
      ))}
    </ul>
  );
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="flex flex-col items-stretch gap-3 px-4 py-3">
      <h3 className="font-semibold">{title}</h3>
      {children}
    </section>
  );
}

interface FoldedProps {
  title: string;
  open: boolean;
  onOpen: (open: boolean) => void;
  children: ReactNode;
}

function Folded({ title, open, onOpen, children }: FoldedProps) {
  const id = useId();
  const Chevron = open ? ChevronDown : ChevronRight;
  return (
    <section className="flex flex-col gap-3 px-4 py-3">
      <h3 className="font-semibold">
        <button
          type="button"
          aria-expanded={open}
          aria-controls={open ? id : undefined}
          className="-mx-1 flex min-h-6 items-center gap-1 rounded-control pr-1 hover:bg-hover"
          onClick={() => {
            onOpen(!open);
          }}
        >
          <Chevron aria-hidden className="size-4" />
          {title}
        </button>
      </h3>
      {open && (
        <div id={id} className="flex flex-col gap-3">
          {children}
        </div>
      )}
    </section>
  );
}
