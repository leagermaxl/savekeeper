import { create } from "zustand";

import { SelectionQueue } from "../api/selection";
import { commands, type FindingId, type ScanReport } from "../bindings";
import i18n from "../i18n";
import type { TextIndex } from "../lib/fuzzy";
import { countFilters, NO_FILTERS, visibleItems, type Filters } from "../lib/results/filters";
import type { ReviewKind } from "../lib/results/finding";
import { focusAfter } from "../lib/results/focus";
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
  /**
   * The row is to get the focus as soon as it is on the screen. `polite`: the user has not asked
   * for it just now, whoever is typing goes on.
   */
  grabFocus: boolean | "polite";
  /** The details of the row with the focus are open. */
  details: boolean;
  /** Rows the user has opened. */
  opened: ReadonlySet<string>;
  /** While there is a filter everything is open but these. */
  closed: ReadonlySet<string>;
  /** Where the list is scrolled to; the screen itself keeps it. */
  scrollTop: number;
  /**
   * A finding to show as soon as the report comes; `added` is one the user has just added. It
   * gives way to one the user has asked for in the Journal.
   */
  wanted: { id: FindingId; added: boolean } | undefined;
  view: View | undefined;

  /**
   * The report and the selection of the backend. `asked` is `selected` when it was asked for: if
   * the user has changed it since, the answer is old. If findings were added to the open report
   * or taken out of it, everything the user has set up stays (SPEC-11 §4.13).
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
  /**
   * Shows a finding and gives it the focus. The filters go away; for one that was `added` only
   * if they hide it.
   */
  reveal: (id: FindingId, added?: boolean) => void;
  /** `reveal` for a finding that comes with the next answer of the backend. */
  revealAdded: (id: FindingId) => void;
  /** Shows the details of a finding; they stay open for other rows. */
  openDetails: (key: string) => void;
  /** The focus goes back to the row. */
  closeDetails: () => void;
}

const FRESH = {
  filters: NO_FILTERS,
  query: "",
  selected: new Set<FindingId>(),
  focusedId: undefined,
  focused: undefined,
  grabFocus: false,
  details: false,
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
      const { view, selected: shown, wanted, close } = get();
      if (view?.report === report) {
        // The answer is about the same report: only the selection may be another one.
        const same = ids.length === shown.size && ids.every((id) => shown.has(id));
        if (shown === asked && !same) {
          view.queue.abandon();
          set({ view: { ...view, queue: newQueue(ids, view.recommended) } });
          select(new Set(ids));
        }
      } else {
        if (view?.report.scan_id === report.scan_id) {
          view.queue.abandon();
        } else {
          close();
        }
        const selected = new Set(ids);
        const recommended = new Set(
          report.findings.filter((it) => it.default_selected).map(({ id }) => id),
        );
        const { grouping, sort, query, filters } = get();
        const tree = buildTree(report, grouping);
        const texts = treeTexts(tree);
        const index = searchIndex(tree, texts);
        const found = index.search(query);
        const visible = visibleItems(tree, filters, found, selected);
        show(
          { selected },
          {
            report,
            recommended,
            queue: newQueue(ids, recommended),
            tree,
            texts,
            order: new Order(texts, sort),
            index,
            found,
            visible,
            numbers: count(tree, selected, visible),
            rows: [],
          },
        );
      }
      if (wanted) {
        set({ wanted: undefined });
        get().reveal(wanted.id, wanted.added);
      }
    },
    close: () => {
      const { view, wanted } = get();
      view?.queue.abandon();
      // What was added is in the old report; what the Journal has asked for may be in the new one.
      set({ ...FRESH, view: undefined, wanted: wanted?.added ? undefined : wanted });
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
    reveal: (id, added = false) => {
      const { view, opened, closed, revealAdded } = get();
      if (!view) {
        if (added) {
          revealAdded(id);
        } else {
          set({ wanted: { id, added } });
        }
        return;
      }
      set({ wanted: undefined });
      const item = view.tree.byId.get(id);
      if (!item) {
        return;
      }
      const above: string[] = [];
      for (let it = item.above; it; it = it.above) {
        above.push(it.key);
      }
      for (let it: Item["group"] | undefined = item.group; it; it = it.above) {
        above.push(it.key);
      }
      // Before the filters change: they put the focus on a row they have not hidden.
      set({ focused: id, focusedId: id, opened: new Set([...opened, ...above]) });
      if (added && view.visible?.[item.index] !== 0) {
        show({ closed: new Set([...closed].filter((key) => !above.includes(key))) }, view);
      } else {
        filter(NO_FILTERS, "");
      }
      set({ grabFocus: added ? "polite" : true });
    },
    revealAdded: (id) => {
      const { wanted } = get();
      if (!wanted || wanted.added) {
        set({ wanted: { id, added: true } });
      }
    },
    openDetails: (key) => {
      get().focus(key);
      set({ details: true });
    },
    closeDetails: () => {
      set({ details: false, grabFocus: true });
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

function withKey(keys: ReadonlySet<string>, key: string, present: boolean): ReadonlySet<string> {
  const next = new Set(keys);
  if (present) {
    next.add(key);
  } else {
    next.delete(key);
  }
  return next;
}
