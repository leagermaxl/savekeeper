import { describe, expect, test } from "vitest";

import type { Finding, FindingId, ScanReport } from "../../bindings";
import { app, finding, largeReport, random, report, stats } from "../../test-findings";
import {
  count,
  groupChange,
  groupState,
  itemState,
  recount,
  type GroupNumbers,
  type Selection,
  type Visible,
} from "./numbers";
import { buildTree, type Group, type Grouping, type Item, type Tree } from "./tree";

const MIB = 1024 * 1024;

/** `SelectionTotals::of` of `app/src-tauri/src/selection.rs`, line by line. */
function rustTotals({ findings, environment }: ScanReport, selection: Selection) {
  const selected = findings.filter(({ id }) => selection.has(id));
  const covered = new Set(selected.flatMap(({ children }) => children));
  const counted = selected.filter(({ id, tags }) => !(covered.has(id) && tags.includes("nested")));
  const exported = ["registry", "system_export"];
  return {
    count: counted.length,
    bytes: counted.reduce(
      (sum, { stats: it, target }) =>
        sum + (it?.total_bytes ?? (exported.includes(target.kind) ? MIB : 0)),
      0,
    ),
    sensitive: counted.filter(
      ({ sensitivity, category }) => sensitivity === "high" || category === "credentials",
    ).length,
    elevation: environment.is_elevated
      ? 0
      : counted.filter(({ requires_elevation }) => requires_elevation).length,
  };
}

function numbersOf(tree: Tree, selection: Selection, visible?: Visible) {
  const numbers = count(tree, selection, visible);
  return {
    ...numbers,
    of: (key: string) => {
      const group = tree.groups.find((it) => it.key === key);
      return numbers.groups[group?.index ?? -1] as GroupNumbers;
    },
  };
}

/** The numbers in the row of a group: selected, total, size of the selected ones, size. */
const shown = ({ selected, total, selectedBytes, bytes }: GroupNumbers) => [
  selected,
  total,
  selectedBytes,
  bytes,
];

const visibleOnly = ({ items }: Tree, ...ids: string[]): Visible =>
  Uint8Array.from(items, ({ key }) => Number(ids.includes(key)));

const nested = (id: string, more: Partial<Finding> = {}) =>
  finding(id, { tags: ["nested"], ...more });

/** A folder with a part, another way to save it and a neighbor. */
const family = report([
  finding("dev", { stats: stats(100), children: ["app", "bundle"] }),
  nested("app", { stats: stats(40) }),
  finding("bundle", {
    tags: ["alternative"],
    stats: null,
    target: { kind: "system_export", exporter_id: "git-bundle", params: null },
  }),
  finding("other", { stats: stats(7) }),
]);

