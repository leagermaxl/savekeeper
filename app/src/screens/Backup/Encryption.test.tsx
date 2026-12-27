import { act, fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";

import { queryClient } from "../../api/queries";
import { useAppStore } from "../../store/app";
import { useBackupStore } from "../../store/backup";
import { refuse, settled } from "../../test-backend";
import {
  about,
  alerts,
  box,
  button,
  choose,
  focused,
  missing,
  open,
  page,
  press,
  START,
  type,
} from "./test-helpers";

const PASSWORD = "Kv7rTpw9xQz";
const field = (name: string) => screen.getByLabelText<HTMLInputElement>(name);
const leave = async (name: string) => {
  fireEvent.blur(field(name));
  await settled();
};

test("sensitive findings switch it on, with everything to know about it", async () => {
  await open({}, 3);
  const on = box(/^Зашифровать паролем\s*· выбрано чувствительных находок: 3$/);
  expect(on.checked).toBe(true);
  expect(page()).toContain("Без этого пароля бэкап не открыть.");
  expect(page()).toContain("Сохраните его не на этом компьютере");
  expect(page()).toContain("будет временная незашифрованная копия");
  fireEvent.click(on);
  expect(about(on)).toMatch(/^Среди выбранного есть пароли или ключи/);
  expect(page()).not.toContain("временная незашифрованная копия");
});

test("without them it is off and recommends nothing", async () => {
  await open();
  expect(box(/^Зашифровать паролем$/).checked).toBe(false);
  expect(page()).not.toContain("пароли или ключи");
});

test("mistakes are shown after leaving the field, not while typing", async () => {
  await open({}, 1);
  await leave("Пароль");
  expect(alerts()).toEqual([]);

  await type("Пароль", "short");
  expect(alerts()).toEqual([]);
  await leave("Пароль");
  expect(alerts()).toEqual(["Не меньше 8 символов"]);
  expect(field("Пароль").getAttribute("aria-invalid")).toBe("true");
  expect(about(field("Пароль"))).toBe("Не меньше 8 символов сила: слабый");

  await type("Пароль", PASSWORD);
  expect(alerts()).toEqual([]);
  await type("Повтор", "another one");
  await leave("Повтор");
  expect(alerts()).toEqual(["Пароли не совпадают"]);
  expect(about(field("Повтор"))).toBe("Пароли не совпадают");
  await type("Повтор", PASSWORD);
  await leave("Повтор");
  expect(alerts()).toEqual([]);
  expect(about(field("Пароль"))).toBe("сила: хороший");
});

test("another window does not count as leaving", async () => {
  await open({}, 1);
  await type("Пароль", "short");
  field("Пароль").focus();
  await leave("Пароль");
  expect(alerts()).toEqual([]);
});

test("start takes the focus to the first wrong field", async () => {
  await open({}, 1);
  await choose(/^E:/);
  expect(button(START).getAttribute("aria-disabled")).toBe("false");
  await press(START);
  expect(focused()).toBe(field("Пароль"));
  await type("Пароль", PASSWORD);
  await press(START);
  expect(focused()).toBe(field("Повтор"));
  expect(alerts()).toEqual(["Пароли не совпадают"]);
  await type("Повтор", PASSWORD);
  expect(alerts()).toEqual([]);
});

test("a folder cannot be encrypted; the way back switches it on again", async () => {
  await open({}, 2);
  await type("Пароль", PASSWORD);
  await press(/^Имя и формат/);
  await choose(/^Папка$/);
  const on = box(/^Зашифровать/);
  expect([on.checked, on.disabled]).toEqual([false, true]);
  expect(about(on)).toMatch(/^Шифрование доступно только для ZIP/);
  fireEvent.click(button("Вернуть ZIP и шифрование"));
  await act(() => new Promise((resolve) => requestAnimationFrame(resolve)));
  await settled();
  expect([on.checked, on.disabled]).toEqual([true, false]);
  expect(focused()).toBe(on);
  expect(field("Пароль").value).toBe("");
});

test("the way back is only offered for sensitive findings", async () => {
  await open();
  await press(/^Имя и формат/);
  await choose(/^Папка$/);
  expect(page()).toContain("Шифрование доступно только для ZIP");
  expect(missing("Вернуть ZIP и шифрование")).toBe(true);
});

/** SPEC-11 §4.8. */
test("the password is nowhere but in its fields, and gone with the screen", async () => {
  const logs = (["log", "info", "warn", "error", "debug"] as const).map((name) =>
    vi.spyOn(console, name),
  );
  const { calls } = await open({ start_backup: refuse("busy") }, 1);
  await choose(/^E:/);
  await type("Пароль", PASSWORD);
  await type("Повтор", PASSWORD);
  await press(START);
  // Only the command has it, and after a refusal it must be typed again.
  const started = calls.findIndex(([name]) => name === "start_backup");
  expect(calls.splice(started, 1)[0]?.[1]).toMatchObject({ passphrase: PASSWORD });
  expect([field("Пароль").value, field("Повтор").value]).toEqual(["", ""]);
  expect(alerts()).toHaveLength(1);
  const cache = [
    ...queryClient.getQueryCache().getAll(),
    ...queryClient.getMutationCache().getAll(),
  ].map((it) => [it.options, it.state]);
  const kept = JSON.stringify([
    calls,
    cache,
    useAppStore.getState(),
    useBackupStore.getState(),
    Object.entries(sessionStorage),
    Object.entries(localStorage),
    logs.map((log) => log.mock.calls),
  ]);
  expect(kept).toContain("estimate_backup");
  expect(kept).not.toContain(PASSWORD);

  await type("Пароль", PASSWORD);
  await press("Назад");
  act(() => {
    useAppStore.getState().go("backup-setup");
  });
  await settled();
  expect(field("Пароль").value).toBe("");
  expect(field("Повтор").value).toBe("");
  vi.restoreAllMocks();
});
