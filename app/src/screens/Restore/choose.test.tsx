import { act, fireEvent, screen } from "@testing-library/react";
import { beforeEach, describe, expect, test } from "vitest";

import { applyLanguage } from "../../i18n";
import { useAppStore } from "../../store/app";
import { useRestoreStore } from "../../store/restore";
import { drive, refuse, settled } from "../../test-backend";
import { AGE, endJob, FOUND, opened, OPENING, ZIP } from "./test-helpers";
import { body, button, comeBack, isOff, openChoice, press } from "./test-screen";

const radios = () => screen.getAllByRole<HTMLInputElement>("radio");
const chosen = () => radios().findIndex((it) => it.checked);
const field = () => screen.getByLabelText<HTMLInputElement>("Пароль бэкапа");
const alert = () => screen.getByRole("alert").textContent;
const choose = (index: number) => {
  fireEvent.click(radios()[index] as HTMLElement);
};
const type = (password: string) => {
  fireEvent.change(field(), { target: { value: password } });
};

beforeEach(() => {
  applyLanguage("ru");
  sessionStorage.clear();
});

test("the newest backup is chosen, an encrypted one shows only its day", async () => {
  await openChoice();
  expect(screen.queryByRole("radiogroup")).not.toBeNull();
  expect(radios()).toHaveLength(2);
  expect(chosen()).toBe(0);
  expect(body()).toMatch(/25 декабря 2026 г\.( в|,) 14:20 · DESKTOP-01/);
  expect(body()).toContain("4,1 ГБ");
  expect(body()).toContain("3 сентября 2026 г. · зашифрован");
  expect(document.activeElement?.textContent).toBe("Из какого бэкапа восстановить?");
});

test("nothing was found", async () => {
  await openChoice({ find_backups: [] });
  expect(body()).toContain(
    "Бэкапов не видно. Подключите диск с бэкапом или укажите файл",
  );
  expect(isOff(button("Открыть"))).toBe(true);
});

test("while the drives are read, a file can be picked already", async () => {
  let answer: (found: unknown) => void = () => undefined;
  const { count } = await openChoiceWith(() => new Promise((resolve) => (answer = resolve)));
  expect(body()).toContain("Ищем бэкапы…");
  fireEvent.click(button("Другой файл…"));
  await act(() => new Promise((resolve) => setTimeout(resolve, 20)));
  expect(radios()).toHaveLength(1);
  expect(isOff(button("Открыть"))).toBe(false);

  // Two looks never run together: the next one comes after this one.
  fireEvent.focus(window);
  fireEvent.click(button("Обновить"));
  expect(count("find_backups")).toBe(1);
  answer([]);
  await act(() => new Promise((resolve) => setTimeout(resolve, 20)));
  expect(count("find_backups")).toBe(2);
  answer(FOUND);
  await settled();
  expect(body()).not.toContain("Ищем бэкапы…");
  // What the user has picked is one of them.
  expect(radios()).toHaveLength(2);
  expect(chosen()).toBe(1);
});

/** `settled` waits for the search, so the screen opens without it. */
async function openChoiceWith(find_backups: () => Promise<unknown>) {
  const { render } = await import("@testing-library/react");
  const { App } = await import("../../App");
  const { backend } = await import("../../test-backend");
  const calls = backend({ find_backups, "plugin:dialog|open": AGE });
  render(<App />);
  act(() => {
    useAppStore.getState().go("restore");
  });
  await act(() => new Promise((resolve) => setTimeout(resolve, 20)));
  return { count: (command: string) => calls.filter(([it]) => it === command).length };
}

test("the list is read again when the user is back, and the choice stays", async () => {
  let found = FOUND.slice(1);
  const { count } = await openChoice({ find_backups: () => found });
  found = FOUND;
  await comeBack();
  expect(count("find_backups")).toBe(2);
  expect(radios()).toHaveLength(2);
  expect(chosen()).toBe(1);
});

test("the drive with the chosen backup is gone", async () => {
  let found = FOUND;
  await openChoice({ find_backups: () => found, list_drives: [drive("C")] });
  choose(1);
  type("secret");
  found = [];
  await comeBack();
  expect(body()).toContain("Диск E: отключён");
  expect(isOff(button("Открыть"))).toBe(true);
  found = FOUND;
  await comeBack();
  expect(chosen()).toBe(0);
  choose(1);
  expect(field().value).toBe("");
});

test("«Refresh» sees that the drive is gone, while the window has the focus", async () => {
  let found = FOUND;
  let drives = [drive("C"), drive("E")];
  await openChoice({ find_backups: () => found, list_drives: () => drives });
  found = [];
  drives = [drive("C")];
  await press("Обновить");
  expect(body()).toContain("Диск E: отключён");
  expect(body()).not.toContain("Бэкапа больше нет");
});

test("the backup is gone, but its drive is there", async () => {
  let found = FOUND;
  await openChoice({ find_backups: () => found, list_drives: [drive("C"), drive("E")] });
  found = FOUND.slice(1);
  await press("Обновить");
  expect(body()).toContain(`Бэкапа больше нет: ${ZIP}`);
  expect(chosen()).toBe(0);
});

