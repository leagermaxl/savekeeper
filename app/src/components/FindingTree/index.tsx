import { defaultRangeExtractor, useVirtualizer, type Range } from "@tanstack/react-virtual";
import { useCallback, useLayoutEffect, useMemo, useRef, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";

import { groupState, itemState, selectedAbove, type Numbers, type Selection } from "../../lib/results/numbers";
import { parentRow, textOf, type Row, type Texts } from "../../lib/results/rows";
import type { Item, Node } from "../../lib/results/tree";
import { useResultsStore, type View } from "../../store/results";
import { GROUP_HEIGHT, HEADER_HEIGHT, ITEM_HEIGHT } from "./columns";
import { Header } from "./Header";
import { isLetter, TypeAhead } from "./keyboard";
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

/** Until the real size is known. */
const FIRST_RECT = { width: 1000, height: 600 };

/** The findings in groups (SPEC-11 §4.10): only the rows on the screen are in the page. */
export function FindingTree({ view, onToggled, onDetails, onFocusLost }: Props) {
  const { t } = useTranslation();
  const { rows, texts, order, numbers } = view;
  const selected = useResultsStore((state) => state.selected);
  const focused = useResultsStore((state) => state.focused);
  const details = useResultsStore((state) => state.details);
  const { focus, setOpen, toggle, openDetails } = useResultsStore.getState();
  const scroller = useScroller();
  /** One of the rows has the focus of the page, or had it when it was removed. */
  const hasFocus = useRef(false);
  const typeAhead = useRef(new TypeAhead());

  // Without a focus Tab leads to the first row.
  const current = useMemo(
    () => Math.max(0, focused === undefined ? 0 : indexOf(rows, focused)),
    [rows, focused],
  );
  const heightOf = (index: number) =>
    rows[index]?.node.kind === "group" ? GROUP_HEIGHT : ITEM_HEIGHT;
  // Rows are plain data, and nothing here is memoized by what the virtualizer returns.
  // eslint-disable-next-line react-hooks/incompatible-library
  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scroller.current,
    estimateSize: heightOf,
    getItemKey: useCallback((index: number) => rows[index]?.node.key ?? index, [rows]),
    // The row with the focus stays when it is scrolled away.
    rangeExtractor: useCallback((range: Range) => withRow(range, current), [current]),
    overscan: 10,
    scrollMargin: HEADER_HEIGHT,
    scrollPaddingStart: HEADER_HEIGHT,
    initialOffset: () => firstOffset(rows, heightOf),
    initialRect: FIRST_RECT,
  });

  useLayoutEffect(() => {
    if (!hasFocus.current) {
      return;
    }
    if (focused === undefined) {
      hasFocus.current = false;
      onFocusLost();
      return;
    }
    const row = tabStop(scroller.current);
    if (row !== document.activeElement) {
      row?.focus({ preventScroll: true });
    }
  }, [focused, rows, onFocusLost, scroller]);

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

  const onKeyDown = (event: KeyboardEvent) => {
    const row = rows[current];
    if (!row || !(event.target as Element).closest("[data-key]")) {
      return;
    }
    const { node, open } = row;
    const moveTo = (index: number) => {
      const at = Math.max(0, Math.min(index, rows.length - 1));
      focus((rows[at] as Row).node.key);
      virtualizer.scrollToIndex(at);
    };
    /** The row a page further, without the one that stays visible. */
    const page = (sign: 1 | -1) => {
      const visible = (scroller.current?.clientHeight ?? 0) - HEADER_HEIGHT;
      const goal = Math.max(0, visible - heightOf(current));
      let index = current;
      for (let passed = 0; index + sign >= 0 && index + sign < rows.length; index += sign) {
        passed += heightOf(sign === 1 ? index : index - 1);
        if (passed > goal && index !== current) {
          break;
        }
      }
      return index;
    };
    const actions: Partial<Record<string, () => void>> = {
      ArrowDown: () => {
        moveTo(current + 1);
      },
      ArrowUp: () => {
        moveTo(current - 1);
      },
      ArrowRight: () => {
        if (open === false) {
          setOpen(node, true);
        } else if (open) {
          moveTo(current + 1);
        }
      },
      ArrowLeft: () => {
        const parent = parentRow(rows, current);
        if (open) {
          setOpen(node, false);
        } else if (parent !== -1) {
          moveTo(parent);
        }
      },
      Home: () => {
        moveTo(0);
      },
      End: () => {
        moveTo(rows.length - 1);
      },
      PageDown: () => {
        moveTo(page(1));
      },
      PageUp: () => {
        moveTo(page(-1));
      },
      " ": () => {
        onToggle(node);
      },
      Enter: () => {
        if (node.kind === "item") {
          onDetailsOf(node);
        } else if (open !== undefined) {
          setOpen(node, !open);
        }
      },
    };
    const action = actions[event.key];
    const plain = !event.ctrlKey && !event.altKey && !event.metaKey;
    if (action && plain) {
      event.preventDefault();
      action();
    } else if (event.ctrlKey && event.code === "KeyA") {
      // Selects neither findings nor text.
      event.preventDefault();
    } else if (isLetter(event.nativeEvent)) {
      event.preventDefault();
      const title = (index: number) => order.title((rows[index] as Row).node);
      const index = typeAhead.current.find(event.key, rows.length, current, title);
      if (index !== -1) {
        moveTo(index);
      }
    }
  };

  return (
    <div
      ref={scroller}
      role="treegrid"
      aria-label={t("screen.results.tree")}
      aria-rowcount={rows.length + 1}
      // The header stays above a row that is scrolled to.
      className="h-full scroll-pt-8 overflow-y-auto bg-surface"
      onKeyDown={onKeyDown}
      onFocus={(event) => {
        hasFocus.current = event.target.closest("[data-key]") !== null;
      }}
      onBlur={() => {
        hasFocus.current = false;
      }}
    >
      <Header />
      <div role="presentation" className="relative" style={{ height: virtualizer.getTotalSize() }}>
        {virtualizer.getVirtualItems().map(({ index, start }) => {
          const row = rows[index] as Row;
          const { node } = row;
          return (
            <TreeRow
              key={node.key}
              row={row}
              rowIndex={index + 2}
              top={start - HEADER_HEIGHT}
              tabStop={index === current}
              inDetails={details && node.key === focused}
              title={textOf(node, texts)}
              {...detailsOf(node, texts, numbers, selected)}
              onFocus={onRowFocus}
              onToggle={onToggle}
              onOpen={setOpen}
              onDetails={onDetailsOf}
            />
          );
        })}
      </div>
    </div>
  );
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

