import { fireEvent, screen } from "@testing-library/react";
import { describe, expect, test } from "vitest";

import type { EstimateWarning } from "../../bindings";
import { refuse, settled } from "../../test-backend";
import {
  about,
  alerts,
  button,
  choose,
  estimate,
  focused,
  GB,
  missing,
  open,
  page,
  press,
  radio,
  type Asked,
} from "./test-helpers";

const password = () => screen.getByLabelText("Пароль");

describe("an unfinished backup", () => {
  const stale = (more: object = {}): EstimateWarning => ({
    kind: "stale_partial",
    path: "E:\\old.zip.partial",
    modified: "2026-09-28T12:00:00Z",
    bytes: 2 * GB,
    ...more,
  });
  const DELETE = "Удалить: old.zip.partial";

  test("the radio button of its place tells about it", async () => {
    await open({ estimate_backup: estimate([], [stale()]) });
    await choose(/^E:/);
    expect(about(radio(/^E:/))).toMatch(
      /^Незавершённый бэкап E:\\old\.zip\.partial 28 сентября 2026.* · 2 ГБ$/,
    );
    expect(about(radio(/^E:/))).not.toContain("Удалить");
  });

  test.each([/^E:/, /^D:/])("is deleted only after the question: %s", async (place) => {
    let there = true;
    const { calls } = await open({
      estimate_backup: () => estimate([], there ? [stale()] : []),
      delete_stale_partial: () => {
        there = false;
        return null;
      },
    });
    const deleted = () => calls.filter(([name]) => name === "delete_stale_partial");
    await choose(place);
    await press("Открыть папку: old.zip.partial");
    expect(calls.at(-1)).toEqual([
      "open_path",
      { target: { kind: "stale_partial", path: "E:\\old.zip.partial" } },
    ]);

    await press(DELETE);
    expect(page()).toMatch(
      /Удалить незавершённый бэкап от 28 сентября 2026.*, 2 ГБ\? Если прошлый бэкап закончился ошибкой, это может быть его единственная копия/,
    );
    expect(focused()).toBe(button("Не удалять"));
    await press("Не удалять");
    expect(focused()).toBe(button(DELETE));
    expect(deleted()).toEqual([]);

    await press(DELETE);
    await press("Удалить");
    expect(deleted()).toEqual([["delete_stale_partial", { path: "E:\\old.zip.partial" }]]);
    expect(missing(DELETE)).toBe(true);
    expect(page()).toContain("Незавершённый бэкап удалён");
    expect(focused()).toBe(radio(place));
  });

  test.each<[string, () => HTMLElement, () => HTMLElement]>([
    ["stays in the password", () => password(), () => password()],
    ["goes to the list from the row", () => button(DELETE), () => radio(/^D:/)],
  ])("a slow deletion: the focus %s", async (_, before, after) => {
    let there = true;
    let finish: (() => void) | undefined;
    await open(
      {
        estimate_backup: () => estimate([], there ? [stale()] : []),
        delete_stale_partial: () =>
          new Promise((resolve) => {
            finish = () => {
              there = false;
              resolve(null);
            };
          }),
      },
      1,
    );
    await choose(/^D:/);
    await press(DELETE);
    await press("Удалить");
    before().focus();
    finish?.();
    await settled();
    expect(missing(DELETE)).toBe(true);
    expect(focused()).toBe(after());
  });

  test("a slow deletion on a place that is no longer chosen leaves the focus alone", async () => {
    let finish: ((answer: null) => void) | undefined;
    await open(
      {
        estimate_backup: ({ target }: Asked) =>
          estimate([], target.parent_dir === "D:\\" ? [stale()] : []),
        delete_stale_partial: () =>
          new Promise((resolve) => {
            finish = resolve;
          }),
      },
      1,
    );
    await choose(/^D:/);
    await press(DELETE);
    await press("Удалить");
    await choose(/^E:/);
    password().focus();
    finish?.(null);
    await settled();
    expect(focused()).toBe(password());
  });

  test.each([
    [{ bytes: null }, /бэкап от 28 сентября 2026[^?]*\d\? Если/],
    [{ modified: null }, /Удалить незавершённый бэкап\? Если/],
  ])("without %o", async (more, text) => {
    await open({ estimate_backup: estimate([], [stale(more)]) });
    await choose(/^E:/);
    await press(DELETE);
    expect(page()).toMatch(text);
  });

  test("stays with the reason if it was not deleted", async () => {
    await open({
      estimate_backup: estimate([], [stale()]),
      delete_stale_partial: refuse("unknown_partial"),
    });
    await choose(/^E:/);
    await press(DELETE);
    await press("Удалить");
    expect(alerts()).toEqual([expect.stringMatching(/Ничего не удалено\.$/)]);
    expect(missing(DELETE)).toBe(false);
  });

  test.each<[string, () => unknown]>([
    ["fails", () => refuse("backup_target_unreadable")()],
    ["finds nothing", () => estimate()],
  ])("goes away when the next check %s, but not the focus", async (_, again) => {
    let first = true;
    await open({ estimate_backup: () => (first ? estimate([], [stale()]) : again()) }, 1);
    await choose(/^D:/);
    first = false;
    button(DELETE).focus();
    fireEvent.focus(window);
    await settled();
    expect(missing(DELETE)).toBe(true);
    expect(page()).not.toContain("Незавершённый бэкап");
    expect(focused()).toBe(radio(/^D:/));
  });

  test("goes away without taking the focus from elsewhere", async () => {
    let broken = false;
    await open(
      {
        estimate_backup: () =>
          broken ? refuse("backup_target_unreadable")() : estimate([], [stale()]),
      },
      1,
    );
    await choose(/^D:/);
    broken = true;
    password().focus();
    fireEvent.focus(window);
    await settled();
    expect(missing(DELETE)).toBe(true);
    expect(focused()).toBe(password());
  });
});