test("a picked folder is a row of its own", async () => {
  const { sent } = await openChoice({ "plugin:dialog|open": "F:\\Old backup" });
  await press("Другая папка…");
  expect(radios()).toHaveLength(3);
  expect(chosen()).toBe(2);
  await press("Открыть");
  expect(sent("restore_open")).toEqual([{ path: "F:\\Old backup", passphrase: null }]);
});

describe("errors of opening", () => {
  test.each([
    ["restore_newer_backup", "Бэкап сделан более новой версией SaveKeeper. Обновите программу."],
    ["restore_not_a_backup", "Это не бэкап SaveKeeper."],
    ["restore_damaged", "Бэкап повреждён, открыть его нельзя."],
    [
      "restore_unsafe",
      "Бэкап изменён посторонней программой. Восстанавливать его небезопасно.",
    ],
  ])("%s", async (code, text) => {
    await openChoice();
    await press("Открыть");
    await endJob("restore_open", "error", code);
    expect(alert()).toContain(text);
    // Another one can be chosen at once, the error was not about it.
    choose(1);
    expect(screen.queryByRole("alert")).toBeNull();
  });

  test("a wrong password stays in the field, which has the focus", async () => {
    const { sent } = await openChoice();
    choose(1);
    type("wrong");
    fireEvent.keyDown(field(), { key: "Enter" });
    await settled();
    expect(sent("restore_open")).toEqual([{ path: AGE, passphrase: "wrong" }]);
    expect(body()).toContain("Расшифровываем…");
    await endJob("restore_open", "error", "restore_bad_passphrase");
    expect(alert()).toContain("Пароль не подошёл.");
    expect(field().value).toBe("wrong");
    expect(document.activeElement).toBe(field());
    expect(field().getAttribute("aria-invalid")).toBe("true");
  });

  test("without a password nothing is opened", async () => {
    const { count } = await openChoice();
    choose(1);
    await press("Открыть");
    expect(count("restore_open")).toBe(0);
    expect(document.activeElement).toBe(field());
    expect(alert()).toContain("Введите пароль бэкапа.");
  });

  test("the command itself refuses", async () => {
    await openChoice({ restore_open: refuse("busy") });
    await press("Открыть");
    expect(screen.queryByRole("alert")).not.toBeNull();
    expect(isOff(button("Открыть"))).toBe(false);
  });

  test("an encrypted file whose name does not tell", async () => {
    await openChoice();
    await press("Открыть");
    await endJob("restore_open", "error", "restore_passphrase_required");
    expect(field().value).toBe("");
  });
});

test("the password can be shown, and is kept nowhere", async () => {
  await openChoice();
  choose(1);
  type("my secret");
  expect(field().type).toBe("password");
  await press("Показать");
  expect(field().type).toBe("text");
  await press("Открыть");
  expect(JSON.stringify(useRestoreStore.getState())).not.toContain("my secret");
  for (const storage of [sessionStorage, localStorage]) {
    const values = Array.from({ length: storage.length }, (_, index) =>
      storage.getItem(storage.key(index) ?? ""),
    );
    expect(values.join()).not.toContain("my secret");
  }
  choose(0);
});

test("«Cancel» stops the opening", async () => {
  const { sent } = await openChoice();
  await press("Открыть");
  expect(radios().every((it) => it.disabled)).toBe(true);
  button("Отмена").focus();
  await press("Отмена");
  expect(sent("cancel_job")).toEqual([{ job: OPENING }]);
  await endJob("restore_open", "cancelled");
  expect(screen.queryByRole("alert")).toBeNull();
  expect(document.activeElement).toBe(button("Открыть"));
});

test("«Back» closes the backup that is being opened", async () => {
  const { count } = await openChoice();
  await press("Открыть");
  await press("Назад");
  expect(count("restore_close")).toBe(1);
  expect(useAppStore.getState()).toMatchObject({ screen: "welcome", activeJob: undefined });
  // Its events mean nothing any more.
  await opened();
  expect(useRestoreStore.getState().backup).toBeUndefined();
});

test("leaving before the answer closes once, and not the backup opened after it", async () => {
  const answers: ((job: string) => void)[] = [];
  const { calls } = await openChoice({
    restore_open: () => new Promise<string>((resolve) => answers.push(resolve)),
  });
  await press("Открыть");
  await press("Назад");
  act(() => {
    useAppStore.getState().go("restore");
  });
  await settled();
  await press("Открыть");
  answers[0]?.("first");
  await settled();
  answers[1]?.(OPENING);
  await settled();
  const order = calls.map(([it]) => it).filter((it) => /^restore_(open|close)$/.test(it));
  expect(order).toEqual(["restore_open", "restore_close", "restore_open"]);
  await opened();
  expect(body()).toContain("Что вернуть");
});

test("«Another backup» closes the open one and leads back to the list", async () => {
  const { count } = await openChoice();
  await press("Открыть");
  await opened();
  expect(document.activeElement?.textContent).toBe("Что вернуть");
  // The choices would be lost.
  fireEvent.keyDown(document.body, { key: "Escape" });
  await settled();
  expect(body()).toContain("Что вернуть");
  await press("Другой бэкап");
  expect(count("restore_close")).toBe(1);
  expect(radios()[0]?.closest("label")?.textContent).toContain(ZIP);
  expect(chosen()).toBe(0);
});
