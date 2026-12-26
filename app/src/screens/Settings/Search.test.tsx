import { act, fireEvent, within } from "@testing-library/react";
import { beforeEach, describe, expect, test } from "vitest";

import type { SettingChange, SettingsDto } from "../../bindings";
import { applyLanguage } from "../../i18n";
import { useAppStore } from "../../store/app";
import { cmdError, refuse, settled, type Answers } from "../../test-backend";
import { isListed } from "./listed";
import {
  alerts,
  button,
  changed,
  focused,
  lists,
  missing,
  open,
  press,
  section,
  statuses,
} from "./test-helpers";

const ROOTS = "Искать ещё и здесь";
const EXCLUDES = "Не искать здесь";
const IGNORED = "Игнорируемые папки";

const rows = (name: string) =>
  within(section(name))
    .queryAllByRole("listitem")
    .map((it) => it.querySelector("[title]")?.textContent);
const inside = (name: string, label: string) =>
  within(section(name)).getByRole<HTMLButtonElement>("button", { name: label });
const row = (name: string, path: string) =>
  within(section(name))
    .getAllByRole("listitem")
    .find((it) => it.querySelector("[title]")?.textContent === path);

function openSearch(first: SettingsDto = lists({}), answers: Answers = {}) {
  return open("search", first, answers);
}

/** The user picks `folder` in the dialog of Windows, or closes it. */
const picks = (folder: string | null): Answers => ({ "plugin:dialog|open": folder });

/** Presses a button like the keyboard: it has the focus. */
async function activate(control: HTMLElement) {
  control.focus();
  fireEvent.click(control);
  await settled();
}

const field = () => within(section(EXCLUDES)).getByRole<HTMLInputElement>("textbox");
const type = (value: string) => {
  fireEvent.change(field(), { target: { value } });
};
const typeAndEnter = async (value: string) => {
  type(value);
  fireEvent.keyDown(field(), { key: "Enter" });
  await settled();
};

beforeEach(() => {
  applyLanguage("ru");
});

describe("lists", () => {
  test("texts of empty ones", async () => {
    await openSearch();
    expect(section(ROOTS).textContent).toContain("Внутренние диски проверяются и так.");
    expect(section(EXCLUDES).textContent).toContain("Ничего не исключено");
    expect(section(IGNORED).textContent).toContain("Здесь появятся папки");
    expect(within(section(IGNORED)).queryByRole("button")).toBeNull();
  });

  test("a removed row gives the focus to the next one, the last one to «Add»", async () => {
    const { sent } = await openSearch(lists({ roots: ["D:\\A", "D:\\B"] }));
    await activate(button("Убрать: D:\\A"));
    expect(rows(ROOTS)).toEqual(["D:\\B"]);
    expect(focused()).toBe(row(ROOTS, "D:\\B"));
    await activate(button("Убрать: D:\\B"));
    expect(focused()).toBe(inside(ROOTS, "Добавить папку…"));
    expect(statuses()).toEqual(["Сохранено"]);
    expect(sent()).toEqual([
      { field: "remove_extra_root", value: "D:\\A" },
      { field: "remove_extra_root", value: "D:\\B" },
    ]);
  });

  test("nothing can be added to the ignored ones: the focus goes to the title", async () => {
    const { sent } = await openSearch(lists({ ignored: ["{HOME}\\x"] }));
    await activate(button("Вернуть: {HOME}\\x"));
    expect(focused()?.textContent).toBe(IGNORED);
    expect(sent()).toEqual([{ field: "restore_ignored", value: "{HOME}\\x" }]);
  });

  test("a row that was not removed stays, with the focus", async () => {
    const answers = { change_setting: refuse("config_read_only") };
    await openSearch(lists({ roots: ["D:\\A"] }), answers);
    await activate(button("Убрать: D:\\A"));
    expect(rows(ROOTS)).toEqual(["D:\\A"]);
    expect(focused()).toBe(button("Убрать: D:\\A"));
    expect(alerts()).toHaveLength(1);
  });

  test("states of the extra folders", async () => {
    const roots = ["D:\\A", "E:\\B", "\\\\nas\\C"];
    const states = { check_extra_roots: ["ok", "missing", "no_answer"] };
    await openSearch(lists({ roots }), states);
    const text = (path: string) => row(ROOTS, path)?.textContent;
    expect(text("D:\\A")).toBe("D:\\AУбрать");
    expect(text("E:\\B")).toContain("Не найдена на этом компьютере");
    expect(text("\\\\nas\\C")).toContain("Не отвечает");
  });
});

