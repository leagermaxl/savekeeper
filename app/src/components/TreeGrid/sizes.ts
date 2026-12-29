import type { Row } from "../../lib/results/rows";
import type { TreeNode } from ".";

/** Heights of the rows in px (SPEC-11 §4.11). */
export const GROUP_HEIGHT = 36;
export const ITEM_HEIGHT = 32;
export const HEADER_HEIGHT = 32;

/** The size of the list until the real one is known. */
export const FIRST_RECT = { width: 1000, height: 600 };

export function rowHeight(row: Pick<Row<TreeNode>, "node"> | undefined): number {
  return row?.node.kind === "group" ? GROUP_HEIGHT : ITEM_HEIGHT;
}