describe("the numbers of a group", () => {
  const tree = buildTree(family, "category");
  const at = (selected: string[], visible?: Visible) =>
    numbersOf(tree, new Set(selected), visible).of("app_config");

  test.each([
    ["nothing", [], [0, 3, 0, 107], false],
    ["the parent: its part goes with it", ["dev"], [1, 2, 100, 107], "mixed"],
    ["everything", ["dev", "other"], [2, 2, 107, 107], true],
    ["the part is selected too", ["dev", "app", "other"], [2, 2, 107, 107], true],
    ["only the part", ["app"], [1, 3, 40, 107], "mixed"],
    ["the alternative counts once it is selected", ["bundle"], [1, 4, MIB, MIB + 107], "mixed"],
    ["everything and the alternative", ["dev", "other", "bundle"], [3, 3, MIB + 107, MIB + 107], true],
  ] as [string, string[], number[], boolean | "mixed"][])("%s", (_, selected, expected, checked) => {
    const numbers = at(selected);
    expect(shown(numbers)).toEqual(expected);
    expect(groupState(numbers)).toEqual({ checked, disabled: false });
  });

  test("a filter: only visible findings, a part without its parent has a size", () => {
    expect(shown(at(["other"], visibleOnly(tree, "app", "bundle")))).toEqual([0, 1, 0, 40]);
    expect(at([], visibleOnly(tree, "app"))).toMatchObject({ visible: 1, all: 4 });
    // The parent is selected, but hidden.
    const hidden = at(["dev"], visibleOnly(tree, "app"));
    expect(hidden.total).toBe(0);
    expect(groupState(hidden)).toEqual({ checked: true, disabled: true });
  });

  test("only an alternative: the group cannot be used", () => {
    const only = visibleOnly(tree, "bundle");
    expect(groupState(at([], only))).toEqual({ checked: false, disabled: true });
    expect(groupState(at(["bundle"], only))).toEqual({ checked: "mixed", disabled: true });
    expect(groupChange(tree.groups[0] as Group, count(tree, new Set(["bundle"]), only), new Set(["bundle"])).items).toEqual([]);
  });

  test("the parent is in another group", () => {
    const keys = report([
      finding("home", { category: "user_files", children: ["ssh"], stats: stats(500) }),
      nested("ssh", { category: "credentials", stats: stats(3) }),
    ]);
    const apart = buildTree(keys, "category");
    const free = numbersOf(apart, new Set());
    expect(shown(free.of("credentials"))).toEqual([0, 1, 0, 3]);
    expect(shown(free.of("user_files"))).toEqual([0, 1, 0, 500]);
    const saved = numbersOf(apart, new Set(["home"]));
    // It is saved with the other group: nothing to count, but not left out either.
    expect(saved.of("credentials").total).toBe(0);
    expect(groupState(saved.of("credentials"))).toEqual({ checked: true, disabled: true });
    expect(saved.totals.count).toBe(1);
  });

  test("a finding without a known size counts, but adds nothing", () => {
    const locked = report([finding("locked", { stats: null }), finding("open")]);
    const numbers = numbersOf(buildTree(locked, "category"), new Set(["locked"]));
    expect(shown(numbers.of("app_config"))).toEqual([1, 2, 0, 100]);
  });
});

describe("the checkbox of a group", () => {
  const tree = buildTree(family, "category");
  const click = (selected: string[], visible?: Visible) => {
    const selection = new Set(selected);
    const change = groupChange(tree.groups[0] as Group, count(tree, selection, visible), selection);
    return [change.selected, ...change.items.map(({ key }) => key)];
  };

  test("selects everything but alternatives, then leaves it out", () => {
    // The part of «dev» is saved with it.
    expect(click([])).toEqual([true, "dev", "other"]);
    expect(click(["other"])).toEqual([true, "dev"]);
    expect(click(["app", "other"])).toEqual([true, "dev"]);
    expect(click(["dev", "other"])).toEqual([false, "dev", "other"]);
    expect(click(["dev", "other", "bundle"])).toEqual([false, "dev", "other"]);
    // Otherwise the part would stay selected, and the group would never get empty.
    expect(click(["dev", "app", "other"])).toEqual([false, "dev", "app", "other"]);
  });

  test("hidden findings do not change", () => {
    expect(click([], visibleOnly(tree, "other"))).toEqual([true, "other"]);
    expect(click(["dev", "other"], visibleOnly(tree, "dev"))).toEqual([false, "dev"]);
    expect(click(["dev", "app"], visibleOnly(tree, "dev"))).toEqual([false, "dev"]);
  });

  test("a part is not selected beside what it is in through a hidden finding", () => {
    const deep = buildTree(
      report([
        finding("outer", { children: ["middle"] }),
        nested("middle", { children: ["inner"] }),
        nested("inner"),
      ]),
      "category",
    );
    const visible = visibleOnly(deep, "outer", "inner");
    const none = new Set<FindingId>();
    const { items } = groupChange(deep.groups[0] as Group, count(deep, none, visible), none);
    expect(items.map(({ key }) => key)).toEqual(["outer"]);
  });
});