function indexOf(rows: Row[], key: string): number {
  return rows.findIndex(({ node }) => node.key === key);
}

/** The rows on the screen and the one at `index`. */
function withRow(range: Range, index: number): number[] {
  const indexes = defaultRangeExtractor(range);
  if (index >= range.count || indexes.includes(index)) {
    return indexes;
  }
  // In the order of the list: the markup is in it too.
  return [...indexes, index].sort((a, b) => a - b);
}

/** Where the user left the list, or near the finding that is to be shown. */
function firstOffset(rows: Row[], heightOf: (index: number) => number): number {
  const { scrollTop, grabFocus, focused } = useResultsStore.getState();
  if (!grabFocus || focused === undefined) {
    return scrollTop;
  }
  const target = indexOf(rows, focused);
  let offset = 0;
  for (let index = 0; index < target; index += 1) {
    offset += heightOf(index);
  }
  return Math.max(0, offset - FIRST_RECT.height / 4);
}

function tabStop(tree: HTMLElement | null): HTMLElement | null | undefined {
  return tree?.querySelector<HTMLElement>('[data-key][tabindex="0"]');
}

/** The scrolling part: other rows start at the top, the place is kept for the way back. */
function useScroller() {
  const scroller = useRef<HTMLDivElement>(null);
  const filters = useResultsStore((state) => state.filters);
  const query = useResultsStore((state) => state.query);
  const grouping = useResultsStore((state) => state.grouping);
  const list = `${JSON.stringify(filters)} ${grouping} ${query}`;
  const shown = useRef(list);
  useLayoutEffect(() => {
    if (shown.current !== list) {
      shown.current = list;
      if (scroller.current) {
        scroller.current.scrollTop = 0;
      }
    }
  }, [list]);
  useLayoutEffect(() => {
    const element = scroller.current;
    return () => {
      if (element && useResultsStore.getState().view) {
        useResultsStore.setState({ scrollTop: element.scrollTop });
      }
    };
  }, []);
  return scroller;
}
