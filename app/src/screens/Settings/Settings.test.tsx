import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, test, vi } from "vitest";

import { App } from "../../App";
import type { ConfigFileState, SettingChange, SettingsDto } from "../../bindings";
import i18n, { applyLanguage } from "../../i18n";
import { useAppStore } from "../../store/app";
import { backend, cmdError, refuse, settings, settled } from "../../test-backend";
import {
  alerts,
  button,
  changed,
  focused,
  missing,
  open,
  press,
  section,
  statuses,
} from "./test-helpers";

const tab = (name: string) => screen.getByRole("tab", { name });
const selected = () => screen.getByRole("tab", { selected: true }).textContent;
const radio = (name: string) => screen.getAllByRole<HTMLInputElement>("radio", { name });

beforeEach(() => {
  applyLanguage("ru");
});

describe("tabs", () => {
  test("one stop for Tab, the arrows switch at once", async () => {
    await open("general");
    expect(screen.getByRole("tablist").getAttribute("aria-orientation")).toBe("vertical");
    act(() => {
      tab("Общие").focus();
    });
    for (const [key, name] of [
      ["ArrowDown", "Поиск"],
      ["End", "Данные"],
      ["ArrowUp", "Игры"],
      ["ArrowUp", "ИИ"],
      ["Home", "Общие"],
    ] as const) {
      fireEvent.keyDown(focused() ?? document.body, { key });
      // Radix moves the focus in a timer.
      await settled();
      expect([selected(), focused()], key).toEqual([name, tab(name)]);
      const stops = screen.getAllByRole("tab").filter((it) => it.tabIndex === 0);
      expect(stops).toEqual([tab(name)]);
    }
  });

  test("a link opens its tab, the next time it is the first one again", async () => {
    backend();
    render(<App />);
    await settled();
    act(() => {
      useAppStore.getState().openSettings("ai");
    });
    expect(selected()).toBe("ИИ");
    await settled();
    expect(screen.getByRole("heading", { level: 2 }).textContent).toBe("Анализ с помощью ИИ");
    press("Назад");
    press("Настройки");
    expect(selected()).toBe("Общие");
  });

  test("settings that did not load", async () => {
    await open("general", {}, { get_settings: refuse("no_data_dir") });
    expect(alerts()).toEqual([expect.stringMatching(/^Не нашлось папки/)]);
    expect(screen.getAllByRole("tab")).toHaveLength(5);
  });
});

describe("language and theme", () => {
  test("are applied and saved at once", async () => {
    const { sent } = await open("general");
    fireEvent.click(radio("Тёмная")[0] as HTMLElement);
    // Before the answer the choice is visible already.
    expect(radio("Тёмная")[0]?.checked).toBe(true);
    await settled();
    expect(document.documentElement.dataset["theme"]).toBe("dark");
    expect(statuses()).toEqual(["Сохранено"]);
    fireEvent.click(radio("English")[0] as HTMLElement);
    await settled();
    expect(i18n.language).toBe("en");
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Settings");
    expect(sent()).toEqual([
      { field: "theme", value: "dark" },
      { field: "language", value: "en" },
    ]);
  });

  test("the old value comes back if the new one was not saved", async () => {
    const error = { ...cmdError("config_save_failed"), args: { error: "Нет места на диске." } };
    await open("general", {}, { change_setting: () => Promise.reject(error as unknown as Error) });
    fireEvent.click(radio("Тёмная")[0] as HTMLElement);
    await settled();
    expect(radio("Тёмная")[0]?.checked).toBe(false);
    expect(radio("Как в Windows").map((it) => it.checked)).toEqual([true, true]);
    expect(alerts()).toEqual(["Не удалось сохранить: Нет места на диске."]);
    expect(statuses()).toEqual([]);
  });

  test("the last click wins, not the slowest answer", async () => {
    let now = settings();
    const answers: (() => void)[] = [];
    const { calls } = await open(
      "general",
      {},
      {
        change_setting: ({ change }: { change: SettingChange }) =>
          new Promise<SettingsDto>((resolve) => {
            answers.push(() => {
              now = changed(now, change);
              resolve(now);
            });
          }),
      },
    );
    fireEvent.click(radio("Русский")[0] as HTMLElement);
    fireEvent.click(radio("English")[0] as HTMLElement);
    await settled();
    // The second one waits for the first.
    expect(calls.filter(([name]) => name === "change_setting")).toHaveLength(1);
    expect(radio("English")[0]?.checked).toBe(true);
    answers[0]?.();
    await settled();
    answers[1]?.();
    await settled();
    expect(i18n.language).toBe("en");
    expect(radio("English")[0]?.checked).toBe(true);
  });
});

