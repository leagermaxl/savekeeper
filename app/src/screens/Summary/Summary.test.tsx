import { act, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, test } from "vitest";

import { App } from "../../App";
import type { BackupResultDto, CmdError } from "../../bindings";
import { applyLanguage } from "../../i18n";
import { useAppStore } from "../../store/app";
import { useBackupStore } from "../../store/backup";
import { backend, changeJournal, cmdError, settled } from "../../test-backend";
import { DEFAULT_SETUP } from "../Backup/choice";
import { button, DRIVES, estimate, focused, missing, page, plain, press, radio } from "../Backup/test-helpers";
import { BACKUP, finish } from "../BackupProgress/test-helpers";

const title = () => screen.getByRole("heading", { level: 1 }).textContent;
const items = (name: string) =>
  within(screen.getByRole("region", { name }))
    .getAllByRole("listitem")
    .map((it) => plain(it.textContent));

/** The summary of a backup that ended so. */
async function summary(more: Partial<BackupResultDto>, choice = DEFAULT_SETUP) {
  const calls = backend({ list_drives: DRIVES, estimate_backup: estimate() });
  render(<App />);
  await settled();
  act(() => {
    useBackupStore.getState().begin(BACKUP, { verify: true, encrypt: false }, choice);
  });
  await finish(more);
  await settled();
  return calls;
}

const failure = (code: string, args: CmdError["args"] = {}): CmdError => ({ ...cmdError(code), args });

beforeEach(() => {
  applyLanguage("ru");
});

/** The table of SPEC-11 §4.14. */
test.each<[Partial<BackupResultDto>, string, string]>([
  [
    { outcome: "failed", error: failure("backup_drive_gone") },
    "Бэкап не завершён",
    "The backup was not completed",
  ],
  [{ outcome: "cancelled" }, "Бэкап остановлен", "The backup was stopped"],
  [
    { outcome: "not_encrypted", error: failure("backup_not_encrypted", { error: "x" }) },
    "Бэкап записан, но не зашифрован",
    "The backup is written but not encrypted",
  ],
  [
    { outcome: "not_renamed", error: failure("backup_not_renamed", { error: "x" }) },
    "Бэкап записан, но остался под временным именем",
    "The backup is written but still has a temporary name",
  ],
  [
    { outcome: "verify_failed", verified: false },
    "Проверка не пройдена: на этот бэкап нельзя полагаться",
    "Verification failed: don't rely on this backup",
  ],
  [
    { outcome: "with_issues", verified: false },
    "Бэкап готов, но сохранено не всё",
    "The backup is ready, but not everything was saved",
  ],
  [{ verified: false }, "Бэкап готов, но не проверен", "The backup is ready but not verified"],
  [{}, "Бэкап готов и проверен", "The backup is ready and verified"],
])("the verdict of %j", async (more, ru, en) => {
  await summary(more);
  expect(title()).toBe(ru);
  expect(focused()).toBe(screen.getByRole("heading", { level: 1 }));
  const outcome = more.outcome ?? "complete";
  expect(missing("Повторить")).toBe(!["failed", "cancelled", "verify_failed"].includes(outcome));
  expect(page().includes("До переустановки")).toBe(["complete", "with_issues"].includes(outcome));
  expect(page()).not.toMatch(/форматировать/);
  act(() => {
    applyLanguage("en");
  });
  expect(title()).toBe(en);
});

