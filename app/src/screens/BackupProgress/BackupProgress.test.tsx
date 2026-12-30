import { act, cleanup, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, test, vi } from "vitest";

import { App } from "../../App";
import { events, type Event } from "../../bindings";
import { applyLanguage } from "../../i18n";
import { useAppStore } from "../../store/app";
import { useBackupStore } from "../../store/backup";
import { backend, end, refuse, settled, type Answers } from "../../test-backend";
import { DEFAULT_SETUP } from "../Backup/choice";
import { button, focused, missing, plain, press } from "../Backup/test-helpers";
import { BACKUP, complete, finish, lock, phase, written } from "./test-helpers";

const MB = 1024 ** 2;
const place = () => useAppStore.getState().screen;
const spoken = () => plain(screen.getByRole("status").textContent);
const steps = () =>
  within(screen.getAllByRole("list")[0] as HTMLElement)
    .getAllByRole("listitem")
    .map((it) => plain(it.textContent));
const title = () => screen.getByRole("heading", { level: 1 }).textContent;

/** The screen of a backup that has just started. */
async function start(answers: Answers = {}, plan = { verify: true, encrypt: false }) {
  const calls = backend(answers);
  render(<App />);
  await settled();
  act(() => {
    useBackupStore.getState().begin(BACKUP, plan, DEFAULT_SETUP);
  });
  await settled();
  return calls;
}

beforeEach(() => {
  applyLanguage("ru");
});

describe("stages", () => {
  test("the numbers of the files, but not of the system data", async () => {
    await start();
    await phase("exports");
    await written(1, 100, "drivers");
    expect(steps()).toEqual(["Системные данные и реестридётdrivers", "Файлыждёт", "Проверкаждёт"]);
    await phase("files");
    await written(50 * MB, 100 * MB, "{HOME}\\save.dat");
    expect(steps()[1]).toBe("Файлыидёт50 МБ из 100 МБ{HOME}\\save.dat");
    expect(screen.getByRole("progressbar", { name: "Файлы" }).ariaValueNow).toBe(String(50 * MB));
    expect(spoken()).toBe("Файлы");
  });

  test("speed and time only after three seconds of the stage", async () => {
    let now = 1000;
    const clock = vi.spyOn(performance, "now").mockImplementation(() => now);
    await start();
    await phase("files");
    await written(0, 1000 * MB);
    now += 2000;
    await written(100 * MB, 1000 * MB);
    expect(steps()[1]).not.toContain("/с");
    now += 2000;
    await written(200 * MB, 1000 * MB);
    expect(steps()[1]).toContain("200 МБ из 1 000 МБ · 50 МБ/с · осталось около 20 с");
    await phase("verify");
    await written(100 * MB, 1000 * MB);
    expect(steps()[2]).not.toContain("/с");
    clock.mockRestore();
  });

  test("the check of the encrypted file belongs to the encryption", async () => {
    await start({}, { verify: true, encrypt: true });
    await phase("files");
    await phase("encrypt");
    await written(1, 2, "a.zip.age");
    expect(steps().at(-1)).toContain("a.zip.age");
    await phase("check_encrypted");
    expect(steps().at(-1)).toContain("Проверяем зашифрованный файл");
  });
});

describe("cancel", () => {
  test("asks first, then waits for the end", async () => {
    const calls = await start({}, { verify: true, encrypt: false });
    await phase("files");
    await press("Отмена");
    expect(screen.getByRole("group").textContent).toContain(
      "Остановить бэкап? Уже записанное будет удалено.",
    );
    expect(focused()).toBe(button("Продолжить бэкап"));
    await press("Продолжить бэкап");
    expect(focused()).toBe(button("Отмена"));
    expect(calls.some(([name]) => name === "cancel_job")).toBe(false);
    await press("Отмена");
    await press("Остановить");
    expect(calls.at(-1)).toEqual(["cancel_job", { job: BACKUP }]);
    expect(focused()?.textContent).toBe("Останавливаем…");
    await finish({ outcome: "cancelled", path: null });
    expect(place()).toBe("summary");
    expect(title()).toBe("Бэкап остановлен");
  });

  test("the last steps cannot be stopped", async () => {
    await start();
    await phase("files");
    button("Отмена").focus();
    await phase("finish");
    expect(missing("Отмена")).toBe(true);
    expect(focused()?.textContent).toBe("Завершаем…");
    expect(spoken()).toBe("Завершаем…");
  });
});

