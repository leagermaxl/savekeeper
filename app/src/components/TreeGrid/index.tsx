import { defaultRangeExtractor, useVirtualizer, type Range } from "@tanstack/react-virtual";
import {
  useCallback,
  useLayoutEffect,
  useMemo,
  useRef,
  type KeyboardEvent,
  type ReactNode,
} from "react";

import { parentRow, type Row } from "../../lib/results/rows";
import { isLetter, TypeAhead } from "./keyboard";
import { FIRST_RECT, HEADER_HEIGHT, rowHeight } from "./sizes";

/** What a row stands for. */
export interface TreeNode {
  kind: "group" | "item";
  key: string;
}

/** Where a row is. */
export interface Place {
  /** From 1; the header is the first one. */
  rowIndex: number;
  /** Distance from the top of the list. */
  top: number;
  /** The only row Tab leads to. */
  tabStop: boolean;
}

interface Props<N extends TreeNode> {
  rows: Row<N>[];
  label: string;
  /** Key of the row with the focus. */
  focused: string | undefined;
  /** Another list, e.g. of another filter, starts at the top. */
  list: string;
  /** Where the list is scrolled to when it opens. */
  firstOffset: () => number;
  /** A row with `role="columnheader"`, [`HEADER_HEIGHT`] high. */
  header: ReactNode;
  /** The normalized title, for the search by the first letters. */
  titleOf: (node: N) => string;
  /** A `RowFrame` with the key of its node. */
  renderRow: (row: Row<N>, place: Place) => ReactNode;
  onFocus: (key: string) => void;
  onOpen: (node: N, open: boolean) => void;
  onToggle: (node: N) => void;
  /** Enter on an item. */
  onDetails: (node: N) => void;
  /** The row with the focus and all rows after it are gone. */
  onFocusLost: () => void;
  /** The screen closes; where the list was scrolled to. */
  onClose?: (scrollTop: number) => void;
}

/** Rows in groups with one stop for Tab (SPEC-11 §4.10): only those on the screen are in the page. */
export function TreeGrid<N extends TreeNode>(props: Props<N>) {
  const { rows, label, focused, list, firstOffset, header, titleOf, renderRow } = props;
  const { onFocus, onOpen, onToggle, onDetails, onFocusLost, onClose } = props;
  const scroller = useScroller(list, onClose);
  /** One of the rows has the focus of the page, or had it when it was removed. */
  const hasFocus = useRef(false);
  const typeAhead = useRef(new TypeAhead());

  // Without a focus Tab leads to the first row.
  const current = useMemo(
    () => Math.max(0, focused === undefined ? 0 : indexOf(rows, focused)),
    [rows, focused],
  );
  const heightOf = (index: number) => rowHeight(rows[index]);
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
    initialOffset: firstOffset,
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

  const onKeyDown = (event: KeyboardEvent) => {
    const row = rows[current];
    if (!row || !(event.target as Element).closest("[data-key]")) {
      return;
    }
    const { node, open } = row;
    const moveTo = (index: number) => {
      const at = Math.max(0, Math.min(index, rows.length - 1));
      onFocus((rows[at] as Row<N>).node.key);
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
          onOpen(node, true);
        } else if (open) {
          moveTo(current + 1);
        }
      },
      ArrowLeft: () => {
        const parent = parentRow(rows, current);
        if (open) {
          onOpen(node, false);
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
          onDetails(node);
        } else if (open !== undefined) {
          onOpen(node, !open);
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
      const title = (index: number) => titleOf((rows[index] as Row<N>).node);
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
      aria-label={label}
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
      {header}
      <div role="presentation" className="relative" style={{ height: virtualizer.getTotalSize() }}>
        {virtualizer.getVirtualItems().map(({ index, start }) => {
          const place = {
            rowIndex: index + 2,
            top: start - HEADER_HEIGHT,
            tabStop: index === current,
          };
          return renderRow(rows[index] as Row<N>, place);
        })}
      </div>
    </div>
  );
}

function indexOf(rows: Row<TreeNode>[], key: string): number {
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

function tabStop(tree: HTMLElement | null): HTMLElement | null | undefined {
  return tree?.querySelector<HTMLElement>('[data-key][tabindex="0"]');
}

/** The scrolling part. */
function useScroller(list: string, onClose: ((scrollTop: number) => void) | undefined) {
  const scroller = useRef<HTMLDivElement>(null);
  const shown = useRef(list);
  useLayoutEffect(() => {
    if (shown.current !== list) {
      shown.current = list;
      if (scroller.current) {
        scroller.current.scrollTop = 0;
      }
    }
  }, [list]);
  const latest = useRef(onClose);
  useLayoutEffect(() => {
    latest.current = onClose;
  });
  useLayoutEffect(() => {
    const element = scroller.current;
    return () => {
      if (element) {
        latest.current?.(element.scrollTop);
      }
    };
  }, []);
  return scroller;
}
