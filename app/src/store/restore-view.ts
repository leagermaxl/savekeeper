import { create } from "zustand";

import i18n from "../i18n";
import {
  needsFolder,
  RESTORE_FILTERS,
  running,
  sums,
  type RestoreFilter,
  type RestoreSums,
} from "../lib/restore/plan";
import {
  buildRestoreTree,
  countGroups,
  focusIn,
  itemsIn,
  restoreRows,
  type RestoreItem,
  type RestoreNode,
  type RestoreRow,
  type RestoreTree,
  type Shown,
} from "../lib/restore/tree";
import { groupState, type GroupNumbers } from "../lib/results/numbers";
import { useRestoreStore, type RestoreStore } from "./restore";

/** The plan as the tree shows it. */
export interface RestoreView {
  tree: RestoreTree;
  /** What the search has found; `undefined` without a search. */
  found: Uint8Array | undefined;
  shown: Shown;
  numbers: GroupNumbers[];
  rows: RestoreRow[];
  /** Findings under every button above the tree. */
  counts: Record<RestoreFilter, number>;
  /** Names of the running programs. */
  apps: string[];
  sums: RestoreSums;
}

/** The tree of step 2: like `store/results.ts`, without what a plan does not have. */
export interface RestoreViewStore {
  query: string;
  filter: RestoreFilter | undefined;
  /** Key of the row with the focus. */
  focused: string | undefined;
  /** The row is to get the focus as soon as it is on the screen. */
  grabFocus: boolean;
  details: boolean;
  opened: ReadonlySet<string>;
  /** With a filter or a search everything is open but these. */
  closed: ReadonlySet<string>;
  scrollTop: number;
  view: RestoreView | undefined;

  setQuery: (query: string) => void;
  toggleFilter: (filter: RestoreFilter) => void;
  clearFilters: () => void;
  focus: (key: string) => void;
  setOpen: (node: RestoreNode, open: boolean) => void;
  openDetails: (key: string) => void;
  closeDetails: () => void;
}

const FRESH = {
  query: "",
  filter: undefined,
  focused: undefined,
  grabFocus: false,
  details: false,
  opened: new Set<string>(),
  closed: new Set<string>(),
  scrollTop: 0,
  view: undefined,
} satisfies Partial<RestoreViewStore>;

export const useRestoreView = create<RestoreViewStore>()((set, get) => {
  const show = (change: Partial<RestoreViewStore>) => {
    const { plan, choice } = useRestoreStore.getState();
    const now = { ...get(), ...change };
    if (!plan) {
      set(change);
      return;
    }
    set({ ...change, ...look(now, plan, choice, get().view) });
  };
  const other = { closed: FRESH.closed, scrollTop: 0 };
  return {
    ...FRESH,

    setQuery: (query) => {
      if (query !== get().query) {
        show({ ...other, query, filter: undefined });
      }
    },
    toggleFilter: (filter) => {
      show({ ...other, query: "", filter: get().filter === filter ? undefined : filter });
    },
    clearFilters: () => {
      show({ ...other, query: "", filter: undefined, grabFocus: true });
    },
    focus: (key) => {
      if (key !== get().focused) {
        set({ focused: key });
      }
    },
    setOpen: ({ key }, open) => {
      const { opened, closed } = get();
      show(isFiltered(get()) ? { closed: having(closed, key, !open) } : { opened: having(opened, key, open) });
    },
    openDetails: (key) => {
      set({ focused: key, details: true });
    },
    closeDetails: () => {
      set({ details: false, grabFocus: true });
    },
  };
});

function look(
  state: RestoreViewStore,
  plan: NonNullable<RestoreStore["plan"]>,
  choice: RestoreStore["choice"],
  before: RestoreView | undefined,
): Partial<RestoreViewStore> {
  const { query, opened, closed, focused } = state;
  const { findings } = plan;
  const same = before?.tree.items.length === findings.length &&
    findings.every((it, index) => before.tree.items[index]?.finding === it);
  const tree = same ? before.tree : buildRestoreTree(findings, i18n.t);
  const { apps, findings: isRunning } = running(plan);
  const has: Record<RestoreFilter, (item: RestoreItem) => boolean> = {
    nowhere: ({ finding }) => needsFolder(finding, choice.folders),
    conflicts: ({ finding }) => finding.conflicts > 0,
    running: ({ key }) => isRunning.has(key),
  };
  const counts = Object.fromEntries(
    RESTORE_FILTERS.map((it) => [it, tree.items.filter(has[it]).length]),
  ) as Record<RestoreFilter, number>;
  // A button that is not there any more can not be released.
  const filter = state.filter && counts[state.filter] > 0 ? state.filter : undefined;
  const found = tree.search.search(query);
  const shown =
    filter || found
      ? Uint8Array.from(tree.items, (it) =>
          Number((!found || found[it.index] === 1) && (!filter || has[filter](it))),
        )
      : undefined;
  const numbers = countGroups(tree, choice.excluded, shown);
  const isOpen = shown ? (key: string) => !closed.has(key) : (key: string) => opened.has(key);
  const rows = restoreRows(tree, shown, numbers, isOpen);
  return {
    filter,
    focused: focusIn(focused, before?.rows ?? [], rows, tree, shown),
    view: { tree, found, shown, numbers, rows, counts, apps, sums: sums(findings, choice.excluded) },
  };
}

export function isFiltered({ query, filter }: Pick<RestoreViewStore, "query" | "filter">): boolean {
  return filter !== undefined || query.trim() !== "";
}

/** The mark of a row. */
export function checkState(node: RestoreNode, { numbers }: RestoreView) {
  if (node.kind === "group") {
    return groupState(numbers[node.index] as GroupNumbers);
  }
  const { restorable, id } = node.finding;
  const { excluded } = useRestoreStore.getState().choice;
  return { checked: restorable && !excluded.has(id), disabled: !restorable };
}

/**
 * The findings that change when the mark of `node` is used, and how; `undefined`: it is off. A
 * group that is cleared also leaves out what has no place yet: after an installation nothing in
 * it comes back by itself.
 */
export function markChange(node: RestoreNode): { ids: string[]; wanted: boolean } | undefined {
  const { view } = useRestoreView.getState();
  const state = view && checkState(node, view);
  if (!state || state.disabled) {
    return undefined;
  }
  const items = node.kind === "group" ? itemsIn(node, view.shown) : [node];
  return { ids: items.map(({ key }) => key), wanted: state.checked !== true };
}

function having(keys: ReadonlySet<string>, key: string, present: boolean): ReadonlySet<string> {
  const next = new Set(keys);
  if (present) {
    next.add(key);
  } else {
    next.delete(key);
  }
  return next;
}

// Another plan or another choice: other rows, numbers and sums.
useRestoreStore.subscribe((now, before) => {
  if (now.backup !== before.backup) {
    useRestoreView.setState(FRESH);
  }
  if (now.plan && (now.plan !== before.plan || now.choice !== before.choice)) {
    const state = useRestoreView.getState();
    useRestoreView.setState(look(state, now.plan, now.choice, state.view));
  }
});

// The titles are translated once for the whole tree.
i18n.on("languageChanged", () => {
  const { plan, choice } = useRestoreStore.getState();
  if (plan) {
    useRestoreView.setState(look(useRestoreView.getState(), plan, choice, undefined));
  }
});
