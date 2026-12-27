import type { Category } from "../../bindings";
import type { EvidenceKind, ReviewKind } from "./finding";
import { itemState, type Selection, type Visible } from "./numbers";
import type { Item, Tree } from "./tree";

export interface Filters {
  /** None: all of them. */
  categories: Category[];
  onlySelected: boolean;
  onlySensitive: boolean;
  /** A button of «Worth checking»; no other filter works together with it (SPEC-11 §4.13). */
  review: ReviewKind | undefined;
  minBytes: number | undefined;
  maxBytes: number | undefined;
  /** None: all of them. */
  sources: EvidenceKind[];
}

export const NO_FILTERS: Filters = {
  categories: [],
  onlySelected: false,
  onlySensitive: false,
  review: undefined,
  minBytes: undefined,
  maxBytes: undefined,
  sources: [],
};

/** How many kinds of filters the menu «Filters» has switched on. */
export function countFilters(filters: Filters): number {
  const { categories, onlySelected, onlySensitive, minBytes, maxBytes, sources } = filters;
  return [
    categories.length > 0,
    onlySelected,
    onlySensitive,
    minBytes !== undefined || maxBytes !== undefined,
    sources.length > 0,
  ].filter(Boolean).length;
}

/**
 * The findings that pass `filters` and are among `found` by the search; `undefined` if there is
 * neither a filter nor a search.
 */
export function visibleItems(
  { items }: Tree,
  filters: Filters,
  found: Uint8Array | undefined,
  selection: Selection,
): Visible {
  const { review } = filters;
  if (review === undefined && !found && countFilters(filters) === 0) {
    return undefined;
  }
  const categories = new Set(filters.categories);
  const sources = new Set(filters.sources);
  const { minBytes = 0, maxBytes = Infinity, onlySelected, onlySensitive } = filters;
  const passes = (item: Item) =>
    (!found || found[item.index] === 1) &&
    (review === undefined || item.review.includes(review)) &&
    (categories.size === 0 || categories.has(item.finding.category)) &&
    (sources.size === 0 || item.sources.some((it) => sources.has(it))) &&
    item.bytes >= minBytes &&
    item.bytes <= maxBytes &&
    (!onlySensitive || item.sensitive) &&
    // Also what is saved with its parent.
    (!onlySelected || itemState(item, selection).checked === true);
  return Uint8Array.from(items, (item) => Number(passes(item)));
}
