import { fireEvent, screen } from "@testing-library/react";
import { beforeEach, describe, expect, test } from "vitest";

import type { ManifestInfoDto, ManifestOutcome } from "../../bindings";
import { applyLanguage } from "../../i18n";
import { config, end, JOB, refuse, settings, settled, tellManifest } from "../../test-backend";
import { alerts, button, focused, missing, open, press, section, statuses } from "./test-helpers";

const plain = (text: string | null | undefined) => (text ?? "").replace(/\s+/g, " ").trim();
const info = (more: Partial<ManifestInfoDto>): ManifestInfoDto => ({
  games: 19342,
  checked_at: null,
  embedded_date: null,
  ...more,
});
const count = (calls: [string, unknown][], name: string) =>
  calls.filter(([it]) => it === name).length;

beforeEach(() => {
  applyLanguage("ru");
});

describe("the database", () => {
  test.each([
    [
      info({ checked_at: "2026-12-20T09:00:00Z" }),
      "База сохранений: 19 342 игры, проверена 20 декабря 2026 г.",
    ],
    [
      info({ games: 5, embedded_date: "2026-12-01" }),
      "Встроенная база от 1 декабря 2026 г., 5 игр",
    ],
    [info({ games: 21 }), "База сохранений: 21 игра"],
  ])("%o", async (answer, text) => {
    await open("games", {}, { get_manifest_info: answer });
    expect(plain(section("База сохранений игр").textContent)).toContain(text);
  });

  test("one that cannot be read can still be updated", async () => {
    await open("games", {}, { get_manifest_info: refuse("manifest_unreadable") });
    expect(alerts()).toHaveLength(1);
    expect(button("Обновить").disabled).toBe(false);
  });
});

describe("an update", () => {
  test.each<[ManifestOutcome, string[]]>([
    [{ kind: "updated", games: 19400 }, ["Обновлено, игр: 19 400"]],
    [{ kind: "not_modified" }, ["База уже свежая"]],
    [
      { kind: "failed", reason: "connect" },
      ["Не удалось обновить: нет связи с сервером. Работает прежняя база"],
    ],
    [
      { kind: "failed", reason: "HTTP 500" },
      ["Не удалось обновить: HTTP 500. Работает прежняя база"],
    ],
    [{ kind: "cancelled" }, []],
  ])("%o", async (outcome, said) => {
    const { calls } = await open("games", {}, { update_manifest: JOB });
    press("Обновить");
    await settled();
    expect(statuses()).toEqual(["Обновляем…"]);
    const before = count(calls, "get_manifest_info");
    await tellManifest(outcome);
    await end(outcome.kind === "failed" ? "error" : "ok", null, { kind: "manifest" });
    await settled();
    expect(statuses().map(plain)).toEqual(said);
    expect(missing("Обновить")).toBe(false);
    expect(count(calls, "get_manifest_info"), "read again").toBeGreaterThan(before);
  });

  test("is cancelled with the same button", async () => {
    const { calls } = await open("games", {}, { update_manifest: JOB });
    const update = button("Обновить");
    update.focus();
    fireEvent.click(update);
    await settled();
    expect(focused()).toBe(button("Отмена"));
    // The second click of a double one.
    fireEvent.click(button("Отмена"), { detail: 2 });
    expect(count(calls, "cancel_job")).toBe(0);
    press("Отмена");
    await settled();
    expect(calls.at(-1)).toEqual(["cancel_job", { job: JOB }]);
  });

  test("its end may come before the answer", async () => {
    let answer: (job: string) => void = () => undefined;
    await open("games", {}, { update_manifest: () => new Promise((resolve) => (answer = resolve)) });
    press("Обновить");
    await settled();
    await tellManifest({ kind: "not_modified" });
    await end("ok", null, { kind: "manifest" });
    answer(JOB);
    await settled();
    expect(statuses()).toEqual(["База уже свежая"]);
    expect(missing("Отмена")).toBe(true);
  });

  test("a refusal is shown", async () => {
    await open("games", {}, { update_manifest: refuse("busy") });
    press("Обновить");
    await settled();
    expect(alerts()).toEqual([expect.stringMatching(/^Сейчас выполняется другая операция/)]);
  });
});

test("«Update automatically» is saved at once", async () => {
  const { sent } = await open("games");
  const box = screen.getByRole<HTMLInputElement>("checkbox", { name: "Обновлять автоматически" });
  fireEvent.click(box);
  expect(box.checked).toBe(false);
  await settled();
  expect(box.checked).toBe(false);
  expect(sent()).toEqual([{ field: "manifest_auto_update", value: false }]);
  expect(statuses()).toEqual(["Сохранено"]);
});

test.each([
  [168, "Перед сканом, не чаще раза в неделю."],
  [72, "Перед сканом, не чаще раза в 3 дня."],
  [5, "Перед сканом, не чаще раза в 5 часов."],
  [0, "Перед каждым сканом."],
])("every %i hours", async (hours, text) => {
  const all = config();
  const games = { ...all.games, update_interval_hours: hours };
  await open("games", settings({ config: { ...all, games } }));
  expect(plain(screen.getByRole("tabpanel").textContent)).toContain(text);
});
