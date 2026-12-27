import { expect, test } from "vitest";

import { TextIndex } from "./fuzzy";

const texts = [
  "ELDEN RING — сохранения\nELDEN RING\n{APPDATA}\\EldenRing",
  "Visual Studio Code — настройки\nVisual Studio Code\n{APPDATA}\\Code\\User",
  "Чёрная папка\n\nD:\\Archive\\2019",
];
const index = new TextIndex(texts);
const find = (query: string) => [...(index.search(query) ?? [])].join("");

test.each([
  ["elden", "100"],
  ["НАСТРОЙКИ", "010"],
  ["code visual", "010"],
  ["{appdata}", "110"],
  ["d:/archive", "001"],
  ["черная", "001"],
  ["2019", "001"],
  ["visual elden", "000"],
  ["zzzzzz", "000"],
])("%s", (query, expected) => {
  expect(find(query)).toBe(expected);
});

test.each([
  ["настрйки", "010"],
  ["studoi code", "010"],
  ["сохранння", "100"],
  // Too short: too much is similar to it.
  ["cde", "000"],
])("with a typo: %s", (query, expected) => {
  expect(find(query)).toBe(expected);
});

test("nothing to search for", () => {
  expect(index.search("")).toBeUndefined();
  expect(index.search("  ")).toBeUndefined();
});
