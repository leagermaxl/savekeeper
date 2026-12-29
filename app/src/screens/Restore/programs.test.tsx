import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, test } from "vitest";

import { App } from "../../App";
import type { RestoreProgramsDto, RestoreStateDto } from "../../bindings";
import { applyLanguage } from "../../i18n";
import { useAppStore } from "../../store/app";
import { useRestoreStore } from "../../store/restore";
import { backend, cmdError, refuse, settled } from "../../test-backend";
import { box, checked, mockLayout } from "../Results/test-helpers";
import {
  AGE,
  endJob,
  finding,
  homeless,
  installed,
  INSTALLING,
  OPENED,
  opened,
  OPENING,
  options,
  plan,
  PROGRAMS,
  restoring,
  stage,
} from "./test-helpers";
import { body, button, expand, isOff, openPlan, pause, press } from "./test-screen";

beforeEach(() => {
  applyLanguage("ru");
  sessionStorage.clear();
  mockLayout();
});

const elden = finding("elden");
const shots = homeless("shots");
const obs = homeless("scenes", "OBS Studio");
const withPrograms = (more: Partial<RestoreProgramsDto> = {}, findings = [elden, shots, obs]) =>
  plan(findings, { programs: { ...PROGRAMS, ...more } });
const program = (name: string) => screen.getByRole<HTMLInputElement>("checkbox", { name });
const install = async () => {
  await press("Установить программы");
  await press("Установить");
};
const failed = {
  id: "OBSProject.OBSStudio",
  result: "failed",
  code: "0x8A150034",
  message: "No network",
} as const;
const good = { id: "Valve.Steam", result: "installed", code: null, message: null } as const;

test("why they come first, and how many winget has", async () => {
  await openPlan(withPrograms());
  expect(body()).toContain("Без них некуда вернуть настройки: Steam, OBS Studio.");
  expect(body()).toContain("3 из 4 есть в winget");
  await press("Установить вручную: 1");
  expect(body()).toContain("Old Tool · 1.2 · Somebody");
});

test("without a finding that needs one they can be skipped", async () => {
  await openPlan(withPrograms({}, [elden]));
  expect(body()).toContain("Можно пропустить.");
});

test("the list: all but the installed ones are marked; the search narrows «all»", async () => {
  const { sent } = await openPlan(withPrograms());
  await press("Выбрать…");
  expect(program("Valve.Steam").checked).toBe(true);
  expect(program("7zip.7zip· уже установлена").checked).toBe(false);
  fireEvent.change(screen.getByRole("searchbox", { name: "Поиск программы" }), {
    target: { value: "obs" },
  });
  expect(screen.queryByRole("checkbox", { name: "Valve.Steam" })).toBeNull();
  await press("Снять все");
  expect(body()).toContain("отмечено: 1");
  await install();
  expect(sent("restore_install_programs")).toEqual([{ ids: ["Valve.Steam"] }]);
});

test("the question comes first, and «Cancel» changes nothing", async () => {
  const { count } = await openPlan(withPrograms());
  await press("Установить программы");
  expect(body()).toContain(
    "Установить программы: 2? winget скачает их из интернета и примет лицензионные соглашения за вас",
  );
  expect(document.activeElement).toBe(button("Отмена"));
  await press("Отмена");
  expect(document.activeElement).toBe(button("Установить программы"));
  expect(count("restore_install_programs")).toBe(0);
});

test("the state of every program, and what is off meanwhile", async () => {
  await openPlan(withPrograms());
  await install();
  expect(body()).toContain("0 из 2");
  expect(body()).toContain("Valve.Steam · ждёт");
  for (const [now, text] of [
    ["started", "ищем"],
    ["found", "найдена"],
    ["downloading", "скачивается"],
    ["installing", "устанавливается"],
    ["installed", "установлена"],
  ] as const) {
    await stage("Valve.Steam", now);
    expect(body()).toContain(`Valve.Steam · ${text}`);
  }
  await stage("OBSProject.OBSStudio", "failed");
  expect(body()).toContain("OBSProject.OBSStudio · не установилась");
  expect(body()).toContain("2 из 2");
  expect(isOff(button("Другой бэкап"))).toBe(true);
  expect(isOff(button("Восстановить"))).toBe(true);
  expect(body()).toContain("Дождитесь конца установки программ");
  expect(body()).not.toContain("Пока ничего не изменено");
  await press("Другой бэкап");
  expect(body()).toContain("Что вернуть");
});

