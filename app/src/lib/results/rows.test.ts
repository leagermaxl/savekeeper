import { describe, expect, test } from "vitest";

import type { Finding } from "../../bindings";
import i18n from "../../i18n";
import { app, finding, report, stats } from "../../test-findings";
import { NO_FILTERS, visibleItems, type Filters } from "./filters";
import { findingTitle } from "../finding-title";
import { count } from "./numbers";
import { buildRows, DEFAULT_SORT, Order, type Column } from "./rows";
import { searchIndex, treeTexts } from "./texts";
import { buildTree, type Grouping } from "./tree";

interface Options {
  grouping?: Grouping;
  filters?: Partial<Filters>;
  query?: string;
  selected?: string[];
  column?: Column;
  descending?: boolean;
}

/** The open rows as `level:key`, with what `more` says about a row. */
function rowsOf(findings: Finding[], options: Options = {}) {
  const { grouping = "category", filters, query = "", selected = [] } = options;
  const sort = { ...DEFAULT_SORT, ...(options.column && { column: options.column, descending: options.descending ?? false }) };
  const tree = buildTree(report(findings), grouping);
  const texts = treeTexts(tree);
  const selection = new Set(selected);
  const found = searchIndex(tree, texts).search(query);
  const visible = visibleItems(tree, { ...NO_FILTERS, ...filters }, found, selection);
  const { groups } = count(tree, selection, visible);
  return buildRows(tree, new Order(texts, sort), visible, groups, () => true);
}
const keys = (findings: Finding[], options?: Options) =>
  rowsOf(findings, options).map(({ level, node }) => `${String(level)}:${node.key}`);

const code = app("code", "VS Code");
const steam = app("steam", "Steam", "game");

describe("groups", () => {
  const findings = [
    finding("ssh", { category: "credentials" }),
    finding("save", { category: "game_save", app: steam }),
    finding("one", { app: code }),
    finding("two", { app: code }),
    finding("alone", { app: steam }),
    finding("odd", { category: "unknown" }),
  ];

  test("category → app → finding; an app with one finding has no group", () => {
    expect(keys(findings)).toEqual([
      "1:game_save",
      "2:save",
      "1:app_config",
      "2:alone",
      "2:app_config/app:code",
      "3:one",
      "3:two",
      "1:credentials",
      "2:ssh",
      "1:unknown",
      "2:odd",
    ]);
  });

  test("app → finding; the findings without an app are last", () => {
    expect(keys(findings, { grouping: "app", column: "title" })).toEqual([
      "1:app:steam",
      "2:alone",
      "2:save",
      "1:app:code",
      "2:one",
      "2:two",
      "1:no_app",
      "2:odd",
      "2:ssh",
    ]);
  });

  test("the place among the rows of the same parent", () => {
    const rows = rowsOf(findings);
    const at = (key: string) => {
      const row = rows.find(({ node }) => node.key === key);
      return [row?.position, row?.siblings, row?.open];
    };
    expect(at("app_config")).toEqual([2, 4, true]);
    expect(at("app_config/app:code")).toEqual([2, 2, true]);
    expect(at("two")).toEqual([2, 2, undefined]);
  });
});

describe("parts and alternatives", () => {
  const nested = (id: string, more: Partial<Finding> = {}) =>
    finding(id, { tags: ["nested"], ...more });
  const findings = [
    finding("outer", { category: "user_files", children: ["middle", "bundle"] }),
    nested("middle", { category: "dev_environment", children: ["inner"] }),
    nested("inner", { category: "user_files" }),
    // Its own app says nothing about where it belongs.
    finding("bundle", { category: "dev_environment", tags: ["alternative"], app: app("windows") }),
  ];

  test("a part stands under the closest finding of its own group, an alternative always under its parent", () => {
    expect(keys(findings, { column: "title" })).toEqual([
      "1:user_files",
      "2:outer",
      "3:bundle",
      "3:inner",
      "1:dev_environment",
      "2:middle",
    ]);
    expect(keys(findings, { grouping: "app", column: "title" })).toEqual([
      "1:no_app",
      "2:outer",
      "3:bundle",
      "3:middle",
      "4:inner",
    ]);
  });

  test("a hidden parent gives its place to its parts", () => {
    expect(keys(findings, { grouping: "app", query: "inner" })).toEqual(["1:no_app", "2:inner"]);
  });

  test("a damaged report: parts of each other", () => {
    const circle = [nested("a", { children: ["b", "a"] }), nested("b", { children: ["a"] })];
    expect(keys(circle)).toEqual(["1:app_config", "2:a", "3:b"]);
  });
});

