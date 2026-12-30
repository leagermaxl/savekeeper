import { normalize } from "../fuzzy";
import type { GroupNumbers, Visible } from "./numbers";
import type { Group, Item, Node, Tree } from "./tree";

export type Column = "title" | "reason" | "size" | "date" | "score";

export interface Sort {
  column: Column;
  descending: boolean;
}

/** The most important first. */
export const DEFAULT_SORT: Sort = { column: "score", descending: true };

/** Numbers and dates start with the largest one, texts with «A». */
export function startsDescending(column: Column): boolean {
  return column === "size" || column === "date" || column === "score";
}

/** A row of the list on the screen; `N` is another kind of a tree. */
export interface Row<N = Node> {
  node: N;
  /** From 1, like `aria-level`. */
  level: number;
  /** Among the `siblings` rows of the same parent, from 1. */
  position: number;
  siblings: number;
  /** `undefined`: nothing is under it. */
  open: boolean | undefined;
}

/** The texts of the tree in the language of the UI. */
export interface Texts {
  /** By `Item.index`. */
  items: string[];
  /** By `Group.index`. */
  groups: string[];
  /** The short reason of a finding. */
  reason: (item: Item) => string;
}

export function textOf(node: Node, texts: Texts): string {
  return (node.kind === "item" ? texts.items : texts.groups)[node.index] ?? "";
}

type Key = string | number;

/** What stands under every row, sorted. Sorted once, when it is needed for the first time. */
export class Order {
  private readonly sorted = new Map<Node, Node[]>();
  private readonly titles = new Map<Node, string>();
  private top: Group[] | undefined;

  constructor(
    private readonly texts: Texts,
    private readonly sort: Sort,
  ) {}

  /** What stands under `node` and is visible. A hidden finding gives its place to its parts. */
  children(node: Node, visible: Visible, numbers: GroupNumbers[]): Node[] {
    const all = this.all(node);
    if (!visible) {
      return all;
    }
    const isShown = ({ kind, index }: Node) =>
      Boolean(kind === "group" ? numbers[index]?.visible : visible[index]);
    const promoted: Node[] = [];
    const promote = (hidden: Node) => {
      for (const part of hidden.kind === "item" ? hidden.children : []) {
        if (isShown(part)) {
          promoted.push(part);
        } else {
          promote(part);
        }
      }
    };
    const shown = all.filter((child) => {
      if (!isShown(child)) {
        promote(child);
        return false;
      }
      return true;
    });
    return promoted.length > 0 ? this.sortNodes(shown.concat(promoted)) : shown;
  }

  /** The top level: the categories have an order of their own, the apps are sorted. */
  roots({ roots }: Tree): Group[] {
    return (this.top ??= roots.some(({ category }) => category)
      ? roots
      : [
          ...(this.sortNodes(roots.filter(({ app }) => app)) as Group[]),
          ...roots.filter(({ app }) => !app),
        ]);
  }

  /** The normalized title, for comparing. */
  title(node: Node): string {
    let title = this.titles.get(node);
    if (title === undefined) {
      title = normalize(textOf(node, this.texts));
      this.titles.set(node, title);
    }
    return title;
  }

  private all(node: Node): Node[] {
    let sorted = this.sorted.get(node);
    if (!sorted) {
      sorted = this.sortNodes(node.children);
      this.sorted.set(node, sorted);
    }
    return sorted;
  }

  private sortNodes(nodes: Node[]): Node[] {
    const { column, descending } = this.sort;
    const sign = descending ? -1 : 1;
    const text = column === "title" || column === "reason";
    // Comparing 100,000 findings must not work out their keys every time.
    return nodes
      .map((node) => ({ node, key: this.key(node, column) }))
      .sort((a, b) => {
        if (a.key !== b.key) {
          // Without a date or a reason: always at the end.
          if (a.key === NOTHING || b.key === NOTHING) {
            return a.key === NOTHING ? 1 : -1;
          }
          return a.key < b.key ? -sign : sign;
        }
        if (text) {
          return 0;
        }
        const [first, second] = [this.title(a.node), this.title(b.node)];
        return first < second ? -1 : Number(first > second);
      })
      .map(({ node }) => node);
  }

  private key(node: Node, column: Column): Key {
    if (column === "title") {
      return this.title(node);
    }
    if (node.kind === "item") {
      return itemKey(node, column, this.texts);
    }
    if (column === "reason") {
      return NOTHING;
    }
    const keys = node.children.map((child) => this.key(child, column));
    // Of what it has inside, not of what is selected: a click must not move the row.
    return column === "size"
      ? keys.reduce<number>((sum, key) => sum + Number(key), 0)
      : keys.reduce((best, key) => (key > best ? key : best), NOTHING);
  }
}

/** Is less than every date and score. */
const NOTHING = "";

function itemKey(item: Item, column: Exclude<Column, "title">, texts: Texts): Key {
  const { score, stats } = item.finding;
  switch (column) {
    case "reason":
      return normalize(texts.reason(item));
    case "size":
      return item.alternative ? 0 : item.bytes;
    case "date":
      return stats?.newest_mtime ? Date.parse(stats.newest_mtime) : NOTHING;
    case "score":
      return score?.value ?? NOTHING;
  }
}

/** The rows of the open part of the tree, from top to bottom. */
export function buildRows(
  tree: Tree,
  order: Order,
  visible: Visible,
  numbers: GroupNumbers[],
  isOpen: (node: Node) => boolean,
): Row[] {
  const rows: Row[] = [];
  const add = (nodes: Node[], level: number) => {
    nodes.forEach((node, index) => {
      const children = order.children(node, visible, numbers);
      const open = children.length > 0 ? isOpen(node) : undefined;
      rows.push({ node, level, position: index + 1, siblings: nodes.length, open });
      if (open) {
        add(children, level + 1);
      }
    });
  };
  const roots = order.roots(tree);
  const shown = visible ? roots.filter(({ index }) => numbers[index]?.visible) : roots;
  add(shown, 1);
  return rows;
}

/** The row that `index` is under; -1 on the top level. */
export function parentRow(rows: Pick<Row, "level">[], index: number): number {
  const level = rows[index]?.level ?? 0;
  for (let at = index - 1; at >= 0; at -= 1) {
    if ((rows[at]?.level ?? 0) < level) {
      return at;
    }
  }
  return -1;
}
