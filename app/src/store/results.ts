import { create } from "zustand";

import { SelectionQueue } from "../api/selection";
import { commands, type FindingId, type ScanReport } from "../bindings";
import i18n from "../i18n";
import type { TextIndex } from "../lib/fuzzy";
import { countFilters, NO_FILTERS, visibleItems, type Filters } from "../lib/results/filters";
import type { ReviewKind } from "../lib/results/finding";
import {
  count,
  groupChange,
  itemState,
  recount,
  type Numbers,
  type Selection,
  type Visible,
} from "../lib/results/numbers";
import {
  buildRows,
  DEFAULT_SORT,
  Order,
  startsDescending,
  type Column,
  type Row,
  type Sort,
  type Texts,
} from "../lib/results/rows";
import { regroupedTexts, searchIndex, treeTexts } from "../lib/results/texts";
import { buildTree, type Grouping, type Item, type Node, type Tree } from "../lib/results/tree";
import { useToastStore } from "./toast";

/** The open report and what is made of it. */
export interface View {
  report: ScanReport;
  recommended: Selection;
  /** Brings the changes of the selection to the backend. */
  queue: SelectionQueue;
  tree: Tree;
  texts: Texts;
  order: Order;
  index: TextIndex;
  /** What the search has found; `undefined` without a search. */
  found: Uint8Array | undefined;
  visible: Visible;
  numbers: Numbers;
  rows: Row[];
}

/** The screen «Results» (SPEC-11 §4.6). It stays while the user is on another screen. */
export interface ResultsStore {
  grouping: Grouping;
  filters: Filters;
  query: string;
  /** An optimistic copy; the backend has the real one. */
  selected: Selection;
  /** The finding with the focus, if it is not on a group. */
  focusedId: FindingId | undefined;

  sort: Sort;
  /** Key of the row with the focus. */
  focused: string | undefined;
  /** The row is to get the focus as soon as it is on the screen. */
  grabFocus: boolean;
  /** Rows the user has opened. */
  opened: ReadonlySet<string>;
  /** While there is a filter everything is open but these. */
  closed: ReadonlySet<string>;
  /** Where the list is scrolled to; the screen itself keeps it. */
  scrollTop: number;
  /** A finding to show as soon as there is a report. */
  wanted: FindingId | undefined;
  view: View | undefined;

  /**
   * The report and the selection of the backend. `asked` is `selected` when it was asked for: if
   * the user has changed it since, the answer is old.
   */
  load: (report: ScanReport, selected: FindingId[], asked: Selection) => void;
  /** Another report is open in the backend. */
  close: () => void;
  setGrouping: (grouping: Grouping) => void;
  setSort: (column: Column) => void;
  /** Every other filter releases the button of «Worth checking». */
  setFilters: (filters: Partial<Omit<Filters, "review">>) => void;
  setQuery: (query: string) => void;
  toggleReview: (review: ReviewKind) => void;
  clearFilters: () => void;
  focus: (key: string) => void;
  setOpen: (node: Node, open: boolean) => void;
  /** Uses the checkbox of a row. Returns whether it is selected now, if that has changed. */
  toggle: (node: Node) => boolean | undefined;
  /** Back to what the program recommends. */
  reset: () => void;
  /** Sends the last clicks at once. Returns whether the backend has them all. */
  saved: () => Promise<boolean>;
  /** The language is another one: titles, reasons and everything that depends on them. */
  translate: () => void;
  /** Shows a finding and gives it the focus, whatever is hidden now. */
  reveal: (id: FindingId) => void;
}

const FRESH = {
  filters: NO_FILTERS,
  query: "",
  selected: new Set<FindingId>(),
  focusedId: undefined,
  focused: undefined,
  grabFocus: false,
  opened: new Set<string>(),
  closed: new Set<string>(),
  scrollTop: 0,
};

