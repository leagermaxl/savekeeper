import { act, fireEvent, screen, within } from "@testing-library/react";
import { describe, expect, test } from "vitest";

import type { BackupEstimate, EstimateBlocker, EstimateWarning } from "../../bindings";
import { applyLanguage } from "../../i18n";
import { useAppStore } from "../../store/app";
import { useBackupStore } from "../../store/backup";
import { config, info, refuse, settled } from "../../test-backend";
import { BACKUP } from "../BackupProgress/test-helpers";
import {
  about,
  alerts,
  box,
  button,
  choose,
  DRIVES,
  estimate,
  findings,
  focused,
  GB,
  isDisabled,
  open,
  page,
  plain,
  press,
  radio,
  space,
  START,
  type Asked,
} from "./test-helpers";

const names = () => screen.getAllByRole("radio").map((it) => plain(it.closest("label")?.textContent));
/** `settled` would wait for answers that are held back. */
const rounds = async () => {
  for (let round = 0; round < 5; round += 1) {
    await act(() => new Promise((resolve) => setTimeout(resolve, 0)));
  }
};
const refocus = async () => {
  fireEvent.focus(window);
  await settled();
};

describe("drives", () => {
  test("their order, space and warnings; nothing is chosen", async () => {
    const { asked } = await open();
    expect(names()).toEqual([
      "E: Backups USB · exFAT свободно 58 ГБ хватит",
      "D: Data NTFS свободно 312 ГБ хватит",
      "C: NTFS свободно 3 ГБ нужно 9,1 ГБ",
    ]);
    expect(about(radio(/^E:/))).toBe("");
    expect(about(radio(/^D:/))).toMatch(/^На одном диске с Windows\. Бэкап уцелеет, только если/);
    expect(about(radio(/^C:/))).toBe("Windows стоит здесь: при форматировании бэкап пропадёт");
    expect(screen.queryByRole("radio", { checked: true })).toBeNull();
    expect(asked()).toEqual([]);
    expect(page()).toContain("5,8 ГБ → архив ≈ 4,1 ГБ");
    expect(screen.getByRole("radiogroup", { name: "Куда сохранить" })).toBeTruthy();
  });

  test("encryption and the format change what is needed", async () => {
    await open({ list_drives: [space("E", 12)] });
    expect(names()[0]).toMatch(/хватит$/);
    fireEvent.click(box(/^Зашифровать/));
    await settled();
    expect(names()[0]).toMatch(/нужно 18 ГБ$/);
    await press(/^Имя и формат/);
    await choose(/^Папка/);
    expect(names()[0]).toMatch(/хватит$/);
    expect(page()).not.toContain("архив");
  });

  test("the space of a network drive is known after the choice", async () => {
    const network = space("Z", 0, { kind: "network", fs: null, total_bytes: 0 });
    await open({
      list_drives: [network],
      estimate_backup: { ...estimate(), fs_kind: { kind: "network" } },
    });
    expect(names()).toEqual(["Z: сетевой узнаем после выбора"]);
    await choose(/^Z:/);
    expect(names()).toEqual(["Z: сетевой свободно 58 ГБ хватит"]);
  });

  test.each<[BackupEstimate["fs_kind"], string]>([
    [{ kind: "ntfs" }, "NTFS "],
    [{ kind: "ex_fat" }, "exFAT "],
    [{ kind: "other", name: "UDF" }, "UDF "],
    [{ kind: "network" }, "сетевая папка "],
    [{ kind: "other", name: "" }, ""],
  ])("the file system of a folder is known after the check: %o", async (fs_kind, name) => {
    await open({
      "plugin:dialog|open": "F:\\копии",
      estimate_backup: { ...estimate(), fs_kind },
    });
    await press("Другая папка…");
    expect(names().at(-1)).toBe(`F:\\копии ${name}свободно 58 ГБ хватит`);
  });

  test("the space of a folder that is not there is not 0 bytes", async () => {
    const gone = {
      ...estimate([{ kind: "not_writable" }]),
      free_bytes: 0,
      fs_kind: { kind: "other", name: "" } as const,
    };
    await open({ "plugin:dialog|open": "F:\\копии", estimate_backup: gone });
    await press("Другая папка…");
    expect(names().at(-1)).toBe("F:\\копии место неизвестно");
    expect(alerts()).toHaveLength(1);
  });

  test("a full read-only drive has 0 bytes", async () => {
    const full = estimate([
      { kind: "not_writable" },
      { kind: "insufficient_space", required_bytes: 9.1 * GB },
    ]);
    await open({
      "plugin:dialog|open": "F:\\копии",
      estimate_backup: { ...full, free_bytes: 0 },
    });
    await press("Другая папка…");
    expect(names().at(-1)).toBe("F:\\копии exFAT свободно 0 Б нужно 9,1 ГБ");
    expect(alerts().join(" ")).toContain("нужно 9,1 ГБ, свободно 0 Б");
  });

  test("the space of a folder that could not be checked is not promised", async () => {
    await open({
      "plugin:dialog|open": "F:\\копии",
      estimate_backup: refuse("backup_target_unreadable"),
    });
    await press("Другая папка…");
    expect(names().at(-1)).toBe("F:\\копии место неизвестно");
  });

  test("a network drive that could not be checked too", async () => {
    const network = space("Z", 0, { kind: "network", fs: null, total_bytes: 0 });
    await open({
      list_drives: [network],
      estimate_backup: refuse("backup_target_unreadable"),
    });
    await choose(/^Z:/);
    expect(names()).toEqual(["Z: сетевой место неизвестно"]);
  });

  test("no drive to use: any folder still can be chosen", async () => {
    const { calls, asked } = await open({
      list_drives: [DRIVES[0], DRIVES[1]],
      "plugin:dialog|open": "D:\\Мои бэкапы",
    });
    expect(page()).toContain("Подключите внешний диск и нажмите “Обновить”");
    await choose(/^D:/);
    await press("Другая папка…");
    expect(calls.find(([name]) => name === "plugin:dialog|open")?.[1]).toEqual({
      options: { directory: true, title: "Куда сохранить", defaultPath: "D:\\" },
    });
    expect(radio(/Мои бэкапы/).checked).toBe(true);
    expect(asked().at(-1)?.target.parent_dir).toBe("D:\\Мои бэкапы");
  });

  test("a drive that is unplugged is not chosen any more", async () => {
    let list = DRIVES;
    await open({ list_drives: () => list });
    await choose(/^E:/);
    list = DRIVES.slice(0, 2);
    await refocus();
    expect(page()).toContain("Диск E: отключён");
    list = DRIVES;
    await press("Обновить");
    expect(radio(/^E:/).checked).toBe(false);
    await choose(/^E:/);
    expect(page()).not.toContain("отключён");
  });

  test("a late answer for another drive is not shown", async () => {
    const waiting: Record<string, (answer: BackupEstimate) => void> = {};
    await open({
      estimate_backup: ({ target }: Asked) =>
        new Promise((resolve) => {
          waiting[target.parent_dir] = resolve;
        }),
    });
    fireEvent.click(radio(/^D:/));
    await rounds();
    fireEvent.click(radio(/^E:/));
    await rounds();
    expect(page()).toContain("Проверяем выбранное место…");
    fireEvent.click(button(START));
    expect(about(button(START))).toBe("Подождите, выбранное место ещё проверяется");

    expect(Object.keys(waiting)).toEqual(["D:\\", "E:\\"]);
    waiting["E:\\"]?.(estimate());
    await rounds();
    waiting["D:\\"]?.(estimate([{ kind: "not_writable" }]));
    await settled();
    expect(alerts()).toEqual([]);
    expect(isDisabled()).toBe(false);
    expect(about(button(START))).toBe("");
  });

  test("a drive that is chosen again is asked again", async () => {
    const waiting: [string, (answer: BackupEstimate) => void][] = [];
    await open({
      estimate_backup: ({ target }: Asked) =>
        new Promise((resolve) => {
          waiting.push([target.parent_dir, resolve]);
        }),
    });
    for (const drive of [/^D:/, /^E:/, /^D:/]) {
      fireEvent.click(radio(drive));
      await rounds();
    }
    expect(waiting.map(([dir]) => dir)).toEqual(["D:\\", "E:\\", "D:\\"]);
    // The answer to the first visit comes last.
    waiting[2]?.[1](estimate());
    await rounds();
    waiting[0]?.[1](estimate([{ kind: "not_writable" }]));
    await settled();
    expect(alerts()).toEqual([]);
    expect(isDisabled()).toBe(false);
  });

  test("a new visit does not take the answers for the old selection", async () => {
    const waiting: ((answer: BackupEstimate) => void)[] = [];
    const { calls } = await open({
      estimate_backup: () =>
        new Promise((resolve) => {
          waiting.push(resolve);
        }),
    });
    const visit = async () => {
      fireEvent.click(radio(/^E:/));
      await rounds();
    };
    await visit();
    act(() => {
      useAppStore.getState().go("results");
    });
    await rounds();
    act(() => {
      useAppStore.getState().go("backup-setup");
    });
    await rounds();
    await visit();
    expect(waiting).toHaveLength(2);
    expect(calls.filter(([name]) => name === "estimate_size")).toHaveLength(2);
    waiting[1]?.(estimate());
    await rounds();
    waiting[0]?.(estimate([{ kind: "not_writable" }]));
    await settled();
    expect(alerts()).toEqual([]);
  });
});