test("«Stop» asks and stops the job", async () => {
  const { sent } = await openPlan(withPrograms());
  await install();
  await press("Остановить");
  expect(body()).toContain("Остановить установку? Уже установленные программы останутся");
  expect(sent("cancel_job")).toEqual([]);
  await press("Остановить");
  expect(sent("cancel_job")).toEqual([{ job: INSTALLING }]);
  expect(body()).toContain("Останавливаем…");
  await installed({
    outcome: "cancelled",
    programs: [good, { ...failed, result: "not_tried", code: null, message: null }],
    installed: 1,
  });
  expect(body()).toContain("Установка остановлена. Установлено: 1 из 2.");
  await press("Не установлено: 1");
  expect(body()).toContain("OBSProject.OBSStudio · до неё не дошла очередь");
  expect(isOff(button("Другой бэкап"))).toBe(false);
});

test("after it there is a new plan, and what the user has cleared stays cleared", async () => {
  let made = withPrograms();
  const { asked, count } = await openPlan(() => made);
  expand();
  fireEvent.click(box("elden"));
  await pause();
  const before = count("restore_plan");
  await install();
  made = withPrograms({}, [elden, finding("shots"), finding("scenes")]);
  await installed({ programs: [good, failed] });
  expect(count("restore_plan")).toBe(before + 1);
  expect(asked().excluded).toEqual(["elden"]);
  expect(checked("elden")).toBe("false");
  expect(checked("shots")).toBe("true");
  const text =
    "Программы установлены: 1 из 2. Теперь есть куда вернуть ещё 2 находки";
  expect(screen.getAllByRole("status").map((it) => it.textContent)).toContain(text);
  await press("Не установлено: 1");
  expect(body()).toContain("OBSProject.OBSStudio · не установилась · No network · 0x8A150034");
  // Only the one that is not there is offered again.
  expect(body()).toContain("отмечено: 1");
});

test("a group that was cleared stays cleared together with what gets a place later", async () => {
  let made = withPrograms();
  const { asked } = await openPlan(() => made);
  fireEvent.click(box("game_save"));
  made = withPrograms({}, [elden, finding("shots"), finding("scenes")]);
  await install();
  // The plan of the last choice comes before the installation: Rust installs what it has.
  await pause();
  await installed({ programs: [good, failed] });
  expect(asked().excluded).toEqual(["elden", "scenes", "shots"]);
  expect(checked("game_save")).toBe("false");
});

test("the installation could not start, or has crashed", async () => {
  let answer: () => unknown = refuse("winget_list_failed");
  await openPlan(withPrograms(), { restore_install_programs: () => answer() });
  await install();
  expect(screen.getByRole("alert").textContent).toContain("winget не сообщил");
  answer = () => INSTALLING;
  await install();
  expect(screen.queryByRole("alert")).toBeNull();
  await endJob("restore_programs", "error", "internal");
  expect(screen.queryByRole("alert")).not.toBeNull();
  expect(isOff(button("Восстановить"))).toBe(false);
});

describe("«Nothing has been changed yet» never comes back after a start", () => {
  const unchanged = "Пока ничего не изменено.";

  test("stopped before any program was ready", async () => {
    await openPlan(withPrograms());
    await install();
    await installed({
      outcome: "cancelled",
      programs: [{ ...failed, result: "cancelled", code: null, message: null }],
    });
    expect(body()).toContain("Установлено: 0 из 1");
    expect(body()).not.toContain(unchanged);
  });

  test("a crash without a result", async () => {
    await openPlan(withPrograms());
    await install();
    await endJob("restore_programs", "error", "scan_internal");
    expect(body()).not.toContain(unchanged);
  });

  test("but a refusal has started nothing", async () => {
    await openPlan(withPrograms(), { restore_install_programs: refuse("busy") });
    await install();
    expect(body()).toContain(unchanged);
  });
});

test("it could not go on", async () => {
  await openPlan(withPrograms());
  await install();
  await installed({ outcome: "failed", error: cmdError("winget_missing"), programs: [failed] });
  expect(body()).toContain("Установка не завершена. Установлено: 0 из 1.");
  expect(screen.getByRole("alert").textContent).toContain("нет winget");
});

