import {
  ChevronDown,
  ChevronRight,
  CloudCheck,
  LayoutGrid,
  LockKeyhole,
  ShieldAlert,
  type LucideIcon,
} from "lucide-react";
import { createElement, memo, type MouseEvent } from "react";
import { useTranslation } from "react-i18next";

import { CATEGORY_ICONS, isRestorable } from "../../lib/category";
import { formatBytes, formatShortDay } from "../../lib/format";
import { findingBytes } from "../../lib/results/finding";
import type { CheckState, GroupNumbers } from "../../lib/results/numbers";
import type { Row } from "../../lib/results/rows";
import type { Group, Item, Node } from "../../lib/results/tree";
import { ScoreDots } from "../ScoreDots";
import { TriCheckbox } from "../TriCheckbox";
import { GRID, GROUP_HEIGHT, ITEM_HEIGHT, WIDE_ONLY } from "./columns";

interface Props extends CheckState {
  row: Row;
  /** From 1; the header is the first one. */
  rowIndex: number;
  /** Distance from the top of the list. */
  top: number;
  /** The only row Tab leads to. */
  tabStop: boolean;
  /** Its details are open. */
  inDetails: boolean;
  title: string;
  /** The reason of a finding. */
  reason: string;
  /** The title of the finding it is saved with or instead of. */
  partOf: string | undefined;
  /** Of a group. */
  numbers: GroupNumbers | undefined;
  onFocus: (node: Node) => void;
  onToggle: (node: Node) => void;
  onOpen: (node: Node, open: boolean) => void;
  onDetails: (node: Node) => void;
}

/** One row of the tree. It has the focus itself, its cells never do (SPEC-11 §4.10). */
export const TreeRow = memo(function TreeRow(props: Props) {
  const { row, rowIndex, top, tabStop, title, checked, disabled, onFocus, onToggle, onOpen } = props;
  const { t } = useTranslation();
  const { node, level, position, siblings, open } = row;
  const { numbers, partOf, reason, inDetails, onDetails } = props;
  const group = node.kind === "group";
  const category = group ? node.category : node.finding.category;
  const muted = category !== undefined && isRestorable(category);
  const id = `results-${group ? "group" : "item"}-${String(node.index)}`;
  const part = (name: string) => `${id}-${name}`;
  const Chevron = open ? ChevronDown : ChevronRight;
  const hidden = numbers ? numbers.all - numbers.visible : 0;
  const stop = (event: MouseEvent) => {
    event.stopPropagation();
  };
  return (
    <div
      role="row"
      aria-rowindex={rowIndex}
      aria-level={level}
      aria-setsize={siblings}
      aria-posinset={position}
      aria-expanded={open}
      aria-labelledby={`${part("title")} ${part("state")} ${part("size")}`}
      aria-describedby={group ? part("note") : `${part("note")} ${part("reason")} ${part("marks")}`}
      tabIndex={tabStop ? 0 : -1}
      data-key={node.key}
      data-return-focus={tabStop ? "results-tree" : undefined}
      style={{ transform: `translateY(${String(top)}px)`, height: group ? GROUP_HEIGHT : ITEM_HEIGHT }}
      className={`${GRID} absolute inset-x-0 top-0 pr-3 -outline-offset-2 ${inDetails ? "bg-selected" : "hover:bg-hover"} ${muted ? "text-text-secondary" : ""}`}
      onFocus={() => {
        onFocus(node);
      }}
      onMouseDown={(event) => {
        // A cell under the mouse must not take the focus.
        event.preventDefault();
        event.currentTarget.focus({ preventScroll: true });
      }}
      onClick={() => {
        if (!group) {
          onDetails(node);
        } else if (open !== undefined) {
          onOpen(node, !open);
        }
      }}
    >
      {/* The whole cell is the target: at least 24 × 24 px. */}
      <span
        role="gridcell"
        className="grid h-full place-items-center"
        onClick={(event) => {
          stop(event);
          onToggle(node);
        }}
      >
        <TriCheckbox checked={checked} disabled={disabled} labelledBy={part("title")} />
      </span>
      <span
        role="gridcell"
        className="flex min-w-0 items-center pr-3"
        style={{ paddingLeft: (level - 1) * 20 }}
      >
        <span
          aria-hidden
          className="grid h-6 w-5 shrink-0 place-items-center"
          onClick={(event) => {
            if (open !== undefined) {
              stop(event);
              onOpen(node, !open);
            }
          }}
        >
          {open !== undefined && <Chevron className="size-4" />}
        </span>
        {createElement(iconOf(node), {
          "aria-hidden": true,
          className: "mr-2 size-4 shrink-0 text-text-secondary",
        })}
        <span id={part("title")} title={title} className={`truncate ${level === 1 ? "font-semibold" : ""}`}>
          {title}
        </span>
        {!group && (
          <span id={part("state")} className="sr-only">
            {t(`screen.results.${checked === true ? "selected" : "not_selected"}`)}
          </span>
        )}
        <span
          id={part("note")}
          className="ml-3 min-w-0 shrink-[4] truncate text-caption text-text-secondary empty:hidden"
        >
          {hidden > 0 && t("screen.results.group.hidden", { count: hidden })}
          {partOf !== undefined &&
            t(`screen.results.${node.kind === "item" && node.alternative ? "instead_of" : "part_of"}`, {
              parent: partOf,
            })}
        </span>
      </span>
      {node.kind === "group" ? (
        numbers && <GroupCells id={part} numbers={numbers} />
      ) : (
        <ItemCells id={part} item={node} reason={reason} />
      )}
    </div>
  );
});