describe("sorting inside a group", () => {
  const findings = [
    finding("b", { stats: stats(5, "2026-01-02T00:00:00Z"), score: { value: 0.2, components: {} } }),
    finding("C", { stats: stats(50), score: null, category: "app_config", tags: ["conflict"] }),
    finding("a", { stats: stats(1, "2026-03-02T00:00:00Z"), score: { value: 0.9, components: {} } }),
  ];
  const order = (options?: Options) => keys(findings, options).slice(1).map((it) => it.slice(2)).join("");

  test("the most important first", () => {
    expect(order()).toBe("abC");
  });

  test.each([
    ["title", "abC", "Cba"],
    ["size", "abC", "Cba"],
    // Without a date: always at the end.
    ["date", "baC", "abC"],
    ["score", "baC", "abC"],
    ["reason", "baC", "Cba"],
  ] as [Column, string, string][])("%s", (column, up, down) => {
    i18n.addResource("en", "translation", "test", "");
    expect(order({ column })).toBe(up);
    expect(order({ column, descending: true }).replace("Cba", down)).toBe(down);
  });
});

describe("filters", () => {
  const findings = [
    finding("rule", { stats: stats(10) }),
    finding("game", {
      category: "game_save",
      evidence: [
        {
          source: { kind: "launcher", launcher: "steam" },
          message_key: "",
          message_args: {},
          confidence: 1,
          importance: null,
        },
      ],
      stats: stats(1000),
    }),
    finding("key", { category: "credentials", stats: stats(20) }),
    finding("token", { sensitivity: "high", stats: null, children: ["part"] }),
    finding("part", { tags: ["nested"], stats: stats(2) }),
  ];
  test.each([
    ["categories", { categories: ["game_save", "credentials"] }, "game key"],
    ["sources", { sources: ["games"] }, "game"],
    ["sensitive", { onlySensitive: true }, "token key"],
    ["selected, also with its parent", { onlySelected: true }, "token part"],
    ["at least", { minBytes: 20 }, "game key"],
    ["at most; an unknown size is 0", { maxBytes: 10 }, "rule token part"],
    ["several", { minBytes: 5, maxBytes: 20, categories: ["app_config"] }, "rule"],
    ["nothing", { minBytes: 5000 }, ""],
  ] as [string, Partial<Filters>, string][])("%s", (_, filters, expected) => {
    const shown = rowsOf(findings, { filters, selected: ["token"] })
      .filter(({ node }) => node.kind === "item")
      .map(({ node }) => node.key);
    expect(shown.sort()).toEqual(expected.split(" ").filter(Boolean).sort());
  });
});

test("every part of a title that is a key is translated", () => {
  const title = (text: string) => findingTitle(i18n.t, text);
  expect(title("rules.vscode.user_settings — rules.vscode.label.user")).toBe(
    `${i18n.t("rules.vscode.user_settings")} — ${i18n.t("rules.vscode.label.user")}`,
  );
  expect(title("ELDEN RING — heuristic.title.app_data")).toBe("ELDEN RING — app data");
  expect(title("D:\\Фото")).toBe("D:\\Фото");
  expect(title("node.js")).toBe("node.js");
  // `category` is a folder of texts, not a text.
  expect(title("my.file.txt — a")).toBe("my.file.txt — a");
});
