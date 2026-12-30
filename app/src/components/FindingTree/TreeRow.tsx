import {
  CloudCheck,
  LayoutGrid,
  LockKeyhole,
  ShieldAlert,
  type LucideIcon,
} from "lucide-react";
import { memo } from "react";
import { useTranslation } from "react-i18next";

import { CATEGORY_ICONS, isRestorable } from "../../lib/category";
import { formatBytes, formatShortDay } from "../../lib/format";
import { findingBytes } from "../../lib/results/finding";
import type { CheckState, GroupNumbers } from "../../lib/results/numbers";
import type { Row } from "../../lib/results/rows";
import type { Group, Item, Node } from "../../lib/results/tree";
import { ScoreDots } from "../ScoreDots";
import type { Place } from "../TreeGrid";
import { RowFrame, type RowActions } from "../TreeGrid/RowFrame";
import { GRID, WIDE_ONLY } from "./columns";

interface Props extends Place, CheckState, RowActions<Node> {
  row: Row;
  /** Its details are open. */
  inDetails: boolean;
  title: string;
  /** The reason of a finding. */
  reason: string;
  /** The title of the finding it is saved with or instead of. */
  partOf: string | undefined;
  /** Of a group. */
  numbers: GroupNumbers | undefined;
}

/** One row of the tree. */
export const TreeRow = memo(function TreeRow(props: Props) {
  const { reason, partOf, numbers, ...frame } = props;
  const { t } = useTranslation();
  const { node } = frame.row;
  const group = node.kind === "group";
  const category = group ? node.category : node.finding.category;
  const id = (part: string) => `results-${group ? "group" : "item"}-${String(node.index)}-${part}`;
  const hidden = numbers ? numbers.all - numbers.visible : 0;
  return (
    <RowFrame
      {...frame}
      id={id}
      grid={GRID}
      returnFocus="results-tree"
      about={group ? ["note"] : ["note", "reason", "marks"]}
      muted={category !== undefined && isRestorable(category)}
      icon={iconOf(node)}
      state={
        group ? undefined : t(`screen.results.${frame.checked === true ? "selected" : "not_selected"}`)
      }
      note={
        <>
          {hidden > 0 && t("screen.results.group.hidden", { count: hidden })}
          {partOf !== undefined &&
            t(`screen.results.${node.kind === "item" && node.alternative ? "instead_of" : "part_of"}`, {
              parent: partOf,
            })}
        </>
      }
    >
      {node.kind === "group" ? (
        numbers && <GroupCells id={id} numbers={numbers} />
      ) : (
        <ItemCells id={id} item={node} reason={reason} />
      )}
    </RowFrame>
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