describe("without winget", () => {
  test.each([
    ["missing", "Программы придётся установить вручную: на компьютере нет winget"],
    ["outdated", "winget устарел."],
  ] as const)("%s", async (winget, text) => {
    await openPlan(withPrograms({ winget }));
    expect(body()).toContain(text);
    expect(screen.queryByRole("button", { name: "Установить программы" })).toBeNull();
    await press("Список программ: 3");
    expect(body()).toContain("OBSProject.OBSStudio");
    expect(body()).toContain("7zip.7zip · уже установлена");
  });
});

test("damaged lists", async () => {
  await openPlan(withPrograms({ packages: [], damaged: true, manual_damaged: true, winget: null }));
  expect(body()).toContain("Список программ в бэкапе повреждён.");
  expect(body()).toContain("Список программ, которых нет в winget, повреждён");
  expect(screen.queryByRole("button", { name: "Выбрать…" })).toBeNull();
});

test("everything is there already", async () => {
  await openPlan(withPrograms({ packages: [{ id: "a", installed: true }] }, [elden]));
  expect(body()).toContain("Все программы из бэкапа, которые есть в winget, уже установлены.");
});

describe("a reloaded page", () => {
  const nothing: RestoreStateDto = {
    opening: null,
    backup: null,
    options: null,
    installing: null,
    installed: null,
    install_started: false,
  };
  const reload = async (state: Partial<RestoreStateDto>, made: unknown = withPrograms()) => {
    const calls = backend({ ...restoring(made), get_restore_state: { ...nothing, ...state } });
    render(<App />);
    await settled();
    return (command: string) => calls.filter(([it]) => it === command).map(([, args]) => args);
  };
  const chosen = {
    excluded: ["elden"],
    strategy: "rename" as const,
    strategies: [],
    folders: [],
    to_desktop: [{ id: "shots", name: "Shots" }],
  };

  test("while a backup is being opened", async () => {
    await reload({ opening: { job: OPENING, path: AGE } });
    expect(body()).toContain("Расшифровываем…");
    expect(screen.getAllByRole<HTMLInputElement>("radio")[1]?.checked).toBe(true);
    await endJob("restore_open", "error", "restore_bad_passphrase");
    expect(screen.getByRole("alert").textContent).toContain("Пароль не подошёл.");
  });

  test("while it is opened: then comes the plan", async () => {
    await reload({ opening: { job: OPENING, path: AGE } });
    await opened();
    expect(body()).toContain("Файлы и настройки");
  });

  test("with a plan: the options stay, also those that Rust does not have", async () => {
    useRestoreStore.setState({
      extras: { programs: { "Valve.Steam": false }, wifi: false, drivers: true },
      extrasOf: OPENED.backup_id,
    });
    const sent = await reload({ backup: OPENED, options: chosen });
    expect(options(sent("restore_plan")[0])).toEqual(chosen);
    expand();
    expect(checked("elden")).toBe("false");
    expect(body()).toContain("отмечено: 1");
    expect(useRestoreStore.getState().extras).toMatchObject({ wifi: false, drivers: true });
  });

  test("while programs are being installed, and after it", async () => {
    const sent = await reload({
      backup: OPENED,
      options: chosen,
      installing: {
        job: INSTALLING,
        programs: [
          { id: "Valve.Steam", stage: "installed" },
          { id: "OBSProject.OBSStudio", stage: "downloading" },
        ],
      },
    });
    expect(body()).toContain("OBSProject.OBSStudio · скачивается");
    expect(body()).toContain("1 из 2");
    expect(button("Остановить")).toBeTruthy();
    // Rust makes no plan during it.
    expect(sent("restore_plan")).toEqual([]);
    await installed({ programs: [good, failed] });
    expect(sent("restore_plan")).toHaveLength(1);
    expect(body()).toContain("Программы установлены: 1 из 2.");
  });

  test.each([
    ["after an installation without a result", true],
    ["without any installation", false],
  ])("%s", async (_, install_started) => {
    await reload({ backup: OPENED, install_started });
    expect(body().includes("Пока ничего не изменено.")).toBe(!install_started);
  });

  test("without a restore the start screen opens", async () => {
    await reload({});
    // Rust answers with an empty state if there is nothing to show.
    expect(useRestoreStore.getState().backup).toBeUndefined();
    act(() => {
      useAppStore.getState().go("welcome");
    });
    expect(body()).toContain("Начать сканирование");
  });
});
