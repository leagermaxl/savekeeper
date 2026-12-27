import type { FindingId } from "../../bindings";
import { REVIEW_KINDS, type ReviewKind } from "./finding";
import type { Group, Item, Tree } from "./tree";

export type Selection = ReadonlySet<FindingId>;

/** One number per finding, by `Item.index`: 1 if it passes the filters. `undefined`: all do. */
export type Visible = Uint8Array | undefined;

/** The numbers of a group (SPEC-11 §4.6). Only findings that pass the filters are in them. */
export interface GroupNumbers {
  /** Findings that pass the filters. */
  visible: number;
  /** All findings. */
  all: number;
  /** «M»: all but the parts of what is selected and the alternatives that are not. */
  total: number;
  /** «N»: those of them that are selected. */
  selected: number;
  /** The same two without the alternatives: what the checkbox of the group is about. */
  plain: number;
  plainSelected: number;
  /** Findings that are saved together with their parents. */
  included: number;
  bytes: number;
  selectedBytes: number;
}

/** The numbers of the whole selection, whatever the filters are. */
export interface Totals {
  /** As in `SelectionTotals`. */
  count: number;
  bytes: number;
  sensitive: number;
  elevation: number;
  /** How many of `count` do not pass the filters. */
  hidden: number;
  /** Findings that are not as the program recommends. */
  changed: number;
  /** Under every button of «Worth checking». */
  review: Record<ReviewKind, { all: number; selected: number }>;
}

export interface Numbers {
  groups: GroupNumbers[];
  totals: Totals;
  /** What every finding adds, by `Item.index`. */
  parts: Uint8Array;
}

// What a finding adds to the numbers.
const VISIBLE = 1;
const SELECTED = 2;
/** Is in `total` of its groups. */
const TAKES_PART = 4;
/** Is in `bytes` of its groups. */
const SIZED = 8;
const INCLUDED = 16;
/** Is in `SelectionTotals`. */
const COUNTED = 32;
const CHANGED = 64;

/** Whether a finding that `item` is a part of is selected: then it is saved with that one. */
export function selectedAbove(item: Item, selection: Selection): Item | undefined {
  for (let it = item; it.nested && it.parent; it = it.parent) {
    if (selection.has(it.parent.key)) {
      return it.parent;
    }
  }
  return undefined;
}

function partOf(item: Item, selection: Selection, visible: Visible): number {
  const { nested, alternative, parent, finding } = item;
  const selected = selection.has(item.key);
  // The rule of `SelectionTotals`: only the parent itself counts, not what is above it.
  const counted = selected && !(nested && parent && selection.has(parent.key));
  const included = selectedAbove(item, selection) !== undefined;
  let part = 0;
  if (selected) {
    part |= SELECTED;
  }
  if (counted) {
    part |= COUNTED;
  }
  if (selected !== finding.default_selected) {
    part |= CHANGED;
  }
  if (!visible || visible[item.index]) {
    part |= VISIBLE;
    if (counted || (!selected && !included && !alternative)) {
      part |= TAKES_PART;
    } else if (included) {
      part |= INCLUDED;
    }
  }
  return part;
}

/** Whether the size of `item` is not in the size of a finding above it in the same group. */
function isSized(item: Item, parts: Uint8Array): boolean {
  if (!has(parts, item, TAKES_PART)) {
    return false;
  }
  for (let it = item; it.nested && it.above; it = it.above) {
    if (has(parts, it.above, TAKES_PART)) {
      return false;
    }
  }
  return true;
}

function has(parts: Uint8Array, { index }: Item, flag: number): boolean {
  return ((parts[index] ?? 0) & flag) !== 0;
}

/** Counts everything. */
export function count({ items, groups }: Tree, selection: Selection, visible: Visible): Numbers {
  const numbers: Numbers = {
    groups: groups.map(() => ({ ...EMPTY_GROUP })),
    totals: {
      count: 0,
      bytes: 0,
      sensitive: 0,
      elevation: 0,
      hidden: 0,
      changed: 0,
      review: {
        unknown: { all: 0, selected: 0 },
        too_large: { all: 0, selected: 0 },
        needs_elevation: { all: 0, selected: 0 },
        conflict: { all: 0, selected: 0 },
      },
    },
    parts: new Uint8Array(items.length),
  };
  for (const item of items) {
    for (let group: Group | undefined = item.group; group; group = group.above) {
      (numbers.groups[group.index] as GroupNumbers).all += 1;
    }
    for (const kind of item.review) {
      numbers.totals.review[kind].all += 1;
    }
  }
  add(numbers, items, selection, visible);
  return numbers;
}

/**
 * Counts again after `changed` were selected or left out: only them and their parts, the rest of
 * a large report stays as it is.
 */