describe("a new folder", () => {
  test("comes from the dialog of Windows", async () => {
    const { calls, sent } = await openSearch(lists({}), picks("D:\\Saves"));
    await activate(inside(ROOTS, "Добавить папку…"));
    expect(rows(ROOTS)).toEqual(["D:\\Saves"]);
    await activate(inside(EXCLUDES, "Добавить папку…"));
    expect(rows(EXCLUDES)).toEqual(["D:\\Saves"]);
    expect(sent()).toEqual([
      { field: "add_extra_root", value: "D:\\Saves" },
      { field: "add_exclude_folder", value: "D:\\Saves" },
    ]);
    expect(calls.find(([name]) => name === "plugin:dialog|open")?.[1]).toEqual({
      options: { directory: true, title: ROOTS },
    });
  });

  test("a closed dialog changes nothing", async () => {
    const { sent } = await openSearch(lists({}), picks(null));
    await activate(inside(ROOTS, "Добавить папку…"));
    expect(sent()).toEqual([]);
  });

  test("one that is there already gets the focus", async () => {
    await openSearch(lists({ roots: ["D:\\A", "D:\\Saves"] }), picks("d:\\saves\\"));
    await activate(inside(ROOTS, "Добавить папку…"));
    expect(rows(ROOTS)).toEqual(["D:\\A", "D:\\Saves"]);
    expect(focused()).toBe(row(ROOTS, "D:\\Saves"));
    expect(statuses()).toEqual(["Уже есть в списке"]);
  });

  test("the reason of a refusal is under the buttons", async () => {
    const answers = { ...picks("C:\\Windows"), change_setting: refuse("folder_not_allowed") };
    await openSearch(lists({}), answers);
    await activate(inside(ROOTS, "Добавить папку…"));
    expect(section(ROOTS).textContent).toContain("Папку Windows и папку данных");
  });
});

