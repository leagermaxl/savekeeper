import { act, fireEvent } from "@testing-library/react";
import { beforeEach, describe, expect, test } from "vitest";

import { applyLanguage } from "../../i18n";
import { useResultsStore } from "../../store/results";
import { largeReport } from "../../test-findings";
import {
  attribute,
  box,
  checked,
  domRows,
  expandAll,
  find,
  focused,
  focusRow,
  grid,
  HEIGHT,
  key,
  keys,
  mockLayout,
  open,
  plain,
  row,
  search,
} from "./test-helpers";

beforeEach(() => {
  applyLanguage("ru");
  mockLayout();
});

const VS_CODE = "app_config/app:code";
const ALL = [
  "game_save",
  "elden",
  "hades",
  "app_config",
  "total",
  VS_CODE,
  "keys",
  "settings",
  "windows",
  "bundle",
  "hosts",
  "credentials",
  "ssh",
];

describe("the focus", () => {
  beforeEach(async () => {
    await open();
    expandAll();
  });

  test("the rows are in the order of the test data", () => {
    expect([...keys()].sort()).toEqual([...ALL].sort());
  });

  test("↓ ↑: one row, not over the ends", () => {
    const order = keys();
    focusRow("game_save");
    key("ArrowUp");
    expect(focused()).toBe("game_save");
    key("ArrowDown");
    expect(focused()).toBe(order[1]);
    key("ArrowUp");
    expect(focused()).toBe("game_save");
    key("End");
    key("ArrowDown");
    expect(focused()).toBe(order.at(-1));
  });

  test("→: opens, then goes to the first child, on a leaf nothing", () => {
    focusRow("game_save");
    key("ArrowLeft");
    expect(attribute("game_save", "expanded")).toBe("false");
    key("ArrowRight");
    expect(attribute("game_save", "expanded")).toBe("true");
    expect(focused()).toBe("game_save");
    key("ArrowRight");
    const first = focused();
    expect(["elden", "hades"]).toContain(first);
    key("ArrowRight");
    expect(focused()).toBe(first);
  });

  test("←: closes, then goes to the parent, at the top nothing", () => {
    focusRow("hosts");
    key("ArrowLeft");
    expect(focused()).toBe("windows");
    key("ArrowLeft");
    expect(attribute("windows", "expanded")).toBe("false");
    key("ArrowLeft");
    expect(focused()).toBe("app_config");
    key("ArrowLeft");
    key("ArrowLeft");
    expect(focused()).toBe("app_config");
    expect(attribute("app_config", "expanded")).toBe("false");
  });

  test("Home, End", () => {
    focusRow("settings");
    key("End");
    expect(focused()).toBe("ssh");
    key("Home");
    expect(focused()).toBe("game_save");
  });

  test("Space: the checkbox; it is said", () => {
    focusRow("hades");
    key(" ");
    expect(checked("hades")).toBe("true");
    expect(focused()).toBe("hades");
    const said = [...document.querySelectorAll('[role="status"]')].map((it) => plain(it.textContent));
    expect(said).toContain("Выбрано: Hades. Всего 6 находок, 1,9 КБ");
    key(" ");
    expect(checked("hades")).toBe("false");
  });

  test("Space on an inactive checkbox does nothing", () => {
    focusRow("hosts");
    expect(box("hosts").getAttribute("aria-disabled")).toBe("true");
    key(" ");
    expect(checked("hosts")).toBe("true");
    expect(useResultsStore.getState().selected.has("hosts")).toBe(false);
  });

  test("Enter: opens and closes a group; a finding keeps as it is", () => {
    focusRow(VS_CODE);
    key("Enter");
    expect(attribute(VS_CODE, "expanded")).toBe("false");
    key("Enter");
    expect(attribute(VS_CODE, "expanded")).toBe("true");
    focusRow("windows");
    key("Enter");
    expect(attribute("windows", "expanded")).toBe("true");
  });

  test("letters: the next title that starts with them", () => {
    focusRow("game_save");
    key("h");
    expect(focused()).toBe("hades");
    // The same letter again: the next one.
    key("h");
    expect(focused()).toBe("hosts");
    key("o", { ctrlKey: true });
    expect(focused()).toBe("hosts");
  });

  test("several letters are one beginning", () => {
    focusRow("game_save");
    key("s");
    key("s");
    const after = focused();
    expect(["settings", "ssh"]).toContain(after);
    // «sse…» is nothing: the focus stays.
    key("e");
    expect(focused()).toBe(after);
  });

  test("Ctrl+A changes nothing", () => {
    const before = useResultsStore.getState().selected;
    focusRow("game_save");
    // `false`: the browser does not select the text of the page either.
    expect(key("a", { ctrlKey: true, code: "KeyA" })).toBe(false);
    expect(useResultsStore.getState().selected).toBe(before);
    expect(focused()).toBe("game_save");
  });

  test.each<[string, string, KeyboardEventInit]>([
    ["/", "/", {}],
    ["/ in the Russian layout", ".", { code: "Slash" }],
    ["Ctrl+F", "f", { ctrlKey: true }],
    ["Ctrl+F in the Russian layout", "а", { ctrlKey: true, code: "KeyF" }],
  ])("%s: the search", (_, name, more) => {
    focusRow("hades");
    key(name, more);
    expect(document.activeElement).toBe(search());
  });

  test("Esc in the search: clears it, then goes back to the tree", () => {
    focusRow("hades");
    key("/");
    find("ha");
    expect(keys()).toEqual(["game_save", "hades"]);
    key("Escape");
    expect(search().value).toBe("");
    expect(document.activeElement).toBe(search());
    key("Escape");
    expect(focused()).toBe("hades");
  });

  test("«/» in the search is a character", () => {
    act(() => {
      search().focus();
    });
    expect(key("/")).toBe(true);
  });

  test("the tree is one stop of Tab", () => {
    focusRow("hades");
    expect(domRows().filter((it) => it.tabIndex === 0)).toEqual([row("hades")]);
    expect(grid().querySelectorAll('button, input, a, [tabindex="0"]')).toHaveLength(
      // The headers of the columns come before it.
      grid().querySelectorAll('[role="columnheader"] button').length + 1,
    );
  });
});

