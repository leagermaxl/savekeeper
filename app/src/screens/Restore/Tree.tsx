import { LayoutGrid } from "lucide-react";
import { memo, useCallback } from "react";
import { useTranslation } from "react-i18next";

import { want } from "../../api/restore";
import { Button } from "../../components/Button";
import { TreeGrid, type Place } from "../../components/TreeGrid";
import { RowFrame, type RowActions } from "../../components/TreeGrid/RowFrame";
import { FIRST_RECT, HEADER_HEIGHT, rowHeight } from "../../components/TreeGrid/sizes";
import { CATEGORY_ICONS } from "../../lib/category";
import { formatBytes } from "../../lib/format";
import { normalize } from "../../lib/fuzzy";
import { needsFolder } from "../../lib/restore/plan";
import { rowText } from "../../lib/restore/row-text";
import type { RestoreItem, RestoreNode, RestoreRow } from "../../lib/restore/tree";
import type { CheckState, GroupNumbers } from "../../lib/results/numbers";
import { useRestoreStore } from "../../store/restore";
import {
  checkState,
  markChange,
  useRestoreView,
  type RestoreView,
} from "../../store/restore-view";
import { pickPlace } from "./pick";

/** Checkbox, title, what happens, size. */
const GRID = "grid items-center grid-cols-[2.25rem_minmax(11rem,1fr)_minmax(0,24rem)_5.5rem]";

interface Props {
  view: RestoreView;
  onToggled: (title: string, wanted: boolean) => void;
  onDetails: (title: string) => void;
  onFocusLost: () => void;
}

/** The findings of the backup. Keys and roles are those of «Results» (SPEC-11 §4.10). */
export function Tree({ view, onToggled, onDetails, onFocusLost }: Props) {
  const { t } = useTranslation();
  const { rows, numbers } = view;
  const focused = useRestoreView((state) => state.focused);
  const details = useRestoreView((state) => state.details);
  const filter = useRestoreView((state) => state.filter);
  const query = useRestoreView((state) => state.query);
  const folders = useRestoreStore((state) => state.choice.folders);
  const { focus, setOpen, openDetails } = useRestoreView.getState();

  const onToggle = useCallback(
    (node: RestoreNode) => {
      const change = markChange(node);
      if (change) {
        want(change.ids, change.wanted);
        onToggled(node.title, change.wanted);
      }
    },
    [onToggled],
  );
  const onOpenDetails = useCallback(
    ({ key, title }: RestoreNode) => {
      openDetails(key);
      onDetails(title);
    },
    [openDetails, onDetails],
  );
  return (
    <TreeGrid
      rows={rows}
      label={t("screen.restore.files.title")}
      focused={focused}
      list={`${String(filter)} ${query}`}
      firstOffset={() => firstOffset(rows)}
      header={<Header />}
      titleOf={(node) => normalize(node.title)}
      renderRow={(row, place) => {
        const { node } = row;
        return (
          <TreeRow
            key={node.key}
            row={row}
            {...place}
            {...checkState(node, view)}
            inDetails={details && node.key === focused}
            numbers={node.kind === "group" ? numbers[node.index] : undefined}
            homeless={node.kind === "item" && needsFolder(node.finding, folders)}
            onFocus={onRowFocus}
            onToggle={onToggle}
            onOpen={setOpen}
            onDetails={onOpenDetails}
          />
        );
      }}
      onFocus={focus}
      onOpen={setOpen}
      onToggle={onToggle}
      onDetails={onOpenDetails}
      onFocusLost={onFocusLost}
      onClose={(scrollTop) => {
        if (useRestoreView.getState().view) {
          useRestoreView.setState({ scrollTop });
        }
      }}
    />
  );
}

function onRowFocus({ key }: RestoreNode) {
  useRestoreView.getState().focus(key);
}

/** Where the user left the list, or near the row that is to get the focus. */
function firstOffset(rows: RestoreRow[]): number {
  const { scrollTop, grabFocus, focused } = useRestoreView.getState();
  const target = grabFocus ? rows.findIndex(({ node }) => node.key === focused) : -1;
  if (target === -1) {
    return scrollTop;
  }
  const above = rows.slice(0, target).reduce((sum, row) => sum + rowHeight(row), 0);
  return Math.max(0, above - FIRST_RECT.height / 4);
}