export function recount(
  before: Numbers,
  changed: Item[],
  selection: Selection,
  visible: Visible,
): Numbers {
  const touched = new Set<Item>();
  const touch = (item: Item) => {
    if (!touched.has(item)) {
      touched.add(item);
      item.parts.forEach(touch);
    }
  };
  changed.forEach(touch);
  const { review } = before.totals;
  const numbers: Numbers = {
    groups: before.groups.map((group) => ({ ...group })),
    totals: {
      ...before.totals,
      review: {
        unknown: { ...review.unknown },
        too_large: { ...review.too_large },
        needs_elevation: { ...review.needs_elevation },
        conflict: { ...review.conflict },
      },
    },
    parts: before.parts.slice(),
  };
  const items = [...touched];
  for (const item of items) {
    addPart(numbers, item, -1);
  }
  add(numbers, items, selection, visible);
  return numbers;
}

/** `items` have added nothing to `numbers` yet. */
function add(numbers: Numbers, items: Item[], selection: Selection, visible: Visible): void {
  const { parts } = numbers;
  for (const item of items) {
    parts[item.index] = partOf(item, selection, visible);
  }
  for (const item of items) {
    if (isSized(item, parts)) {
      parts[item.index] = (parts[item.index] ?? 0) | SIZED;
    }
  }
  for (const item of items) {
    addPart(numbers, item, 1);
  }
}

/** Adds what `item` stands for in `parts`, or takes it away. */
function addPart({ groups, totals, parts }: Numbers, item: Item, sign: 1 | -1): void {
  const is = (flag: number) => (has(parts, item, flag) ? sign : 0);
  const bytes = item.bytes;
  const takesPart = is(TAKES_PART);
  const selected = has(parts, item, SELECTED) ? takesPart : 0;
  for (let it: Group | undefined = item.group; it; it = it.above) {
    const group = groups[it.index] as GroupNumbers;
    group.visible += is(VISIBLE);
    group.total += takesPart;
    group.selected += selected;
    if (!item.alternative) {
      group.plain += takesPart;
      group.plainSelected += selected;
    }
    group.included += is(INCLUDED);
    group.bytes += is(SIZED) * bytes;
    group.selectedBytes += selected * bytes;
  }
  const counted = is(COUNTED);
  totals.count += counted;
  totals.bytes += counted * bytes;
  totals.sensitive += item.sensitive ? counted : 0;
  totals.elevation += item.needsRights ? counted : 0;
  totals.hidden += has(parts, item, VISIBLE) ? 0 : counted;
  totals.changed += is(CHANGED);
  for (const kind of item.review) {
    totals.review[kind].selected += is(SELECTED);
  }
}

const EMPTY_GROUP: GroupNumbers = {
  visible: 0,
  all: 0,
  total: 0,
  selected: 0,
  plain: 0,
  plainSelected: 0,
  included: 0,
  bytes: 0,
  selectedBytes: 0,
};

/** Whether there is nothing the program could not decide. */
export function nothingToReview({ review }: Totals): boolean {
  return REVIEW_KINDS.every((kind) => review[kind].all === 0);
}

export interface CheckState {
  checked: boolean | "mixed";
  /** Cannot be changed by itself. */
  disabled: boolean;
}

/** The checkbox of a group (SPEC-11 §4.6). */
export function groupState({ total, selected, plain, plainSelected, included }: GroupNumbers): CheckState {
  if (total === 0) {
    // Everything here is saved with findings of other groups.
    return { checked: included > 0, disabled: true };
  }
  if (selected === 0) {
    return { checked: false, disabled: plain === 0 };
  }
  return { checked: plain > 0 && plainSelected === plain ? true : "mixed", disabled: plain === 0 };
}

/** The checkbox of a finding. */
export function itemState(item: Item, selection: Selection): CheckState {
  const included = selectedAbove(item, selection) !== undefined;
  return { checked: included || selection.has(item.key), disabled: included };
}

/**
 * The findings that change when the checkbox of `group` is used, and how. What is inside a
 * selected finding is not selected as well: it is saved with that one. But it is left out
 * together with the group, otherwise it would stay selected without its parent and the group
 * could never be cleared. Alternatives and hidden findings do not change.
 */
export function groupChange(
  group: Group,
  { groups, parts }: Numbers,
  selection: Selection,
): { items: Item[]; selected: boolean } {
  const { checked, disabled } = groupState(groups[group.index] as GroupNumbers);
  const selected = checked !== true;
  if (disabled) {
    return { items: [], selected };
  }
  const items: Item[] = [];
  const visit = (node: Group | Item) => {
    if (
      node.kind === "item" &&
      !node.alternative &&
      has(parts, node, VISIBLE) &&
      selection.has(node.key) !== selected
    ) {
      items.push(node);
    }
    node.children.forEach(visit);
  };
  visit(group);
  if (!selected) {
    return { items, selected };
  }
  const willBe = new Set(selection);
  for (const { key } of items) {
    willBe.add(key);
  }
  return { items: items.filter((item) => !selectedAbove(item, willBe)), selected };
}
