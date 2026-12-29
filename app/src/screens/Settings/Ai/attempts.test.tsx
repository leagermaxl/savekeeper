/** An address that is still being asked when the user does something else. */
import { act, fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test } from "vitest";

import type { LlmServerDto, LocalLlmKind, SettingChange, SettingsDto } from "../../../bindings";
import { applyLanguage } from "../../../i18n";
import { cmdError, config, settings, settled, type Answers } from "../../../test-backend";
import { alerts, button, changed, focused, open, press } from "../test-helpers";

const LOCAL = "http://127.0.0.1:11434";
const STUDIO = "http://127.0.0.1:1234";
const FOREIGN = "http://192.168.1.5:11434";
const OTHER = "http://192.168.1.6:11434";
const AGAIN = "Перед следующей отправкой снова спросим разрешение";

const server = (endpoint: string, kind: LocalLlmKind = "ollama"): LlmServerDto => ({
  kind,
  endpoint,
  models: ["m"],
  is_local: endpoint.includes("127.0.0.1"),
  encrypted: false,
});

function at(endpoint: string, asks = true): SettingsDto {
  const all = config();
  const local = { ...all.llm.local, endpoint };
  const llm = { ...all.llm, mode: "local" as const, local, confirm_cloud_each_scan: asks };
  return settings({
    config: { ...all, llm },
    local_endpoint: { is_local: endpoint !== FOREIGN, encrypted: false },
  });
}

/** Lets the page work without waiting for the server. */
const pause = () => act(() => new Promise((resolve) => setTimeout(resolve, 20)));

async function begin(first = at(LOCAL), answers: Answers = {}) {
  const waiting: ((it: LlmServerDto | null) => void)[] = [];
  const opened = await open("ai", first, {
    find_llm_servers: [server(LOCAL), server(STUDIO, "openai_compat")],
    probe_llm_server: () =>
      new Promise((resolve) => {
        waiting.push(resolve);
      }),
    get_recommended_models: [],
    ...answers,
  });
  /** Answers the oldest question; `left` of them are still waiting then. */
  const answer = async (it: LlmServerDto | null, left = 0) => {
    expect(waiting).toHaveLength(left + 1);
    waiting.shift()?.(it);
    await settled();
  };
  const checks = () =>
    opened.calls.filter(([name]) => name === "llm_health_check").map(([, args]) => args);
  return { ...opened, answer, checks };
}

const select = () => screen.getByRole<HTMLSelectElement>("combobox", { name: "Сервер" });
const field = () => screen.getByLabelText("Адрес");
const pick = async (endpoint: string) => {
  fireEvent.change(select(), { target: { value: endpoint } });
  await pause();
};

function openField() {
  const other = [...select().options].find((it) => it.text === "Другой адрес…");
  fireEvent.change(select(), { target: { value: other?.value } });
}

function typeForeign() {
  openField();
  type(FOREIGN);
}

const type = (value: string) => {
  fireEvent.change(field(), { target: { value } });
};

async function enterForeign() {
  typeForeign();
  fireEvent.keyDown(field(), { key: "Enter" });
  await pause();
}

const saved = (endpoint: string, kind: LocalLlmKind = "ollama") => ({
  field: "local_server",
  value: { kind, endpoint },
});

beforeEach(() => {
  applyLanguage("ru");
});

test("Esc withdraws the address", async () => {
  const { sent, answer, checks } = await begin();
  await enterForeign();
  fireEvent.keyDown(field(), { key: "Escape" });
  await pause();
  expect(focused()).toBe(select());
  await answer(server(FOREIGN));
  expect(sent()).toEqual([]);
  expect(select().value).toBe(LOCAL);
  // Only the one of the opened tab.
  expect(checks()).toHaveLength(1);
});

test("Esc, then another server: that one stays", async () => {
  const { sent, answer } = await begin();
  await enterForeign();
  fireEvent.keyDown(field(), { key: "Escape" });
  await pick(STUDIO);
  await answer(null);
  expect(sent()).toEqual([saved(STUDIO, "openai_compat")]);
  expect(select().value).toBe(STUDIO);
});

test("another server without Esc: leaving the field has started the check", async () => {
  const { sent, answer } = await begin();
  typeForeign();
  act(() => {
    select().focus();
  });
  await pause();
  await pick(STUDIO);
  expect(screen.queryByLabelText("Адрес")).toBeNull();
  await answer(server(FOREIGN));
  expect(sent()).toEqual([saved(STUDIO, "openai_compat")]);
  expect(select().value).toBe(STUDIO);
});

test("another mode withdraws the address, the cloud is not asked", async () => {
  const { sent, answer, checks } = await begin();
  await enterForeign();
  const before = checks().length;
  fireEvent.click(screen.getByRole("radio", { name: "Облачный" }));
  await pause();
  await answer(server(FOREIGN));
  expect(sent()).toEqual([{ field: "llm_mode", value: "cloud" }]);
  expect(checks()).toHaveLength(before);
  expect(screen.queryByText("Не проверялось")).not.toBeNull();
});