function Header() {
  const { t } = useTranslation();
  const name = "text-caption text-text-secondary";
  return (
    <div
      role="row"
      aria-rowindex={1}
      style={{ height: HEADER_HEIGHT }}
      className={`${GRID} sticky top-0 z-10 border-b border-border bg-surface pr-3`}
    >
      <span role="columnheader">
        <span className="sr-only">{t("screen.results.column.selected")}</span>
      </span>
      <span role="columnheader" className={`${name} pl-5`}>
        {t("screen.results.column.title")}
      </span>
      <span role="columnheader" className={name}>
        {t("screen.restore.files.column")}
      </span>
      <span role="columnheader" className={`${name} text-right`}>
        {t("screen.results.column.size")}
      </span>
    </div>
  );
}

interface RowProps extends Place, CheckState, RowActions<RestoreNode> {
  row: RestoreRow;
  inDetails: boolean;
  /** Of a group. */
  numbers: GroupNumbers | undefined;
  /** It needs a folder of the user. */
  homeless: boolean;
}

const TreeRow = memo(function TreeRow({ numbers, homeless, ...frame }: RowProps) {
  const { t } = useTranslation();
  const { node } = frame.row;
  const group = node.kind === "group";
  const id = (part: string) => `restore-${node.kind}-${String(node.index)}-${part}`;
  const hidden = numbers ? numbers.all - numbers.visible : 0;
  const icon = group
    ? node.app === undefined
      ? CATEGORY_ICONS[node.category]
      : LayoutGrid
    : CATEGORY_ICONS[node.finding.category];
  return (
    <RowFrame
      {...frame}
      id={id}
      grid={GRID}
      returnFocus="restore-tree"
      about={group ? ["note"] : ["what"]}
      icon={icon}
      title={node.title}
      state={
        group
          ? undefined
          : t(`screen.results.${frame.checked === true ? "selected" : "not_selected"}`)
      }
      note={hidden > 0 && t("screen.results.group.hidden", { count: hidden })}
    >
      {node.kind === "group" ? (
        numbers && <GroupCells id={id} numbers={numbers} />
      ) : (
        <ItemCells id={id} item={node} homeless={homeless} />
      )}
    </RowFrame>
  );
});

type Id = (part: string) => string;

function GroupCells({ id, numbers }: { id: Id; numbers: GroupNumbers }) {
  const { t, i18n } = useTranslation();
  const { total, selected, bytes, selectedBytes } = numbers;
  const some = selected > 0 && selected < total;
  const size = formatBytes(bytes, i18n.language);
  return (
    <>
      <span role="gridcell" id={id("state")} className="truncate tabular-nums">
        {total > 0 ? (
          t(`screen.results.group.${some ? "selected_size" : "selected"}`, {
            selected,
            total,
            ...(some && { size: formatBytes(selectedBytes, i18n.language) }),
          })
        ) : (
          <span className="text-text-secondary">{t("screen.restore.files.nothing_in_group")}</span>
        )}
      </span>
      <span role="gridcell" id={id("size")} className="text-right tabular-nums">
        {total > 0 && (
          <>
            <span aria-hidden>{size}</span>
            <span className="sr-only">{t("screen.results.group.total_size", { size })}</span>
          </>
        )}
      </span>
    </>
  );
}

function ItemCells({ id, item, homeless }: { id: Id; item: RestoreItem; homeless: boolean }) {
  const { t, i18n } = useTranslation();
  const text = rowText(t, item.finding);
  return (
    <>
      <span role="gridcell" className="flex min-w-0 items-center gap-2">
        <span id={id("what")} title={text} className="truncate tabular-nums">
          {text}
        </span>
        {homeless && (
          // Not for Tab: the row has the focus, and the details have the same button.
          <Button
            variant="link"
            tabIndex={-1}
            onClick={(event) => {
              event.stopPropagation();
              void pickPlace(item);
            }}
          >
            {t("screen.restore.place.choose")}
          </Button>
        )}
      </span>
      <span role="gridcell" id={id("size")} className="text-right tabular-nums">
        {formatBytes(item.finding.size, i18n.language)}
      </span>
    </>
  );
}