describe("what it says", () => {
  test("a complete backup and its buttons", async () => {
    const calls = await summary({});
    expect(page()).toContain("412 находок · 5,8 ГБ · проверен");
    expect(page()).not.toContain("зашифрован ");
    await press("Открыть папку");
    await press("Открыть отчёт");
    expect(calls.filter(([name]) => name === "open_path").map(([, args]) => args)).toEqual([
      { target: { kind: "backup_output", job: BACKUP } },
      { target: { kind: "report", job: BACKUP } },
    ]);
    expect(items("До переустановки")).toHaveLength(3);
  });

  test("an archive has no report to open", async () => {
    await summary({ encrypted: true, has_report: false, drivers_missing: true });
    expect(missing("Открыть отчёт")).toBe(true);
    expect(page()).toContain("проверен · зашифрован");
    const list = items("До переустановки");
    expect(list[0]).toBe(
      "Бэкап зашифрован. Убедитесь, что пароль сохранён не только на этом компьютере.",
    );
    expect(list.some((it) => it.startsWith("Скачайте драйвер"))).toBe(true);
  });

  test("a copy without encryption", async () => {
    const copy = "E:\\a.zip.partial";
    const calls = await summary({ encrypted: true, path: "E:\\a.zip.age", unencrypted_copy: copy });
    expect(screen.getByRole("alert").textContent).toBe(
      `Незашифрованная копия осталась на диске: ${copy}.`,
    );
    expect(page()).not.toContain("· зашифрован");
    await press(`Открыть папку: ${copy}`);
    expect(calls.at(-1)?.[1]).toEqual({
      target: { kind: "backup_leftover", job: BACKUP, path: copy },
    });
  });

  test("temporary files that are left", async () => {
    await summary({ outcome: "cancelled", path: null, leftovers: ["E:\\a.tmp"] });
    expect(page()).toContain("могут быть пароли Wi-Fi");
    expect(button("Открыть папку: E:\\a.tmp")).toBeTruthy();
    expect(missing("Открыть папку")).toBe(true);
  });

  test("why it has failed", async () => {
    const required = String(5 * 1024 ** 3);
    await summary({ outcome: "failed", error: failure("backup_disk_full", { required }) });
    expect(page()).toContain("нужно примерно 5 ГБ свободного места");
    expect(page()).not.toContain("находок");
  });

  test("what is not saved", async () => {
    await summary({
      outcome: "with_issues",
      not_saved: [
        { finding: "a", title: "Google Chrome", code: "locked", files: 3, maybe_folders: false },
        { finding: "b", title: "Драйверы", code: "elevation_denied", files: 0, maybe_folders: false },
        { finding: "c", title: "Steam", code: "access_denied", files: 2, maybe_folders: true },
        { finding: null, title: "", code: "io", files: 0, maybe_folders: false },
      ],
      not_saved_total: 12,
    });
    expect(items("Не сохранено: 12")).toEqual([
      "Google Chromeзанято другой программой · файлов: 3",
      "Драйверыне выданы права администратора",
      "Steamнет доступа · файлов и папок: 2",
      "Весь бэкапошибка чтения или записи",
    ]);
    expect(page()).toContain("и ещё 8");
    expect(page()).not.toContain("внутри архива");
    expect(button("Открыть отчёт: и ещё 8")).toBeTruthy();
  });

  test("the rest of a long list is inside the archive", async () => {
    const row = { finding: "a", title: "A", code: "io" as const, files: 1, maybe_folders: true };
    await summary({
      outcome: "with_issues",
      has_report: false,
      archive: true,
      not_saved: [row],
      not_saved_total: 101,
    });
    expect(page()).toContain("и ещё 100");
    expect(page()).toContain("Полный список — в файле report.html внутри архива.");
  });

  test.each(["not_renamed", "not_encrypted"] as const)("losses of %s", async (outcome) => {
    await summary({
      outcome,
      error: failure(`backup_${outcome}`, { error: "x" }),
      verified: false,
      not_saved: [
        { finding: "a", title: "Google Chrome", code: "locked", files: 3, maybe_folders: false },
      ],
      not_saved_total: 1,
    });
    expect(items("Не сохранено: 1")).toHaveLength(1);
    expect(page()).toContain("412 находок · 5,8 ГБ");
    expect(page()).not.toMatch(/проверен|Бэкап готов/);
  });

  test("warnings lead to the Journal and back", async () => {
    await summary({ outcome: "with_issues" });
    expect(page()).not.toContain("Предупреждения бэкапа");
    await changeJournal({ scan_attention: 0, backup_attention: 2 });
    button("Предупреждения бэкапа: 2").focus();
    await press("Предупреждения бэкапа: 2");
    expect(useAppStore.getState().screen).toBe("journal");
    await press("Назад");
    expect(title()).toBe("Бэкап готов, но сохранено не всё");
    expect(focused()).toBe(button("Предупреждения бэкапа: 2"));
  });
});

describe("the way out", () => {
  const choice = {
    ...DEFAULT_SETUP,
    target: { kind: "folder" as const, path: "F:\\copies" },
    folder: "F:\\copies",
    encrypt: true,
    name: "mine",
  };

  test("«Try again» brings the choice back, but not the password", async () => {
    await summary({ outcome: "failed", error: failure("backup_drive_gone") }, choice);
    await press("Повторить");
    expect(useAppStore.getState().screen).toBe("backup-setup");
    expect(radio(/F:\\copies/).checked).toBe(true);
    expect(button("Имя и формат: mine, ZIP")).toBeTruthy();
    expect(screen.getByLabelText<HTMLInputElement>("Пароль").value).toBe("");
    expect(useBackupStore.getState()).toMatchObject({ backup: undefined, choice: undefined });
  });

  test("otherwise everything is forgotten", async () => {
    await summary({}, choice);
    await press("К результатам");
    expect(useAppStore.getState().screen).toBe("results");
    expect(useBackupStore.getState()).toMatchObject({ backup: undefined, choice: undefined });
    expect(sessionStorage.getItem("backup")).not.toContain(BACKUP);
  });
});

/** The taskbar icon is red until the user leaves the screen (SPEC-11 §4.18). */
test.each<[Partial<BackupResultDto>, number]>([
  [{ outcome: "failed", error: failure("backup_drive_gone") }, 1],
  [{}, 0],
])("after %j the taskbar forgets %d errors", async (more, times) => {
  const calls = await summary(more);
  const forgotten = () => calls.filter(([name]) => name === "clear_taskbar_error").length;
  expect(forgotten()).toBe(0);
  await press("К результатам");
  expect(forgotten()).toBe(times);
});
