import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";

import { App } from "../App";
import { applyLanguage } from "../i18n";
import { useToastStore } from "../store/toast";
import {
  askCloud,
  backend,
  end,
  question,
  refuse,
  send,
  settled,
  snapshot,
  type Answers,
} from "../test-backend";

beforeEach(() => {
  applyLanguage("ru");
  vi.spyOn(navigator, "language", "get").mockReturnValue("ru-RU");
  // jsdom has none.
  vi.stubGlobal("matchMedia", () => Object.assign(new EventTarget(), { matches: false }));
});

const dialog = () => screen.queryByRole("dialog");
const button = (name: string) => screen.getByRole("button", { name });
const words = () => (dialog()?.textContent ?? "").replace(/\s/g, " ");

/** A scan is running. */
async function scanning(answers: Answers = {}) {
  const calls = backend({
    get_scan_progress: snapshot(),
    answer_cloud_confirmation: null,
    ...answers,
  });
  render(<App />);
  await settled();
  const sent = () =>
    calls.filter(([name]) => name === "answer_cloud_confirmation").map(([, args]) => args);
  return { sent };
}

test("what goes where, with the focus on the safe answer", async () => {
  await scanning();
  expect(dialog()).toBeNull();
  await askCloud();
  await waitFor(() => {
    expect(document.activeElement).toBe(button("Не отправлять"));
  });
  for (const part of [
    "Отправить данные в облачный ИИ?",
    "(до 143)",
    "Anthropic · claude-haiku-4-5 · api.anthropic.com",
    "до 212 КБ, примерно $0,04",
  ]) {
    expect(words()).toContain(part);
  }
  expect(words()).not.toContain("начало текстовых файлов");
  fireEvent.click(button("Показать пример данных"));
  const sample = screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Пример данных" });
  expect(JSON.parse(sample.value)).toEqual(question().sample);
});

test.each([
  [null, "стоимость неизвестна"],
  [0.001, "меньше $0,01"],
  [1.5, "примерно $1,50"],
])("the price %s", async (est_cost_usd, shown) => {
  await scanning();
  await askCloud(question({ est_cost_usd, provider: "openai_compat" }));
  expect(words()).toContain(shown);
  expect(words()).toContain("Совместимый с OpenAI сервер");
});

test("the text of files is a warning", async () => {
  await scanning();
  await askCloud(question({ peek_count: 7 }));
  expect(words()).toContain("уйдёт начало текстовых файлов. Папок: 7.");
});

test("Esc is a refusal, a click outside is nothing", async () => {
  const { sent } = await scanning();
  await askCloud();
  // Radix listens for clicks a moment later.
  await settled();
  fireEvent.pointerDown(document.body);
  fireEvent.click(document.body);
  await settled();
  expect(dialog()).not.toBeNull();
  // Even with the checkbox: a refusal is for this scan only.
  fireEvent.click(screen.getByRole("checkbox", { name: "Больше не спрашивать" }));
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
  await settled();
  expect(dialog()).toBeNull();
  expect(sent()).toEqual([{ job: question().job, send: false, remember: false }]);
});

test("a consent, once and for all", async () => {
  const { sent } = await scanning();
  await askCloud();
  fireEvent.click(screen.getByRole("checkbox", { name: "Больше не спрашивать" }));
  fireEvent.click(button("Отправить"));
  await settled();
  expect(dialog()).toBeNull();
  expect(sent()).toEqual([{ job: question().job, send: true, remember: true }]);
});

test("a consent for one scan has no checkbox, also after the page was reloaded", async () => {
  const { sent } = await scanning({ get_cloud_confirmation: question({ can_remember: false }) });
  expect(dialog()).not.toBeNull();
  expect(screen.queryByRole("checkbox")).toBeNull();
  fireEvent.click(button("Отправить"));
  await settled();
  expect(sent()).toEqual([{ job: question().job, send: true, remember: false }]);
});

test.each([
  ["not_pending", false],
  ["config_read_only", true],
])("the answer fails with %s", async (code, told) => {
  await scanning({ answer_cloud_confirmation: refuse(code) });
  await askCloud();
  fireEvent.click(button("Отправить"));
  await settled();
  expect(dialog()).toBeNull();
  expect(useToastStore.getState().failure !== undefined).toBe(told);
});

test("after the answer the focus is where it was, or on the title", async () => {
  await scanning();
  const before = screen.getAllByRole("button")[0];
  before?.focus();
  await askCloud();
  await settled();
  expect(document.activeElement).toBe(button("Не отправлять"));
  fireEvent.click(button("Отправить"));
  await settled();
  expect(document.activeElement).toBe(before);

  await end("ok");
  await settled();
  expect(document.activeElement).not.toBe(document.body);
});

test("the focus goes to the title if its place is gone", async () => {
  await scanning();
  const place = document.body.appendChild(document.createElement("button"));
  place.focus();
  await askCloud();
  await settled();
  place.remove();
  fireEvent.click(button("Не отправлять"));
  await settled();
  expect(document.activeElement).toBe(screen.getByRole("heading", { level: 1 }));
});

test("the question is there again after the page was reloaded", async () => {
  await scanning({ get_cloud_confirmation: question() });
  expect(dialog()).not.toBeNull();
});

test("it goes away with the scan", async () => {
  await scanning();
  await askCloud();
  await send(snapshot({ state: { kind: "stopping" } }));
  expect(dialog()).toBeNull();
});

test("it goes away when the scan is over, whatever screen is open", async () => {
  await scanning();
  await askCloud();
  await end("cancelled");
  expect(dialog()).toBeNull();
  // An answer that was on its way.
  await askCloud();
  expect(dialog()).toBeNull();
});
