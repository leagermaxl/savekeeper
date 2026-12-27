import type { FindingId } from "../../bindings";
import type { Numbers, Visible } from "./numbers";
import type { Row } from "./rows";
import type { Node, Tree } from "./tree";

/** The row with the focus. */
export interface Focus {
  /** Its key. */
  focused: string | undefined;
  /** The finding, if it is not a group. */
  focusedId: FindingId | undefined;
}

export function focusOn(node: Node | undefined): Focus {
  return { focused: node?.key, focusedId: node?.kind === "item" ? node.key : undefined };
}

interface Shown {
  tree: Tree;
  rows: Row[];
  visible: Visible;
  numbers: Numbers;
}

/**
 * The focus after a change of the rows. In a closed group its row leaves it to the closest one
 * above; if a filter has hidden the row, the next one that is still there has it (SPEC-11 §4.10).
 * A finding that is not in the report any more leaves it to a neighbour (§4.13). `undefined`: it
 * stays where it is.
 */
export function focusAfter(
  focused: string | undefined,
  before: Row[],
  { tree, rows, visible, numbers }: Shown,
): Focus | undefined {
  if (focused === undefined || rows.some(({ node }) => node.key === focused)) {
    return undefined;
  }
  const keys = new Set(rows.map(({ node }) => node.key));
  const at = before.findIndex(({ node }) => node.key === focused);
  let next: Node | undefined = tree.byId.get(focused) ?? tree.groups.find((it) => it.key === focused);
  if (!next && before[at]?.node.kind === "item") {
    return focusOn(neighbours(before, at).find(({ key }) => keys.has(key)));
  }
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
  if (!next && at !== -1) {
    next = before.slice(at).find(({ node }) => keys.has(node.key))?.node;
  }
  return focusOn(next);
}

/** The rows near `at`, the best one first: the next one beside it, those above, those below. */
function neighbours(rows: Row[], at: number): Node[] {
  const level = rows[at]?.level ?? 0;
  const below = rows.slice(at + 1);
  const outside = below.find((row) => row.level <= level);
  const beside = outside?.level === level ? [outside] : [];
  return [...beside, ...rows.slice(0, at).reverse(), ...below].map(({ node }) => node);
}
