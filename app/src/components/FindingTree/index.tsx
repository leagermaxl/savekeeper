import { useCallback } from "react";
import { useTranslation } from "react-i18next";

import {
  groupState,
  itemState,
  selectedAbove,
  type Numbers,
  type Selection,
} from "../../lib/results/numbers";
import { textOf, type Row, type Texts } from "../../lib/results/rows";
import type { Item, Node } from "../../lib/results/tree";
import { useResultsStore, type View } from "../../store/results";
import { TreeGrid } from "../TreeGrid";
import { FIRST_RECT, rowHeight } from "../TreeGrid/sizes";
import { Header } from "./Header";
import { TreeRow } from "./TreeRow";

interface Props {
  view: View;
  /** The checkbox of a row has been used. */
  onToggled: (title: string, selected: boolean) => void;
  /** The details of a finding have been opened. */
  onDetails: (title: string) => void;
  /** The filter has hidden the row with the focus and all rows after it. */
  onFocusLost: () => void;
}

/** The findings in groups (SPEC-11 §4.10). */
export function FindingTree({ view, onToggled, onDetails, onFocusLost }: Props) {
  const { t } = useTranslation();
  const { rows, texts, order, numbers } = view;
  const selected = useResultsStore((state) => state.selected);
  const focused = useResultsStore((state) => state.focused);
  const details = useResultsStore((state) => state.details);
  const filters = useResultsStore((state) => state.filters);
  const query = useResultsStore((state) => state.query);
  const grouping = useResultsStore((state) => state.grouping);
  const { focus, setOpen, toggle, openDetails } = useResultsStore.getState();

  const onToggle = useCallback(
    (node: Node) => {
      const now = toggle(node);
      if (now !== undefined) {
        onToggled(textOf(node, texts), now);
      }
    },
    [toggle, onToggled, texts],
  );

  const onDetailsOf = useCallback(
    (node: Node) => {
      openDetails(node.key);
      onDetails(textOf(node, texts));
    },
    [openDetails, onDetails, texts],
  );

  return (
    <TreeGrid
      rows={rows}
      label={t("screen.results.tree")}
      focused={focused}
      list={`${JSON.stringify(filters)} ${grouping} ${query}`}
      firstOffset={() => firstOffset(rows)}
      header={<Header />}
      titleOf={(node) => order.title(node)}
      renderRow={(row, place) => {
        const { node } = row;
        return (
          <TreeRow
            key={node.key}
            row={row}
            {...place}
            inDetails={details && node.key === focused}
            title={textOf(node, texts)}
            {...detailsOf(node, texts, numbers, selected)}
            onFocus={onRowFocus}
            onToggle={onToggle}
            onOpen={setOpen}
            onDetails={onDetailsOf}
          />
        );
      }}
      onFocus={focus}
      onOpen={setOpen}
      onToggle={onToggle}
      onDetails={onDetailsOf}
      onFocusLost={onFocusLost}
      onClose={keepScroll}
    />
  );
}

/** The place in the list is kept for the way back. */
function keepScroll(scrollTop: number) {
  if (useResultsStore.getState().view) {
    useResultsStore.setState({ scrollTop });
  }
}

function onRowFocus({ key }: Node) {
  useResultsStore.getState().focus(key);
}

/** What a row shows besides its title. */
function detailsOf(node: Node, texts: Texts, { groups }: Numbers, selected: Selection) {
  if (node.kind === "group") {
    const numbers = groups[node.index];
    const state = numbers ? groupState(numbers) : { checked: false, disabled: true };
    return { ...state, numbers, reason: "", partOf: undefined };
  }
  const { alternative, parent } = node;
  const other: Item | undefined = alternative ? parent : selectedAbove(node, selected);
  return {
    ...itemState(node, selected),
    numbers: undefined,
    reason: texts.reason(node),
    partOf: other && textOf(other, texts),
  };
}

/** Where the user left the list, or near the finding that is to be shown. */
function firstOffset(rows: Row[]): number {
  const { scrollTop, grabFocus, focused } = useResultsStore.getState();
  if (!grabFocus || focused === undefined) {
    return scrollTop;
  }
  const target = rows.findIndex(({ node }) => node.key === focused);
  let offset = 0;
  for (let index = 0; index < target; index += 1) {
    offset += rowHeight(rows[index]);
  }
  return Math.max(0, offset - FIRST_RECT.height / 4);
}
