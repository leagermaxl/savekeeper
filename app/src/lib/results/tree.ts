import type { AppKind, Category, Finding, FindingId, ScanReport } from "../../bindings";
import { CATEGORIES } from "../category";
import {
  evidenceKind,
  findingBytes,
  isSensitive,
  ownEvidence,
  reviewKinds,
  type EvidenceKind,
  type ReviewKind,
} from "./finding";

export type Grouping = "category" | "app";

/** A finding and its place in the tree. */
export interface Item {
  kind: "item";
  /** Id of the finding. */
  key: FindingId;
  /** Its number: `Tree.items[index]`. */
  index: number;
  finding: Finding;
  /** Inside another finding, whose files include its own. */
  nested: boolean;
  /** Another way to save its parent. */
  alternative: boolean;
  /** The finding a nested or alternative one belongs to. */
  parent: Item | undefined;
  /** The findings that belong to this one, wherever they stand. */
  parts: Item[];
  /** The finding under which it stands in the tree; without one it stands in its group. */
  above: Item | undefined;
  /** The innermost group. */
  group: Group;
  /** What stands under it. */
  children: Item[];
  bytes: number;
  sensitive: boolean;
  /** Is not saved without administrator rights, which the scan did not have. */
  needsRights: boolean;
  sources: EvidenceKind[];
  review: ReviewKind[];
}

export interface Group {
  kind: "group";
  key: string;
  /** Its number: `Tree.groups[index]`. */
  index: number;
  /** The category, if the group is one or is inside one. */
  category: Category | undefined;
  /** The app; a group with neither has the findings without an app. */
  app: { name: string; kind: AppKind } | undefined;
  above: Group | undefined;
  children: Node[];
}

export type Node = Group | Item;

/** The findings of a report in groups. Neither filters nor the selection change it. */
export interface Tree {
  items: Item[];
  groups: Group[];
  /** The top level. */
  roots: Group[];
  byId: Map<FindingId, Item>;
}

/**
 * «Category → app → finding» or «app → finding». In a category an app with a single finding needs
 * no group of its own. A nested finding stands under its parent if both are in the same group of
 * the top level, an alternative one always does.
 */
export function buildTree(report: ScanReport, grouping: Grouping): Tree {
  const { items, byId } = link(report);
  const groups = new Groups(grouping);
  for (const item of items) {
    item.group = groups.top(item);
  }
  for (const item of items) {
    let above = item.parent;
    while (above && above.group !== item.group) {
      above = above.parent;
    }
    item.above = above;
    above?.children.push(item);
  }
  const standing = items.filter(({ above }) => !above);
  for (const [item, group] of groups.split(standing)) {
    item.group = group;
    group.children.push(item);
  }
  // Those under another finding belong to its group.
  const settle = (item: Item) => {
    for (const child of item.children) {
      child.group = item.group;
      settle(child);
    }
  };
  standing.forEach(settle);
  const { all, roots } = groups.finish();
  return { items, groups: all, roots, byId };
}

/** Findings with their parents, not in groups yet. */
function link({ findings, environment }: ScanReport): Pick<Tree, "items" | "byId"> {
  const items = findings.map((finding, index): Item => ({
    kind: "item",
    key: finding.id,
    index,
    finding,
    nested: finding.tags.includes("nested"),
    alternative: finding.tags.includes("alternative"),
    parent: undefined,
    parts: [],
    above: undefined,
    group: NOWHERE,
    children: [],
    bytes: findingBytes(finding) ?? 0,
    sensitive: isSensitive(finding),
    needsRights: finding.requires_elevation && !environment.is_elevated,
    sources: [...new Set(ownEvidence(finding).map(({ source }) => evidenceKind(source)))],
    review: reviewKinds(finding),
  }));
  const byId = new Map(items.map((item) => [item.key, item]));
  for (const parent of items) {
    for (const id of parent.finding.children) {
      const child = byId.get(id);
      if (child && (child.nested || child.alternative) && !child.parent && !isIn(parent, child)) {
        child.parent = parent;
        parent.parts.push(child);
      }
    }
  }
  return { items, byId };
}

/** Whether `item` is `outer` or belongs to it: a damaged report must not lead around in circles. */
function isIn(item: Item, outer: Item): boolean {
  for (let it: Item | undefined = item; it; it = it.parent) {
    if (it === outer) {
      return true;
    }
  }
  return false;
}

/** The group of a finding that has not been put into one yet. */
const NOWHERE: Group = {
  kind: "group",
  key: "",
  index: -1,
  category: undefined,
  app: undefined,
  above: undefined,
  children: [],
};

const NO_APP = "no_app";

/** Makes the groups that are needed. */
class Groups {
  private readonly tops = new Map<string, Group>();

  constructor(private readonly grouping: Grouping) {}

  /** The group of the top level for `item`. */
  top(item: Item): Group {
    // Another way to save something is where that is.
    if (item.alternative && item.parent) {
      return this.top(item.parent);
    }
    const { category, app } = item.finding;
    if (this.grouping === "category") {
      return this.get(category, { category });
    }
    if (app) {
      return this.get(`app:${app.id}`, { app });
    }
    // A part of the folder of an app.
    return item.nested && item.parent ? this.top(item.parent) : this.get(NO_APP, {});
  }

  private get(key: string, more: Partial<Group>): Group {
    let group = this.tops.get(key);
    if (!group) {
      group = { ...NOWHERE, key, children: [], ...more };
      this.tops.set(key, group);
    }
    return group;
  }

  /** The innermost groups of the findings that stand directly in a group. */
  *split(items: Item[]): Generator<[Item, Group]> {
    if (this.grouping === "app") {
      for (const item of items) {
        yield [item, item.group];
      }
      return;
    }
    const keyOf = ({ group, finding: { app } }: Item) => app && `${group.key}/app:${app.id}`;
    const count = new Map<string, number>();
    for (const item of items) {
      const key = keyOf(item);
      if (key !== null) {
        count.set(key, (count.get(key) ?? 0) + 1);
      }
    }
    const apps = new Map<string, Group>();
    for (const item of items) {
      const key = keyOf(item);
      const { app } = item.finding;
      if (key === null || app === null || (count.get(key) ?? 0) < 2) {
        yield [item, item.group];
        continue;
      }
      let group = apps.get(key);
      if (!group) {
        const above = item.group;
        group = { ...NOWHERE, key, category: above.category, app, above, children: [] };
        above.children.push(group);
        apps.set(key, group);
      }
      yield [item, group];
    }
  }

  /** All groups, numbered. */
  finish(): { all: Group[]; roots: Group[] } {
    const roots = [...this.tops.values()].sort((a, b) => place(a) - place(b));
    const all: Group[] = [];
    const add = (group: Group) => {
      group.index = all.length;
      all.push(group);
      for (const child of group.children) {
        if (child.kind === "group") {
          add(child);
        }
      }
    };
    roots.forEach(add);
    return { all, roots };
  }
}

/** Categories have their order; the findings without an app come last. */
function place({ key, category }: Group): number {
  return category ? CATEGORIES.indexOf(category) : Number(key === NO_APP);
}