describe("blockers", () => {
  const limit = { kind: "fs_limit", bytes: 6 * GB, max_bytes: 4 * GB - 1 } as const;
  test.each<[string, EstimateBlocker, RegExp, boolean?]>([
    [
      "space",
      { kind: "insufficient_space", required_bytes: 60 * GB },
      /^Не хватает места: нужно 60 ГБ, свободно 58 ГБ\. Выберите другой диск\.$/,
    ],
    [
      "space with encryption",
      { kind: "insufficient_space", required_bytes: 60 * GB },
      /вдвое больше места/,
      true,
    ],
    ["archive", { ...limit, subject: "archive" }, /файлы до 4 ГБ\. .*“Папка” или .*exFAT/],
    ["encrypted archive", { ...limit, subject: "archive" }, /4 ГБ\. Выберите диск NTFS/, true],
    ["file", { ...limit, subject: "file" }, /файл размером 6 ГБ.*Выберите диск NTFS или exFAT/],
    [
      "inside a finding",
      { kind: "target_inside_source", finding: "f1" },
      /находку “Проекты”.*Выберите другую папку/,
    ],
    ["not writable", { kind: "not_writable" }, /Выберите папку на этом диске/],
    ["folder with encryption", { kind: "encrypt_with_dir" }, /только для ZIP/],
  ])("%s", async (_, blocker, text, encrypt = false) => {
    await open(
      { estimate_backup: estimate([blocker]), get_report: findings({ f1: "Проекты" }) },
      encrypt ? 1 : 0,
    );
    expect(isDisabled()).toBe(false);
    await choose(/^E:/);
    expect(alerts()).toEqual([expect.stringMatching(text)]);
    expect(about(radio(/^E:/))).toMatch(text);
    expect(isDisabled()).toBe(true);
    expect(about(button(START))).toMatch(/^В выбранное место сохранить нельзя/);
    fireEvent.click(button(START));
    await settled();
    expect(alerts()).toHaveLength(1);
  });

  test("a place that cannot be checked, until it can", async () => {
    let broken = true;
    await open({
      estimate_backup: () => (broken ? refuse("backup_target_unreadable")() : estimate()),
    });
    await choose(/^E:/);
    expect(alerts()[0]).toMatch(/^Не удалось проверить выбранное место/);
    expect(isDisabled()).toBe(true);
    broken = false;
    await press("Обновить");
    expect(alerts()).toEqual([]);
    expect(isDisabled()).toBe(false);
  });

  test("without a scan there is nothing to save", async () => {
    await open({ get_selection: refuse("no_report") });
    expect(alerts()).toEqual(["Нет открытого скана. Запустите новый или откройте прошлый."]);
    expect(isDisabled()).toBe(true);
    await press("Назад");
    expect(useAppStore.getState().screen).toBe("results");
  });
});