test("a part of a selected finding is selected with it and cannot be changed", () => {
  const { byId } = buildTree(family, "category");
  const part = byId.get("app") as Item;
  expect(itemState(part, new Set())).toEqual({ checked: false, disabled: false });
  expect(itemState(part, new Set(["app"]))).toEqual({ checked: true, disabled: false });
  expect(itemState(part, new Set(["dev"]))).toEqual({ checked: true, disabled: true });
  const other = byId.get("bundle") as Item;
  expect(itemState(other, new Set(["dev"]))).toEqual({ checked: false, disabled: false });
});

describe("random reports and selections", () => {
  const seeds = Array.from({ length: 30 }, (_, index) => index + 1);

  /** A selection and a filter by chance. */
  function guess(seed: number) {
    const next = random(seed * 7919);
    const some = largeReport(60 + seed);
    const pick = (share: number) => some.findings.filter(() => next(100) < share);
    const visible = seed % 3 === 0 ? undefined : Uint8Array.from(some.findings, () => next(2));
    return { next, some, selection: new Set(pick(next(100)).map(({ id }) => id)), visible };
  }

  test.each(["category", "app"] as Grouping[])("by %s: the totals are those of Rust", (grouping) => {
    for (const seed of seeds) {
      const { some, selection, visible } = guess(seed);
      const tree = buildTree(some, grouping);
      const { totals, groups } = count(tree, selection, visible);
      expect(totals).toMatchObject(rustTotals(some, selection));
      const top = tree.roots.map(({ index }) => groups[index] as GroupNumbers);
      const sum = (pick: (it: GroupNumbers) => number) => top.reduce((all, it) => all + pick(it), 0);
      expect(sum(({ all }) => all)).toBe(some.findings.length);
      expect(sum(({ selected }) => selected)).toBe(totals.count - totals.hidden);
      if (!visible) {
        expect(sum(({ selectedBytes }) => selectedBytes)).toBe(totals.bytes);
        expect(totals.hidden).toBe(0);
      }
    }
  });

  test("a few changes give the same numbers as counting everything", () => {
    for (const seed of seeds) {
      const { next, some, selection, visible } = guess(seed);
      const tree = buildTree(some, "category");
      let numbers = count(tree, selection, visible);
      for (let round = 0; round < 10; round += 1) {
        const group = tree.groups[next(tree.groups.length)] as Group;
        const item = tree.items[next(tree.items.length)] as Item;
        const changed =
          round % 2 === 0 ? [item] : groupChange(group, numbers, selection).items;
        for (const { key } of changed) {
          if (!selection.delete(key)) {
            selection.add(key);
          }
        }
        numbers = recount(numbers, changed, selection, visible);
        expect(numbers).toEqual(count(tree, selection, visible));
      }
    }
  });

  test("two clicks on a group: everything in it is selected, then nothing", () => {
    for (const seed of seeds) {
      const { some, selection: start, visible } = guess(seed);
      const tree = buildTree(some, "category");
      for (const group of tree.roots) {
        const selection = new Set(start);
        const click = () => {
          const change = groupChange(group, count(tree, selection, visible), selection);
          change.items.forEach(({ key }) =>
            change.selected ? selection.add(key) : selection.delete(key),
          );
          const { groups } = count(tree, selection, visible);
          return groups[group.index] as GroupNumbers;
        };
        const before = groupState(count(tree, selection, visible).groups[group.index] as GroupNumbers);
        if (before.disabled) {
          continue;
        }
        if (before.checked !== true) {
          expect(groupState(click()).checked).toBe(true);
        }
        // Selected alternatives stay.
        expect(click().plainSelected).toBe(0);
      }
    }
  });
});

test("apps with several findings are groups inside a category", () => {
  const code = app("code", "VS Code");
  const tree = buildTree(
    report([
      finding("a", { app: code }),
      finding("b", { app: code }),
      finding("c", { app: app("git") }),
    ]),
    "category",
  );
  expect(tree.groups.map(({ key }) => key)).toEqual(["app_config", "app_config/app:code"]);
  const { of } = numbersOf(tree, new Set(["a", "c"]));
  expect(shown(of("app_config"))).toEqual([2, 3, 200, 300]);
  expect(shown(of("app_config/app:code"))).toEqual([1, 2, 100, 200]);
});