export const useResultsStore = create<ResultsStore>()((set, get) => {
  /** `change`, and the rows and the focus that follow from it. */
  const show = (change: Partial<ResultsStore>, view: View) => {
    const next = { ...get(), ...change };
    const { tree, order, visible, numbers } = view;
    const { opened, closed } = next;
    // Everything that a filter has found is open.
    const isOpen = visible
      ? ({ key }: Node) => !closed.has(key)
      : ({ key }: Node) => opened.has(key);
    const rows = buildRows(tree, order, visible, numbers.groups, isOpen);
    const shown = { ...view, rows };
    set({ ...change, view: shown, ...focusAfter(next.focused, get().view?.rows ?? [], shown) });
  };

  /** Other filters or another search: what they find is open. */
  const filter = (filters: Filters, query: string) => {
    const { view, selected } = get();
    const change = { filters, query, closed: FRESH.closed, scrollTop: 0 };
    if (!view) {
      set(change);
      return;
    }
    const found = query === get().query ? view.found : view.index.search(query);
    const visible = visibleItems(view.tree, filters, found, selected);
    const numbers = count(view.tree, selected, visible);
    show(change, { ...view, found, visible, numbers });
  };

  /** The selection is another one. Without `changed` everything is counted again. */
  const select = (selected: Selection, changed?: Item[]) => {
    const { view, filters } = get();
    if (!view) {
      return;
    }
    const { tree } = view;
    if (filters.onlySelected) {
      const visible = visibleItems(tree, filters, view.found, selected);
      show({ selected }, { ...view, visible, numbers: count(tree, selected, visible) });
      return;
    }
    const numbers = changed
      ? recount(view.numbers, changed, selected, view.visible)
      : count(tree, selected, view.visible);
    set({ selected, view: { ...view, numbers } });
  };

  const newQueue = (selected: FindingId[], recommended: Selection) => {
    const queue: SelectionQueue = new SelectionQueue(
      selected,
      recommended,
      { update: commands.updateSelection, reset: commands.resetSelection },
      (selection, error) => {
        select(selection);
        useToastStore.getState().showFailure(i18n.t("screen.results.selection_failed"), error);
      },
    );
    return queue;
  };

  return {
    ...FRESH,
    grouping: "category",
    sort: DEFAULT_SORT,
    wanted: undefined,
    view: undefined,

    load: (report, ids, asked) => {
      const { view, selected: shown, wanted, grouping, close } = get();
      const recommended =
        view?.report === report
          ? view.recommended
          : new Set(report.findings.filter((it) => it.default_selected).map(({ id }) => id));
      if (view?.report === report) {
        // The answer is about the same report: only the selection may be another one.
        const same = ids.length === shown.size && ids.every((id) => shown.has(id));
        if (shown === asked && !same) {
          view.queue.abandon();
          set({ view: { ...view, queue: newQueue(ids, recommended) } });
          select(new Set(ids));
        }
      } else {
        close();
        const selected = new Set(ids);
        const queue = newQueue(ids, recommended);
        const tree = buildTree(report, grouping);
        const texts = treeTexts(tree);
        show(
          { selected },
          {
            report,
            recommended,
            queue,
            tree,
            texts,
            order: new Order(texts, get().sort),
            index: searchIndex(tree, texts),
            // `close` has cleared the filters.
            found: undefined,
            visible: undefined,
            numbers: count(tree, selected, undefined),
            rows: [],
          },
        );
      }
      if (wanted !== undefined) {
        set({ wanted: undefined });
        get().reveal(wanted);
      }
    },
    close: () => {
      get().view?.queue.abandon();
      set({ ...FRESH, view: undefined });
    },
    setGrouping: (grouping) => {
      const { view, selected, sort } = get();
      if (!view) {
        set({ grouping });
      } else if (grouping !== get().grouping) {
        // The findings keep their numbers: what is known about them stays.
        const tree = buildTree(view.report, grouping);
        const texts = regroupedTexts(view.texts, tree);
        const numbers = count(tree, selected, view.visible);
        const order = new Order(texts, sort);
        show({ grouping, scrollTop: 0 }, { ...view, tree, texts, order, numbers });
      }
    },
    setSort: (column) => {
      const { sort, view } = get();
      const descending = sort.column === column ? !sort.descending : startsDescending(column);
      const next = { column, descending };
      if (view) {
        show({ sort: next }, { ...view, order: new Order(view.texts, next) });
      } else {
        set({ sort: next });
      }
    },
    setFilters: (filters) => {
      filter({ ...get().filters, review: undefined, ...filters }, get().query);
    },
    setQuery: (query) => {
      if (query !== get().query) {
        filter({ ...get().filters, review: undefined }, query);
      }
    },
    toggleReview: (review) => {
      const pressed = get().filters.review === review;
      filter(pressed ? NO_FILTERS : { ...NO_FILTERS, review }, "");
    },
    clearFilters: () => {
      filter(NO_FILTERS, "");
    },
    focus: (key) => {
      const { focused, view } = get();
      if (key !== focused) {
        set({ focused: key, focusedId: view?.tree.byId.has(key) ? key : undefined });
      }
    },
    setOpen: ({ key }, open) => {
      const { view, closed, opened } = get();
      if (view) {
        show(
          view.visible
            ? { closed: withKey(closed, key, !open) }
            : { opened: withKey(opened, key, open) },
          view,
        );
      }
    },
    toggle: (node) => {
      const { view, selected } = get();
      if (!view) {
        return undefined;
      }
      let change: { items: Item[]; selected: boolean };
      if (node.kind === "group") {
        change = groupChange(node, view.numbers, selected);
      } else {
        const { checked, disabled } = itemState(node, selected);
        change = { items: disabled ? [] : [node], selected: checked !== true };
      }
      if (change.items.length === 0) {
        return undefined;
      }
      const next = new Set(selected);
      for (const { key } of change.items) {
        if (change.selected) {
          next.add(key);
        } else {
          next.delete(key);
        }
      }
      select(next, change.items);
      view.queue.change(change.items.map(({ key: id }) => ({ id, selected: change.selected })));
      return change.selected;
    },
    reset: () => {
      const { view } = get();
      if (view) {
        select(view.recommended);
        view.queue.reset();
      }
    },
    saved: () => get().view?.queue.settled() ?? Promise.resolve(true),
    translate: () => {
      const { view, sort, query, filters, selected } = get();
      if (view) {
        const { tree } = view;
        const texts = treeTexts(tree);
        const index = searchIndex(tree, texts);
        const found = index.search(query);
        const visible = visibleItems(tree, filters, found, selected);
        const numbers = count(tree, selected, visible);
        show({}, { ...view, texts, index, order: new Order(texts, sort), found, visible, numbers });
      }
    },
    reveal: (id) => {
      const { view, opened } = get();
      if (!view) {
        set({ wanted: id });
        return;
      }
      const item = view.tree.byId.get(id);
      if (!item) {
        return;
      }
      const keys = new Set(opened);
      for (let it = item.above; it; it = it.above) {
        keys.add(it.key);
      }
      for (let it: Item["group"] | undefined = item.group; it; it = it.above) {
        keys.add(it.key);
      }
      // Before the filters go: they put the focus on a row they have not hidden.
      set({ opened: keys, focused: id, focusedId: id });
      filter(NO_FILTERS, "");
      set({ grabFocus: true });
    },
  };
});