describe("state of the config file", () => {
  test.each<[ConfigFileState, string]>([
    [
      { kind: "restored", backup: "E:\\c.bak" },
      "Файл настроек был повреждён. Действуют значения по умолчанию, старый файл сохранён: E:\\c.bak",
    ],
    [
      { kind: "newer" },
      "Файл настроек создан более новой версией SaveKeeper. Действуют значения по умолчанию, изменить их здесь нельзя",
    ],
    [
      { kind: "unreadable", error: "Отказано в доступе" },
      "Файл настроек не читается: Отказано в доступе. Действуют значения по умолчанию, изменить их здесь нельзя",
    ],
  ])("%o", async (file, text) => {
    await open("general", { file });
    expect(statuses()).toEqual([text]);
    const readOnly = file.kind !== "restored";
    const enabled = () =>
      [...screen.queryAllByRole("radio"), ...screen.queryAllByRole("checkbox")].filter(
        (it) => !it.matches(":disabled"),
      ).length;
    expect(enabled()).toBe(readOnly ? 0 : 6);
    fireEvent.mouseDown(tab("Поиск"));
    expect(button("Добавить шаблон").disabled).toBe(readOnly);
    for (const add of screen.getAllByRole<HTMLButtonElement>("button", { name: "Добавить папку…" })) {
      expect(add.disabled).toBe(readOnly);
    }
    fireEvent.mouseDown(tab("Игры"));
    expect(enabled()).toBe(readOnly ? 0 : 1);
    expect(button("Обновить").disabled).toBe(false);
    fireEvent.mouseDown(tab("Данные"));
    expect(button("Открыть логи").disabled).toBe(false);
  });

  test("nothing is said about a good one", async () => {
    await open("general");
    expect(statuses()).toEqual([]);
  });
});

describe("data", () => {
  const targets = (calls: [string, unknown][]) =>
    calls.filter(([name]) => name === "open_path").map(([, args]) => args);

  test("Explorer gets a name, never a path", async () => {
    const { calls } = await open("data");
    for (const name of ["Открыть папку", "Открыть логи", "Показать в Проводнике"]) {
      press(name);
      await settled();
    }
    expect(targets(calls)).toEqual([
      { target: { kind: "data_dir" } },
      { target: { kind: "log_file" } },
      { target: { kind: "config_file" } },
    ]);
    expect(section("Где хранятся данные").textContent).toContain("переезжают вместе с ней");
    expect(section("Файл настроек").textContent).toContain("E:\\Tools\\savekeeper.config.json");
  });

  test("a folder in the profile and a warning about it", async () => {
    await open("data", { portable: false, data_dir_warning: "not_writable" });
    const text = section("Где хранятся данные").textContent;
    expect(text).toContain("В профиле Windows, пропадут при переустановке");
    expect(text).toContain("В папку программы нельзя писать");
  });

  test("an error stays beside its button", async () => {
    await open("data", {}, { open_path: refuse("file_missing") });
    press("Показать в Проводнике");
    await settled();
    expect(section("Файл настроек").textContent).toContain("Файл не найден.");
    expect(alerts()).toHaveLength(1);
  });

  test("the Journal and back to the same button", async () => {
    await open("data");
    act(() => {
      button("Открыть журнал").focus();
    });
    press("Открыть журнал");
    await settled();
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Журнал");
    press("Назад");
    expect(selected()).toBe("Данные");
    expect(focused()).toBe(button("Открыть журнал"));
  });
});

test("there is no way into the settings during a scan", async () => {
  vi.stubGlobal("matchMedia", () => Object.assign(new EventTarget(), { matches: false }));
  backend();
  render(<App />);
  await settled();
  act(() => {
    useAppStore.setState({ activeJob: { id: "1", kind: "scan" } });
    useAppStore.getState().openSettings();
  });
  expect(missing("Назад")).toBe(true);
});