test("it is not known what is running", async () => {
  await open({ get_running_apps: refuse("scan_internal") });
  expect(alerts()).toEqual(["Внутренняя ошибка программы."]);
  await choose(/^E:/);
  expect(isDisabled()).toBe(false);
});

describe("the way to the Journal and back", () => {
  const leave = async () => {
    await open({ start_backup: refuse("scan_internal", "action:1") });
    await choose(/^E:/);
    await press(/^Имя и формат/);
    fireEvent.click(radio(/^Папка/));
    await settled();
    await press(START);
    await press("Подробнее");
    expect(useAppStore.getState().screen).toBe("journal");
  };

  test("the choices stay", async () => {
    await leave();
    await press("Назад");
    expect(radio(/^E:/).checked).toBe(true);
    expect(button(/^Имя и формат/).textContent).toContain("Папка");
    expect(useBackupStore.getState().choice).toBeUndefined();
  });

  test("but not for another backup", async () => {
    await leave();
    expect(useBackupStore.getState().choice).toBeDefined();
    act(() => {
      useAppStore.getState().go("welcome");
    });
    expect(useBackupStore.getState().choice).toBeUndefined();
  });
});

describe("warnings", () => {
  const rights = (ids: string[]): EstimateWarning => ({ kind: "requires_elevation", ids });
  const report = { get_report: findings({ drivers: "Драйверы", a: "A", b: "B" }) };

  test.each<[string, EstimateWarning, string]>([
    ["system drive", { kind: "target_on_system_drive" }, "Windows стоит здесь: при форматировании"],
    ["system disk", { kind: "target_on_system_disk" }, "На одном диске с Windows. Бэкап уцелеет"],
    ["drivers", rights(["drivers"]), "Windows спросит разрешение в начале записи"],
    ["rights", rights(["a", "b"]), "Без прав администратора могут не сохраниться: 2. Чтобы"],
    ["unknown size", { kind: "unknown_size", ids: ["a"] }, "Размер неизвестен у находок: 1."],
    ["large", { kind: "large_selection" }, "Выбрано больше 100 ГБ"],
    ["exclusions", { kind: "exclusions_changed" }, "Исключения изменились после скана. Часть"],
  ])("%s", async (_, warning, text) => {
    await open({
      ...report,
      list_drives: DRIVES.slice(2),
      estimate_backup: estimate([], [warning]),
    });
    expect(page()).not.toContain(text);
    await choose(/^E:/);
    expect(page()).toContain(text);
    expect(isDisabled()).toBe(false);
  });

  test("drivers are not counted with the rest", async () => {
    await open({ ...report, estimate_backup: estimate([], [rights(["drivers", "a"])]) });
    await choose(/^E:/);
    expect(page()).toContain("Windows спросит разрешение");
    expect(page()).toContain("могут не сохраниться: 1.");
  });

  test("an elevated program does not ask to be restarted", async () => {
    await open({
      ...report,
      get_start_info: { ...info, is_elevated: true },
      estimate_backup: estimate([], [rights(["drivers", "a"])]),
    });
    await choose(/^E:/);
    expect(page()).not.toMatch(/разрешение|администратора/);
  });

  test("a new scan after a change of the exclusions", async () => {
    const { calls } = await open({ estimate_backup: estimate([], [{ kind: "exclusions_changed" }]) });
    await choose(/^E:/);
    await press("Сканировать заново");
    expect(calls.some(([name]) => name === "start_scan")).toBe(true);
    expect(useAppStore.getState().screen).toBe("scanning");
  });

  test("a huge file needs its mark", async () => {
    const huge = (finding: string, size: number): EstimateWarning => ({
      kind: "huge_file",
      finding,
      bytes: size * GB,
    });
    const { calls } = await open({
      ...report,
      estimate_backup: estimate([], [huge("a", 60), huge("b", 70)]),
      start_backup: BACKUP,
    });
    await choose(/^E:/);
    expect(isDisabled()).toBe(false);
    await press(START);
    const first = box(/^Сохранить файл размером 60\sГБ\s*· A$/);
    expect(focused()).toBe(first);
    expect(first.getAttribute("aria-invalid")).toBe("true");
    expect(about(first)).toMatch(/^Отметьте, что файл нужен/);
    fireEvent.click(first);
    await press(START);
    expect(focused()).toBe(box(/70\sГБ\s*· B$/));
    fireEvent.click(box(/70\sГБ/));
    await press(START);
    expect(alerts()).toEqual([]);
    const [, args] = calls.find(([name]) => name === "start_backup") ?? [];
    expect(args).toMatchObject({ options: { huge_file_confirmed: true }, passphrase: null });
  });
});