describe("locked files", () => {
  const apps = [
    { name: "Google Chrome", files: ["{HOME}\\a", "{HOME}\\b", "{HOME}\\c"] },
    { name: null, files: ["{HOME}\\d"] },
  ];
  const QUESTION = "Остались занятые файлы: 4. Бэкап ждёт вашего ответа.";
  const panel = () => within(screen.getByRole("region", { name: QUESTION }));

  test("by program, with the paths of the unknown one", async () => {
    await start();
    await phase("files");
    await lock(apps);
    expect(focused()).toBe(screen.getByRole("heading", { level: 2 }));
    expect(spoken()).toBe(QUESTION);
    const rows = panel().getAllByRole("listitem");
    expect(rows.map((it) => plain(it.textContent))).toEqual([
      "Закройте Google Chrome3 файла",
      "Программа не определена1 файлПоказать файлы",
    ]);
    await press("Показать файлы");
    expect(rows[1]?.textContent).toContain("{HOME}\\d");
    expect(steps()[1]).toBe("Файлыждёт");
  });

  test("a file of two programs is counted once", async () => {
    await start();
    await lock([
      { name: "A", files: ["{HOME}\\a"] },
      { name: "B", files: ["{HOME}\\a"] },
    ]);
    expect(screen.getByRole("heading", { level: 2 }).textContent).toContain("файлы: 1.");
  });

  test("a retry says what was saved and what is left", async () => {
    const calls = await start({ retry_locked: null });
    await phase("files");
    await lock(apps);
    button("Повторить").focus();
    await press("Повторить");
    expect(calls.at(-1)).toEqual(["retry_locked", { job: BACKUP }]);
    expect(button("Повторить").getAttribute("aria-disabled")).toBe("true");
    await press("Завершить без них");
    expect(calls.at(-1)?.[0]).toBe("retry_locked");
    // The files are read once more: the panel stays.
    await phase("files");
    expect(button("Повторить")).toBe(focused());
    await lock([{ name: null, files: ["{HOME}\\d"] }], { saved: 2, failed: 1 });
    expect(spoken()).toBe(
      "Сохранено файлов: 2. Больше не заняты, но прочитать не удалось: 1. " +
        "Остались занятые файлы: 1. Бэкап ждёт вашего ответа.",
    );
    expect(button("Повторить").getAttribute("aria-disabled")).toBe("false");
    await press("Повторить");
    await phase("verify");
    expect(missing("Повторить")).toBe(true);
    expect(focused()).not.toBe(document.body);
  });

  test("an answer that was not taken can be given again", async () => {
    await start({ finalize_backup: refuse("not_waiting") });
    await lock(apps);
    await press("Завершить без них");
    expect(screen.getByRole("alert").textContent).toBe("Бэкап уже не ждёт ответа.");
    expect(button("Завершить без них").getAttribute("aria-disabled")).toBe("false");
  });
});

describe("events and the page", () => {
  test("everything may come before the answer of start_backup", async () => {
    backend();
    render(<App />);
    await settled();
    useBackupStore.setState({ starting: true });
    await phase("files");
    await finish();
    expect(place()).toBe("welcome");
    act(() => {
      useBackupStore.getState().begin(BACKUP, { verify: true, encrypt: false }, DEFAULT_SETUP);
    });
    expect(place()).toBe("summary");
    expect(title()).toBe("Бэкап готов и проверен");
    expect(useAppStore.getState().activeJob).toBeUndefined();
  });

  test("a crash without a result", async () => {
    await start();
    const error = { code: "scan_internal", message_key: "error.scan_internal", args: {} };
    await end("error", { ...error, journal_id: null }, { job: BACKUP, kind: "backup" });
    expect(title()).toBe("Бэкап не завершён");
    expect(document.body.textContent).toContain("Внутренняя ошибка программы.");
  });

  /** A new page has only what is in the storage. */
  async function reload(answers: Answers) {
    await phase("files");
    cleanup();
    const stored = sessionStorage.getItem("backup") ?? "";
    act(() => {
      useAppStore.setState(useAppStore.getInitialState(), true);
    });
    sessionStorage.setItem("backup", stored);
    await useBackupStore.persist.rehydrate();
    backend(answers);
    render(<App />);
    await settled();
  }

  test("a reloaded page finds the running backup and its question", async () => {
    await start();
    await reload({ get_backup_result: null, get_locked: [{ name: "OBS", files: ["{HOME}\\a"] }] });
    expect(place()).toBe("backup-progress");
    expect(steps()).toEqual(["Системные данные и реестрПропущен", "Файлыждёт", "Проверкаждёт"]);
    expect(document.body.textContent).toContain("Закройте OBS");
    await finish();
    expect(place()).toBe("summary");
  });

  /** Reloaded while `start_backup` was still checking the place: nobody has the id. */
  test("the events open a backup that this page has not started", async () => {
    backend({ finalize_backup: null });
    render(<App />);
    await settled();
    expect(place()).toBe("welcome");
    await lock([{ name: "OBS", files: ["{HOME}\\a"] }]);
    expect(place()).toBe("backup-progress");
    expect(document.body.textContent).toContain("Закройте OBS");
    await press("Завершить без них");
    await finish();
    expect(place()).toBe("summary");
    await press("К результатам");
    expect(place()).toBe("results");
  });

  /** Copying drivers out of the backup sends the same events (SPEC-13 §4.7). */
  test("the progress of a restore does not open the screen of a backup", async () => {
    backend();
    render(<App />);
    await settled();
    const progress: Event = {
      type: "backup_progress",
      bytes_done: 1,
      bytes_total: 2,
      files_done: 0,
      files_total: 1,
      current: null,
    };
    for (const event of [{ type: "backup_phase_started", phase: "files" } as const, progress]) {
      await act(() => events.skEvent.emit({ job: BACKUP, kind: "restore_programs", event }));
    }
    expect(place()).toBe("welcome");
    expect(useBackupStore.getState().backup).toBeUndefined();
  });

  test("the numbers go on in the middle of a stage", async () => {
    let now = 1000;
    await start();
    await reload({ get_backup_result: null, get_locked: null });
    const clock = vi.spyOn(performance, "now").mockImplementation(() => now);
    await written(100 * MB, 1000 * MB, "{HOME}\\a");
    expect(steps()[1]).toBe("Файлыидёт100 МБ из 1 000 МБ{HOME}\\a");
    now += 4000;
    await written(300 * MB, 1000 * MB);
    expect(steps()[1]).toContain("50 МБ/с");
    clock.mockRestore();
  });

  test("a reloaded page finds the result", async () => {
    await start();
    await reload({ get_backup_result: { ...complete, outcome: "with_issues" } });
    expect(title()).toBe("Бэкап готов, но сохранено не всё");
    expect(useAppStore.getState().activeJob).toBeUndefined();
  });
});