describe("a pattern", () => {
  test("Enter saves it, the focus goes back to the button", async () => {
    const { sent } = await openSearch();
    await activate(button("Добавить шаблон"));
    expect(focused()).toBe(field());
    await typeAndEnter("*.iso");
    expect(rows(EXCLUDES)).toEqual(["*.iso"]);
    expect(focused()).toBe(button("Добавить шаблон"));
    expect(sent()).toEqual([{ field: "add_exclude_glob", value: "*.iso" }]);
  });

  test("leaving the field saves it, and the focus is not taken back", async () => {
    const { sent } = await openSearch();
    await activate(button("Добавить шаблон"));
    type("*.iso");
    act(() => {
      inside(ROOTS, "Добавить папку…").focus();
    });
    await settled();
    expect(sent()).toHaveLength(1);
    expect(focused()).toBe(inside(ROOTS, "Добавить папку…"));
  });

  test("another window is not a reason to save", async () => {
    const { sent } = await openSearch();
    await activate(button("Добавить шаблон"));
    type("*.is");
    // The page still has the focus in the field.
    fireEvent.blur(field());
    await settled();
    expect(sent()).toEqual([]);
    expect(field().value).toBe("*.is");
  });

  test("Esc closes the field, not the screen", async () => {
    const { sent } = await openSearch();
    await activate(button("Добавить шаблон"));
    type("*.iso");
    fireEvent.keyDown(field(), { key: "Escape" });
    await settled();
    expect(useAppStore.getState().screen).toBe("settings");
    expect(focused()).toBe(button("Добавить шаблон"));
    expect(sent()).toEqual([]);
    fireEvent.keyDown(focused() ?? document.body, { key: "Escape" });
    expect(useAppStore.getState().screen).toBe("welcome");
  });

  test("an empty field just closes", async () => {
    const { sent } = await openSearch();
    await activate(button("Добавить шаблон"));
    fireEvent.keyDown(field(), { key: "Enter" });
    expect(focused()).toBe(button("Добавить шаблон"));
    expect(sent()).toEqual([]);
  });

  test.each([
    ["bad_glob", "Шаблон написан с ошибкой. Пример: *.iso или D:\\Video\\**"],
    ["glob_matches_all", "Этот шаблон исключит все файлы"],
  ])("a wrong one stays with its reason: %s", async (code, reason) => {
    const { sent } = await openSearch(lists({}), { change_setting: refuse(code) });
    await activate(button("Добавить шаблон"));
    await typeAndEnter("*");
    expect(field().value).toBe("*");
    expect(field().getAttribute("aria-invalid")).toBe("true");
    const described = field().getAttribute("aria-describedby") ?? "";
    expect(document.getElementById(described)?.textContent).toBe(reason);
    expect(alerts()).toEqual([reason]);
    // Leaving it does not ask again, leaving the screen drops it.
    act(() => {
      inside(ROOTS, "Добавить папку…").focus();
    });
    await settled();
    expect(sent()).toHaveLength(1);
    press("Назад");
    act(() => {
      useAppStore.getState().openSettings("search");
    });
    await settled();
    expect(missing("Добавить шаблон")).toBe(false);
  });

  test("a wrong one stays while a folder is being added", async () => {
    await openSearch(lists({}), {
      ...picks("D:\\Saves"),
      change_setting: ({ change }: { change: SettingChange }) =>
        change.field === "add_exclude_glob" ? refuse("bad_glob")() : lists({ excludes: ["D:\\Saves"] }),
    });
    await activate(button("Добавить шаблон"));
    await typeAndEnter("a[b");
    await activate(inside(EXCLUDES, "Добавить папку…"));
    expect(rows(EXCLUDES)).toEqual(["D:\\Saves"]);
    expect(field().value).toBe("a[b");
    expect(focused()).toBe(inside(EXCLUDES, "Добавить папку…"));
  });

  test("one that is there already", async () => {
    await openSearch(lists({ excludes: ["*.iso", "*.tmp"] }));
    await activate(button("Добавить шаблон"));
    await typeAndEnter("*.ISO");
    expect(statuses()).toEqual(["Уже есть в списке"]);
    expect(focused()).toBe(row(EXCLUDES, "*.iso"));
  });

  test("a mistake from the file is marked, everything is off", async () => {
    await openSearch(lists({ excludes: ["*.iso", "a[b"] }));
    expect(section(EXCLUDES).textContent).toContain("Исключения не действуют, пока есть ошибка");
    expect(row(EXCLUDES, "a[b")?.textContent).toContain("Шаблон написан с ошибкой");
    expect(row(EXCLUDES, "*.iso")?.textContent).not.toContain("ошибкой");
    await activate(button("Убрать: a[b"));
    expect(section(EXCLUDES).textContent).not.toContain("не действуют");
  });
});

describe("a line that is there already", () => {
  test.each([
    ["D:/Video", "D:\\Video"],
    ["d:\\video\\", "D:\\Video"],
    ["*.ISO", "*.iso"],
  ])("%s", async (typed, listed) => {
    await openSearch(lists({ excludes: ["D:\\Video", "*.iso", "*.tmp"] }));
    await activate(button("Добавить шаблон"));
    await typeAndEnter(typed);
    expect(statuses()).toEqual(["Уже есть в списке"]);
    expect(focused()).toBe(row(EXCLUDES, listed));
  });

  // As Rust compares them: `folder_of_exclude_glob`, `eq_ci`.
  test.each<[string, string | null, string, boolean]>([
    ["D:\\Video", "D:\\Video", "D:/Video//", true],
    ["D:\\", "D:\\", "d:/", true],
    ["\\\\nas\\a", "\\\\nas\\a", "//NAS/a", true],
    ["D:\\a[[]b", "D:\\a[b", "D:\\a[[]b\\", true],
    ["D:\\Video", "D:\\Video", "D:\\Video\\*", false],
    ["D:\\Video\\*", null, "D:/Video/*", false],
    ["D:\\ab", "D:\\ab", "D:\\[ab]", false],
    ["nas\\a", null, "\\\\nas\\a", false],
  ])("pattern %s (%s) and %s: %s", (value, folder, typed, same) => {
    expect(isListed({ value, folder, name: value, content: null }, typed, true)).toBe(same);
  });

  test("the brackets of a picked folder are only brackets", () => {
    const picked = "D:\\a[b]";
    const listed = (folder: string) => ({ value: "", folder, name: "", content: null });
    expect(isListed(listed(picked), picked, false)).toBe(true);
    expect(isListed(listed("D:\\ab"), picked, false)).toBe(false);
    expect(isListed(listed("\\\\nas\\a"), "\\\\?\\UNC\\NAS\\a", false)).toBe(true);
    expect(isListed(listed("D:\\a"), "\\\\?\\D:\\a", false)).toBe(true);
  });
});

