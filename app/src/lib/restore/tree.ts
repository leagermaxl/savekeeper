import type { TFunction } from "i18next";

import type { Category, FindingId, RestoreFindingDto } from "../../bindings";
import { CATEGORIES } from "../category";
import { findingTitle } from "../finding-title";
import { normalize, TextIndex } from "../fuzzy";
import type { GroupNumbers } from "../results/numbers";
import type { Row } from "../results/rows";

/** A finding of the open backup. */
export interface RestoreItem {
  kind: "item";
  /** Id of the finding. */
  key: FindingId;
  /** Its number: `RestoreTree.items[index]`. */
  index: number;
  finding: RestoreFindingDto;
  /** In the language of the UI; the backup may have keys of texts. */
  title: string;
  /** The innermost group. */
  group: RestoreGroup;
}

export interface RestoreGroup {
  kind: "group";
  key: string;
  /** Its number: `RestoreTree.groups[index]`. */
  index: number;
  category: Category;
  /** Inside a category: the findings of one app. */
  app: string | undefined;
  title: string;
  above: RestoreGroup | undefined;
  children: RestoreNode[];
}

export type RestoreNode = RestoreGroup | RestoreItem;
export type RestoreRow = Row<RestoreNode>;

/** The findings of a plan in groups, sorted by the title. */
export interface RestoreTree {
  items: RestoreItem[];
  groups: RestoreGroup[];
  /** The categories. */
  roots: RestoreGroup[];
  /** For the search by the title, the app and the place. */
  search: TextIndex;
}

/**
 * «Category → app → finding», as on «Results» (SPEC-11 §4.10): an app with a single finding needs
 * no group of its own.
 */
export function buildRestoreTree(findings: RestoreFindingDto[], t: TFunction): RestoreTree {
  const groups: RestoreGroup[] = [];
  const add = (group: Omit<RestoreGroup, "kind" | "index" | "children">) => {
    const added: RestoreGroup = { ...group, kind: "group", index: groups.length, children: [] };
    groups.push(added);
    return added;
  };
  const present = new Set(findings.map(({ category }) => category));
  const roots = CATEGORIES.filter((category) => present.has(category)).map((category) =>
    add({ key: category, category, app: undefined, title: t(`category.${category}`), above: undefined }),
  );
  const byCategory = new Map(roots.map((root) => [root.category, root]));

  const keyOf = ({ category, app }: RestoreFindingDto) => `${category}/app:${String(app)}`;
  const count = new Map<string, number>();
  for (const finding of findings) {
    count.set(keyOf(finding), (count.get(keyOf(finding)) ?? 0) + 1);
  }
  const apps = new Map<string, RestoreGroup>();
  const items = findings.map((finding, index): RestoreItem => {
    const { id, category, app } = finding;
    let group = byCategory.get(category) as RestoreGroup;
    const key = keyOf(finding);
    if (app !== null && (count.get(key) ?? 0) > 1) {
      let own = apps.get(key);
      if (!own) {
        own = add({ key, category, app, title: app, above: group });
        apps.set(key, own);
        group.children.push(own);
      }
      group = own;
    }
    const title = findingTitle(t, finding.title);
    const item: RestoreItem = { kind: "item", key: id, index, finding, title, group };
    group.children.push(item);
    return item;
  });
  for (const group of groups) {
    group.children = sorted(group.children);
  }
  const search = new TextIndex(
    items.map(({ title, finding: { app, target, registry } }) =>
      [title, app, target, registry?.key].filter(Boolean).join("\n"),
    ),
  );
  return { items, groups, roots, search };
}

function sorted(nodes: RestoreNode[]): RestoreNode[] {
  return nodes
    .map((node) => ({ node, key: normalize(node.title) }))
    .sort((a, b) => (a.key < b.key ? -1 : Number(a.key > b.key)))
    .map(({ node }) => node);
}

/** 1 for every item that is shown, by `RestoreItem.index`; `undefined`: all are. */
export type Shown = Uint8Array | undefined;

const isShown = (shown: Shown, { index }: RestoreItem) => !shown || shown[index] === 1;

/** The numbers of every group: of the findings that can go back and are shown. */
export function countGroups(
  { items, groups }: RestoreTree,
  excluded: ReadonlySet<FindingId>,
  shown: Shown,
): GroupNumbers[] {
  const numbers = groups.map(
    (): GroupNumbers => ({
      visible: 0,
      all: 0,
      total: 0,
      selected: 0,
      plain: 0,
      plainSelected: 0,
      included: 0,
      bytes: 0,
      selectedBytes: 0,
    }),
  );
  for (const item of items) {
    const { restorable, size } = item.finding;
    const visible = isShown(shown, item);
    const counts = visible && restorable;
    const selected = counts && !excluded.has(item.key);
    for (let it: RestoreGroup | undefined = item.group; it; it = it.above) {
      const group = numbers[it.index] as GroupNumbers;
      group.all += 1;
      group.visible += Number(visible);
      group.total += Number(counts);
      group.plain += Number(counts);
      group.selected += Number(selected);
      group.plainSelected += Number(selected);
      group.bytes += counts ? size : 0;
      group.selectedBytes += selected ? size : 0;
    }
  }
  return numbers;
}

/** The shown findings of a group, also in the groups inside. */
export function itemsIn(group: RestoreGroup, shown: Shown): RestoreItem[] {
  return group.children.flatMap((node) => {
    if (node.kind === "group") {
      return itemsIn(node, shown);
    }
    return isShown(shown, node) ? [node] : [];
  });
}

/** The rows of the open part of the tree, from top to bottom. */
export function restoreRows(
  { roots }: RestoreTree,
  shown: Shown,
  numbers: GroupNumbers[],
  isOpen: (key: string) => boolean,
): RestoreRow[] {
  const rows: RestoreRow[] = [];
  const add = (nodes: RestoreNode[], level: number) => {
    const visible = nodes.filter((node) =>
      node.kind === "group" ? numbers[node.index]?.visible : isShown(shown, node),
    );
    visible.forEach((node, index) => {
      const open = node.kind === "group" ? isOpen(node.key) : undefined;
      rows.push({ node, level, position: index + 1, siblings: visible.length, open });
      if (node.kind === "group" && open) {
        add(node.children, level + 1);
      }
    });
  };
  add(roots, 1);
  return rows;
}

/**
 * The key of the row that gets the focus when the rows change (SPEC-11 §4.10): in a closed group
 * its row, after a filter the next one that is still there. `undefined`: there is none.
 */
export function focusIn(
  focused: string | undefined,
  before: RestoreRow[],
  rows: RestoreRow[],
  { items }: RestoreTree,
  shown: Shown,
): string | undefined {
  const keys = new Set(rows.map(({ node }) => node.key));
  if (focused === undefined || keys.has(focused)) {
    return focused;
  }
  const item = items.find(({ key }) => key === focused);
  if (item && isShown(shown, item)) {
    for (let it: RestoreGroup | undefined = item.group; it; it = it.above) {
      if (keys.has(it.key)) {
        return it.key;
      }
    }
  }
  const at = before.findIndex(({ node }) => node.key === focused);
  const after = at === -1 ? [] : before.slice(at);
  return after.find(({ node }) => keys.has(node.key))?.node.key;
}