describe("the rest of the screen", () => {
  test("start without a target leads to the list", async () => {
    await open();
    await press(START);
    expect(focused()).toBe(radio(/^E:/));
    expect(about(screen.getByRole("radiogroup"))).toBe("Выберите, куда сохранить");
    expect(radio(/^E:/).checked).toBe(false);
    await choose(/^E:/);
    expect(alerts()).toEqual([]);
  });

  test("running programs, asked again after a return to the window", async () => {
    let apps = [
      { name: "Google Chrome", findings: 2 },
      { name: "OBS Studio", findings: 1 },
    ];
    await open({ get_running_apps: () => apps });
    expect(page()).toContain("Закройте перед началом: Google Chrome, OBS Studio");
    apps = [];
    await refocus();
    expect(page()).not.toContain("Закройте");
  });

  test("the name: invalid characters are replaced, an empty one is the default", async () => {
    await open();
    const line = /^Имя и формат: SaveKeeper-DESKTOP-01-20260928-1430, ZIP$/;
    await press(line);
    const name = screen.getByLabelText<HTMLInputElement>("Имя");
    fireEvent.change(name, { target: { value: "a:b" } });
    expect(button("Имя и формат: a_b, ZIP")).toBeTruthy();
    fireEvent.change(name, { target: { value: "" } });
    expect(name.value).toBe("");
    fireEvent.blur(name);
    expect(name.value).toBe("SaveKeeper-DESKTOP-01-20260928-1430");
    expect(button(line)).toBeTruthy();
  });

  test("the format of the config", async () => {
    const saved = config();
    await open({
      get_config: { ...saved, backup: { ...saved.backup, format: "dir", encrypt: true } },
    });
    expect(button(/, Папка$/)).toBeTruthy();
    expect(box(/^Зашифровать/).checked).toBe(false);
  });

  test("in English", async () => {
    await open();
    applyLanguage("en");
    await settled();
    const group = within(screen.getByRole("radiogroup", { name: "Where to save" }));
    expect(plain(group.getAllByRole("radio")[0]?.closest("label")?.textContent)).toBe(
      "E: Backups USB · exFAT 58 GB free enough",
    );
  });
});