/** Rust, whose answers come when the test wants them. A change is made when it is asked for. */
function slowRust(first: SettingsDto) {
  let now = first;
  const waiting: { change: SettingChange; answer: () => Promise<void> }[] = [];
  const answers: Answers = {
    get_settings: () => now,
    change_setting: ({ change }: { change: SettingChange }) =>
      new Promise<SettingsDto>((resolve) => {
        const bad = change.field === "add_exclude_glob" && change.value.includes("[");
        now = bad ? now : changed(now, change);
        const then = now;
        waiting.push({
          change,
          answer: () => {
            resolve(Promise.resolve().then(bad ? refuse("bad_glob") : () => then));
            return settled();
          },
        });
      }),
  };
  const asked = () => waiting.map(({ change }) => change.field);
  const answer = async (field: SettingChange["field"]) => {
    const [found] = waiting.splice(asked().indexOf(field), 1);
    await found?.answer();
  };
  return { answers, asked, answer };
}

describe("a folder on a computer that does not answer", () => {
  const addRoot = async () => {
    const rust = slowRust(lists({ roots: ["D:\\A"] }));
    await openSearch(lists({}), { ...rust.answers, ...picks("\\\\nas\\Saves") });
    await activate(inside(ROOTS, "Добавить папку…"));
    return rust;
  };

  test("other changes do not wait for it, and its answer does not undo them", async () => {
    const { asked, answer } = await addRoot();
    await activate(button("Добавить шаблон"));
    await typeAndEnter("*.iso");
    expect(asked()).toEqual(["add_extra_root", "add_exclude_glob"]);
    await answer("add_exclude_glob");
    expect(rows(EXCLUDES)).toEqual(["*.iso"]);
    // It was made before the pattern.
    await answer("add_extra_root");
    expect(rows(EXCLUDES)).toEqual(["*.iso"]);
    expect(rows(ROOTS)).toEqual(["D:\\A", "\\\\nas\\Saves"]);
    expect(section(ROOTS).textContent).toContain("Сохранено");
    expect(focused(), "not taken from where the user is").toBe(button("Добавить шаблон"));
  });

  test("a row can be removed meanwhile", async () => {
    const { asked, answer } = await addRoot();
    await activate(button("Убрать: D:\\A"));
    expect(asked()).toEqual(["add_extra_root", "remove_extra_root"]);
    await answer("remove_extra_root");
    await answer("add_extra_root");
    expect(rows(ROOTS)).toEqual(["\\\\nas\\Saves"]);
  });
});

test("a refused pattern keeps its reason when a row is removed meanwhile", async () => {
  const { answers, answer } = slowRust(lists({ excludes: ["*.tmp"] }));
  await openSearch(lists({}), answers);
  await activate(button("Добавить шаблон"));
  type("a[b");
  // Leaving the field sends the pattern.
  await activate(button("Убрать: *.tmp"));
  await answer("add_exclude_glob");
  await answer("remove_exclude");
  expect(rows(EXCLUDES)).toEqual([]);
  expect(field().value).toBe("a[b");
  expect(field().getAttribute("aria-invalid")).toBe("true");
  expect(alerts()).toEqual([expect.stringMatching(/^Шаблон написан с ошибкой/)]);
});

test("a failed save is said beside the list", async () => {
  const error = { ...cmdError("config_save_failed"), args: { error: "Нет устройства." } };
  await openSearch(lists({}), {
    ...picks("D:\\Saves"),
    change_setting: () => Promise.reject(error as unknown as Error),
  });
  await activate(inside(ROOTS, "Добавить папку…"));
  expect(section(ROOTS).textContent).toContain("Не удалось сохранить: Нет устройства.");
  expect(section(EXCLUDES).textContent).not.toContain("Не удалось");
});