interface CellsProps {
  id: (name: string) => string;
}

function GroupCells({ id, numbers }: CellsProps & { numbers: GroupNumbers }) {
  const { t, i18n } = useTranslation();
  const { total, selected, bytes, selectedBytes } = numbers;
  // Everything in it is saved with other groups: there is nothing to count.
  const counted = total > 0;
  const some = selected > 0 && selected < total;
  // A part may be larger than its finding if the size of that is not known.
  const size = formatBytes(Math.max(bytes, selectedBytes), i18n.language);
  return (
    <>
      <span role="gridcell" id={id("state")} className="truncate tabular-nums">
        {counted ? (
          t(`screen.results.group.${some ? "selected_size" : "selected"}`, {
            selected,
            total,
            ...(some && { size: formatBytes(selectedBytes, i18n.language) }),
          })
        ) : (
          <span className="sr-only">{t("screen.results.selected")}</span>
        )}
      </span>
      <span role="gridcell" id={id("size")} className="text-right tabular-nums">
        {counted && (
          <>
            <span aria-hidden>{size}</span>
            <span className="sr-only">{t("screen.results.group.total_size", { size })}</span>
          </>
        )}
      </span>
      <span role="gridcell" className={WIDE_ONLY} />
      <span role="gridcell" />
      <span role="gridcell" />
    </>
  );
}

function ItemCells({ id, item, reason }: CellsProps & { item: Item; reason: string }) {
  const { t, i18n } = useTranslation();
  const { finding, sensitive, needsRights } = item;
  const bytes = findingBytes(finding);
  const changed = finding.stats?.newest_mtime;
  const synced = finding.tags.includes("cloud-synced");
  return (
    <>
      <span role="gridcell" id={id("reason")} title={reason} className="truncate">
        {reason}
      </span>
      <span role="gridcell" id={id("size")} className="text-right tabular-nums">
        {bytes === undefined ? (
          <>
            <span aria-hidden>—</span>
            <span className="sr-only">{t("screen.results.unknown_size")}</span>
          </>
        ) : (
          formatBytes(bytes, i18n.language)
        )}
      </span>
      <span role="gridcell" className={`${WIDE_ONLY} text-right tabular-nums`}>
        {changed && formatShortDay(new Date(changed), i18n.language)}
      </span>
      <span role="gridcell" className="pl-5">
        {finding.score && <ScoreDots value={finding.score.value} />}
      </span>
      <span role="gridcell" id={id("marks")} className="flex justify-end gap-1.5">
        {sensitive && <Mark icon={LockKeyhole} name={t("screen.results.mark.sensitive")} />}
        {needsRights && <Mark icon={ShieldAlert} name={t("screen.results.mark.needs_rights")} />}
        {synced && <Mark icon={CloudCheck} name={t("screen.results.mark.synced")} />}
      </span>
    </>
  );
}

function Mark({ icon: Icon, name }: { icon: LucideIcon; name: string }) {
  return (
    <span role="img" aria-label={name} title={name}>
      <Icon aria-hidden className="size-4 text-text-secondary" />
    </span>
  );
}

function iconOf(node: Group | Item): LucideIcon {
  if (node.kind === "item") {
    return CATEGORY_ICONS[node.finding.category];
  }
  if (node.app) {
    return node.app.kind === "game" ? CATEGORY_ICONS.game_config : LayoutGrid;
  }
  return node.category ? CATEGORY_ICONS[node.category] : LayoutGrid;
}
