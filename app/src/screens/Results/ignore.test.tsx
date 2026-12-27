/** «Ignore» of an unknown folder (SPEC-11 §4.13). */
import { act, screen } from "@testing-library/react";
import { beforeEach, describe, expect, test } from "vitest";

import type { Finding } from "../../bindings";
import { applyLanguage } from "../../i18n";
import { useResultsStore } from "../../store/results";
import { refuse, settled } from "../../test-backend";
import { finding, stats } from "../../test-findings";
import {
  expandAll,
  focused,
  focusRow,
  key,
  keys,
  mockLayout,
  openChanging,
  plain,
  press,
  search,
} from "./test-helpers";

beforeEach(() => {
  applyLanguage("ru");
  mockLayout();
});

const store = () => useResultsStore.getState();

describe("«Ignore»", () => {
  const unknown = (id: string, more: Partial<Finding> = {}) =>
    finding(id, { category: "unknown", stats: stats(100), ...more });
  const FOLDERS = [
    unknown("first", { score: { value: 0.9, components: {} }, children: ["inside"] }),
    unknown("inside", { tags: ["nested"] }),
    unknown("second", { score: { value: 0.8, components: {} } }),
    unknown("third", { score: { value: 0.7, components: {} } }),
  ];
  const ask = (id: string) => {
    focusRow(id);
    key("Enter");
    press("Игнорировать");
  };
  const without = (...ids: string[]) => FOLDERS.filter(({ id }) => !ids.includes(id));

  test("asks first; Esc closes the question, not the panel", async () => {
    const { count } = await openChanging(FOLDERS);
    expandAll();
    ask("first");
    const question = screen.getByRole("group", { name: /^Не показывать эту папку и в следующих/ });
    expect(plain(question.textContent)).toContain("исчезнут из списка: 1.");
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Отмена" }));
    key("Escape");
    expect(screen.queryByRole("group", { name: /^Не показывать/ })).toBeNull();
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Игнорировать" }));
    expect(store().details).toBe(true);
    expect(count("ignore_unknown")).toBe(0);
  });

  test("the row goes away, the one after it has the focus and the panel", async () => {
    const { calls, change } = await openChanging(FOLDERS);
    expandAll();
    ask("first");
    change(without("first", "inside"));
    press("Не показывать");
    await settled();
    expect(calls).toContainEqual(["ignore_unknown", { id: "first" }]);
    expect(keys()).toEqual(["unknown", "second", "third"]);
    expect(focused()).toBe("second");
    expect(screen.getByRole("heading", { level: 2, name: "second" })).toBeTruthy();
    // Without a next one: the one before.
    ask("third");
    change(without("first", "inside", "third"));
    press("Не показывать");
    await settled();
    expect(focused()).toBe("second");
  });

  test("the focus stays with a user who is typing by then", async () => {
    let answer: () => void = () => undefined;
    const { change } = await openChanging(FOLDERS, {
      ignore_unknown: () =>
        new Promise((resolve) => {
          answer = () => {
            resolve(null);
          };
        }),
    });
    expandAll();
    ask("second");
    press("Не показывать");
    await settled();
    act(() => {
      search().focus();
    });
    change(without("second"));
    answer();
    await settled();
    expect(keys()).not.toContain("second");
    expect(document.activeElement).toBe(search());
    expect(store().focusedId).toBe("third");
  });

  test("the last one of the report", async () => {
    const { change } = await openChanging([unknown("only")]);
    expandAll();
    ask("only");
    change([]);
    press("Не показывать");
    await settled();
    expect(screen.getByText("Скан ничего не нашёл")).toBeTruthy();
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Добавить папку…" }));
  });

  test("a read-only config: gone from this report, and the user knows", async () => {
    const { change } = await openChanging(FOLDERS, { ignore_unknown: refuse("config_read_only") });
    expandAll();
    ask("second");
    change(without("second"));
    press("Не показывать");
    await settled();
    expect(keys()).not.toContain("second");
    expect(plain(screen.getByRole("alert").textContent)).toContain("Запомнить не удалосьФайл настроек доступен только для чтения");
  });

  test("another error changes nothing", async () => {
    const { count } = await openChanging(FOLDERS, { ignore_unknown: refuse("config_save_failed") });
    expandAll();
    ask("second");
    press("Не показывать");
    await settled();
    expect(keys()).toContain("second");
    expect(count("get_report")).toBe(1);
    expect(plain(screen.getByRole("alert").textContent)).toContain("Не удалось скрыть папку");
  });
});