test("another tab does not withdraw the address, a later choice there does", async () => {
  const { sent, answer } = await begin();
  const go = async (name: string) => {
    act(() => {
      screen.getByRole("tab", { name }).focus();
    });
    fireEvent.mouseDown(screen.getByRole("tab", { name }));
    await pause();
  };
  await enterForeign();
  await go("Общие");
  await answer(server(FOREIGN));
  expect(sent()).toEqual([saved(FOREIGN)]);

  await go("ИИ");
  expect(select().value).toBe(FOREIGN);
  await pick(LOCAL);
  await enterForeign();
  await go("Общие");
  await go("ИИ");
  await pick(STUDIO);
  await answer(server(FOREIGN));
  expect(sent().slice(1)).toEqual([saved(LOCAL), saved(STUDIO, "openai_compat")]);
});

test.each(["Enter", "leaving the field"])("a corrected address is the saved one: %s", async (how) => {
  const { sent, answer } = await begin();
  await enterForeign();
  type(OTHER);
  if (how === "Enter") {
    fireEvent.keyDown(field(), { key: "Enter" });
  } else {
    act(() => {
      select().focus();
    });
  }
  await pause();
  await answer(server(FOREIGN), 1);
  expect(sent()).toEqual([]);
  expect(screen.getByLabelText<HTMLInputElement>("Адрес").value).toBe(OTHER);
  await answer(server(OTHER));
  expect(sent()).toEqual([saved(OTHER)]);
  expect(select().value).toBe(OTHER);
  expect(screen.queryByLabelText("Адрес")).toBeNull();
});

test("a correction that is not entered yet stays when the first address answers", async () => {
  const { sent, answer } = await begin();
  await enterForeign();
  type(OTHER);
  await answer(server(FOREIGN));
  expect(sent()).toEqual([]);
  expect(screen.getByLabelText<HTMLInputElement>("Адрес").value).toBe(OTHER);

  // The first one again: it was withdrawn, so it is asked once more.
  type(FOREIGN);
  act(() => {
    select().focus();
  });
  await pause();
  await answer(server(FOREIGN));
  expect(sent()).toEqual([saved(FOREIGN)]);
});

test.each(["Esc", "leaving the field"])("an empty field does not stop a check: %s", async (how) => {
  const { answer, checks } = await begin(at(FOREIGN));
  press("Проверить");
  await pause();
  openField();
  if (how === "Esc") {
    fireEvent.keyDown(field(), { key: "Escape" });
  } else {
    act(() => {
      select().focus();
    });
  }
  await pause();
  expect(screen.queryByLabelText("Адрес")).toBeNull();
  await answer(server(FOREIGN));
  expect(checks()).toEqual([{ mode: "local" }]);
  expect(screen.queryByText(/^Готово/)).not.toBeNull();
});

test.each(["chosen", "entered"])("an old error goes away when a server is %s", async (how) => {
  let broken = true;
  let now = at(FOREIGN);
  const { answer } = await begin(now, {
    get_settings: () => now,
    change_setting: ({ change }: { change: SettingChange }) => {
      if (broken) {
        // eslint-disable-next-line @typescript-eslint/only-throw-error
        throw cmdError("config_read_only");
      }
      now = changed(now, change);
      return now;
    },
  });
  press("Проверить");
  await pause();
  await answer(server(FOREIGN, "openai_compat"));
  expect(alerts()).toHaveLength(1);
  broken = false;
  if (how === "chosen") {
    await pick(STUDIO);
  } else {
    openField();
    type(OTHER);
    fireEvent.keyDown(field(), { key: "Enter" });
    await pause();
    await answer(server(OTHER));
  }
  await settled();
  expect(alerts()).toEqual([]);
});

test("a check corrects the kind of a server elsewhere first", async () => {
  const { sent, answer, checks } = await begin(at(FOREIGN));
  press("Проверить");
  await pause();
  expect(checks()).toEqual([]);
  await answer(server(FOREIGN, "openai_compat"));
  expect(sent()).toEqual([saved(FOREIGN, "openai_compat")]);
  expect(checks()).toEqual([{ mode: "local" }]);
  expect(screen.queryByText(/^Готово/)).not.toBeNull();
});

test("a check that is late does not bring the old server back", async () => {
  const { sent, answer, checks } = await begin(at(FOREIGN));
  fireEvent.click(button("Проверить"));
  await pause();
  await pick(LOCAL);
  const before = checks().length;
  await answer(server(FOREIGN, "openai_compat"));
  expect(sent()).toEqual([saved(LOCAL)]);
  expect(checks()).toHaveLength(before);
});

test.each([
  ["a server elsewhere, then the cloud", "Облачный", at(FOREIGN, false)],
  ["one here, then the cloud", "Облачный", at(LOCAL, false)],
])("another receiver is asked about again: %s", async (_, mode, first) => {
  await begin(first);
  expect(screen.queryByText(AGAIN)).toBeNull();
  fireEvent.click(screen.getByRole("radio", { name: mode }));
  await settled();
  expect(screen.queryByText(AGAIN)).not.toBeNull();
});

test("the cloud, then a server elsewhere: asked about again", async () => {
  const first = at(FOREIGN, false);
  const { config: all } = first;
  await begin({ ...first, config: { ...all, llm: { ...all.llm, mode: "cloud" } } });
  fireEvent.click(screen.getByRole("radio", { name: "На этом компьютере" }));
  await settled();
  expect(screen.queryByText(AGAIN)).not.toBeNull();
});