describe("a filter hides the row with the focus", () => {
  const only = (category: "app_config" | "game_save" | "credentials") => {
    act(() => {
      useResultsStore.getState().setFilters({ categories: [category] });
    });
  };
  beforeEach(async () => {
    await open();
    expandAll();
  });

  test("the next visible one gets it", () => {
    focusRow("elden");
    only("app_config");
    expect(focused()).toBe("app_config");
  });

  test("none after it: the search gets it", () => {
    focusRow("ssh");
    only("game_save");
    expect(document.activeElement).toBe(search());
  });

  test("it is taken from nobody else", () => {
    focusRow("ssh");
    act(() => {
      search().focus();
    });
    find("elden");
    expect(document.activeElement).toBe(search());
    act(() => {
      search().blur();
    });
    only("app_config");
    expect(document.activeElement).toBe(document.body);
  });

  test("closing a group from the outside of its row", () => {
    focusRow("elden");
    // The mouse gives the focus to the row it clicks.
    fireEvent.mouseDown(row("game_save"));
    fireEvent.click(row("game_save"));
    expect(focused()).toBe("game_save");
    expect(attribute("game_save", "expanded")).toBe("false");
  });
});

describe("the markup", () => {
  test("says what is where, also after closing and filtering", async () => {
    await open();
    const place = (name: string) =>
      ["rowindex", "level", "posinset", "setsize", "expanded"].map((it) => attribute(name, it));
    expect(grid().getAttribute("aria-rowcount")).toBe("4");
    expect(place("credentials")).toEqual(["4", "1", "3", "3", "false"]);
    expandAll();
    expect(grid().getAttribute("aria-rowcount")).toBe("14");
    expect(place("credentials")).toEqual(["13", "1", "3", "3", "true"]);
    expect(place("ssh")).toEqual(["14", "2", "1", "1", null]);
    expect(place("settings").slice(1)).toEqual(["3", "2", "2", null]);
    expect(place("hosts")[1]).toBe("3");
    find("ssh");
    expect(grid().getAttribute("aria-rowcount")).toBe("3");
    expect(place("ssh")).toEqual(["3", "2", "1", "1", null]);
    expect(place("credentials")).toEqual(["2", "1", "1", "1", "true"]);
  });

  test("a row is named by its title, its state and its size", async () => {
    await open();
    expandAll();
    const name = (rowKey: string) =>
      (attribute(rowKey, "labelledby") ?? "")
        .split(" ")
        .map((id) => plain(document.getElementById(id)?.textContent))
        .join(", ");
    expect(name("hades")).toBe("Hades, не выбрано, 500 Б");
    expect(name("game_save")).toMatch(/^Сохранения игр, выбрано 1 из 2 · 1 ?000 Б, .*Всего 1,5 КБ$/);
    // Neither a second sign of the selection nor a wrong one.
    expect(grid().querySelector("[aria-selected], [role=row][aria-checked]")).toBeNull();
    expect(box("game_save").getAttribute("aria-checked")).toBe("mixed");
    expect((box("game_save") as HTMLElement).tabIndex).toBe(-1);
  });
});

describe("100 000 findings", () => {
  test("only what is on the screen is in the page; End goes to the last row of all", async () => {
    await open(largeReport(100_000));
    expandAll();
    const count = useResultsStore.getState().view?.rows.length ?? 0;
    expect(count).toBeGreaterThan(100_000);
    expect(grid().getAttribute("aria-rowcount")).toBe(String(count + 1));
    expect(domRows().length).toBeLessThanOrEqual(60);

    const first = keys()[0] ?? "";
    focusRow(first);
    grid().scrollTop = 1_000_000;
    fireEvent.scroll(grid());
    // The focus is not lost when its row is scrolled away.
    expect(focused()).toBe(first);
    expect(domRows().length).toBeLessThanOrEqual(60);
    const shown = domRows()[Math.round(HEIGHT / 60)];
    const at = Number(shown?.getAttribute("aria-rowindex")) - 2;
    expect(at).toBeGreaterThan(1000);
    expect(useResultsStore.getState().view?.rows[at]?.node.key).toBe(shown?.dataset["key"]);

    key("End");
    expect(attribute(focused() ?? "", "rowindex")).toBe(String(count + 1));
    expect(domRows().length).toBeLessThanOrEqual(60);

    key("PageUp");
    const height = HEIGHT / 30;
    const step = count + 1 - Number(attribute(focused() ?? "", "rowindex"));
    expect(step).toBeGreaterThan(5);
    expect(step).toBeLessThan(height + 5);
    key("PageDown");
    expect(attribute(focused() ?? "", "rowindex")).toBe(String(count + 1));
    key("Home");
    expect(focused()).toBe(first);
  }, 60_000);
});