// The titles are translated once for the whole tree.
i18n.on("languageChanged", () => {
  useResultsStore.getState().translate();
});

/** Whether there is a filter or a search. */
export function isFiltered({ filters, query }: Pick<ResultsStore, "filters" | "query">): boolean {
  return filters.review !== undefined || countFilters(filters) > 0 || query.trim() !== "";
}

/**
 * The focus after a change of the rows. In a closed group its row leaves it to the closest one
 * above; if a filter has hidden the row, the next one that is still there has it (SPEC-11 §4.10).
 */
function focusAfter(
  focused: string | undefined,
  before: Row[],
  { tree, rows, visible, numbers }: View,
): Pick<ResultsStore, "focused" | "focusedId"> | object {
  if (focused === undefined || rows.some(({ node }) => node.key === focused)) {
    return {};
  }
  const keys = new Set(rows.map(({ node }) => node.key));
  let next: Node | undefined = tree.byId.get(focused) ?? tree.groups.find((it) => it.key === focused);
  const filtered =
    next?.kind === "item"
      ? visible?.[next.index] === 0
      : next !== undefined && numbers.groups[next.index]?.visible === 0;
  if (filtered) {
    next = undefined;
  }
  while (next && !keys.has(next.key)) {
    next = next.above ?? (next.kind === "item" ? next.group : undefined);
  }
  if (!next) {
    const at = before.findIndex(({ node }) => node.key === focused);
    next = at === -1 ? undefined : before.slice(at).find(({ node }) => keys.has(node.key))?.node;
  }
  return { focused: next?.key, focusedId: next?.kind === "item" ? next.key : undefined };
}

function withKey(keys: ReadonlySet<string>, key: string, present: boolean): ReadonlySet<string> {
  const next = new Set(keys);
  if (present) {
    next.add(key);
  } else {
    next.delete(key);
  }
  return next;
}
