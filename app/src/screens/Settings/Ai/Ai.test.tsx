import { act, fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";

import type {
  ApiKeyState,
  LlmHealth,
  LlmHealthStatus,
  LlmServerDto,
  Recommendation,
  SettingsDto,
} from "../../../bindings";
import { applyLanguage } from "../../../i18n";
import { useScanChoice } from "../../../store/scan-choice";
import {
  cmdError,
  config,
  health,
  refuse,
  settings,
  settled,
  type Answers,
} from "../../../test-backend";
import { alerts, button, focused, missing, open, press } from "../test-helpers";

beforeEach(() => {
  applyLanguage("ru");
});

const LOCAL = "http://127.0.0.1:11434";
const FOREIGN = "http://192.168.1.5:11434";
const KEY = "sk-ant-secret";

const server = (endpoint: string, more: Partial<LlmServerDto> = {}): LlmServerDto => ({
  kind: "ollama",
  endpoint,
  models: ["qwen2.5:7b-instruct", "other:1b"],
  is_local: endpoint === LOCAL,
  encrypted: false,
  ...more,
});

const recommended = (provider: "anthropic" | "ollama", model: string): Recommendation => ({
  provider,
  model,
  default: true,
  when: "fast",
  min_vram_gb: null,
  installed: null,
  pull_command: null,
});

type Llm = SettingsDto["config"]["llm"];

function llm(more: Partial<Llm>, rest: Partial<SettingsDto> = {}): SettingsDto {
  const all = config();
  return settings({ config: { ...all, llm: { ...all.llm, ...more } }, ...rest });
}

const at = (endpoint: string, model = "qwen2.5:7b-instruct"): Llm["local"] => ({
  ...config().llm.local,
  endpoint,
  model,
});

const cloud = (kind: ApiKeyState = { kind: "none" }, more: Partial<Llm> = {}) =>
  llm({ mode: "cloud", ...more }, { api_key: kind });

const foreign = (endpoint = FOREIGN, more: Partial<Llm> = {}) =>
  llm(
    { mode: "local", local: at(endpoint), ...more },
    { local_endpoint: { is_local: false, encrypted: endpoint.startsWith("https") } },
  );

async function ai(first: SettingsDto, answers: Answers = {}) {
  const opened = await open("ai", first, {
    find_llm_servers: [server(LOCAL)],
    probe_llm_server: null,
    get_recommended_models: [],
    ...answers,
  });
  const asked = (name: string) => opened.calls.filter(([it]) => it === name).length;
  return { ...opened, asked };
}

const text = (wanted: string | RegExp) => screen.queryByText(wanted) !== null;
const select = (name: string) => screen.getByRole<HTMLSelectElement>("combobox", { name });
const options = (name: string) => [...select(name).options].map((it) => it.text);
const box = (name: string) => screen.getByRole<HTMLInputElement>("checkbox", { name });
const keyField = () => screen.getByLabelText<HTMLInputElement>("Ключ");
const choose = (name: string, option: string) => {
  const found = [...select(name).options].find((it) => it.text === option);
  fireEvent.change(select(name), { target: { value: found?.value } });
};
const type = (field: HTMLElement, value: string) => {
  fireEvent.change(field, { target: { value } });
};

const STAYS = "Данные не покидают этот компьютер";
const ASKS =
  "Данные уйдут с этого компьютера. Перед отправкой программа спросит разрешение";
const SILENT =
  "Данные уйдут с этого компьютера. Программа не будет спрашивать разрешение";
const PLAIN = "Соединение не зашифровано";
const AGAIN = "Перед следующей отправкой снова спросим разрешение";
const ASK_FIRST = "Спрашивать перед каждой отправкой в облако";

test("switched off, it looks for nothing; a mode chosen here is the one of the next scan", async () => {
  const { asked, sent } = await ai(settings());
  expect(asked("find_llm_servers") + asked("llm_health_check")).toBe(0);
  expect([STAYS, ASKS, SILENT].some(text)).toBe(false);

  useScanChoice.setState({ llm: "off" });
  fireEvent.click(screen.getByRole("radio", { name: "На этом компьютере" }));
  await settled();
  expect(sent()).toEqual([{ field: "llm_mode", value: "local" }]);
  expect(useScanChoice.getState().llm).toBeUndefined();
  expect(asked("find_llm_servers")).toBe(1);
  expect(asked("llm_health_check")).toBe(1);
});

test.each<[string, SettingsDto, string[]]>([
  ["this computer", llm({ mode: "local" }), [STAYS]],
  ["the cloud", cloud(), [ASKS]],
  ["the cloud without questions", cloud(undefined, { confirm_cloud_each_scan: false }), [SILENT]],
  ["another computer", foreign(), [ASKS, PLAIN]],
  ["another computer with https", foreign("https://ai.example"), [ASKS]],
])("where the data go: %s", async (_, first, shown) => {
  await ai(first);
  expect([STAYS, ASKS, SILENT, PLAIN].filter(text)).toEqual(shown);
  // The switches of the receiver there is now.
  const local = shown.includes(STAYS);
  expect(screen.queryByLabelText(ASK_FIRST) === null).toBe(local);
  expect(screen.queryByLabelText("Читать начало текстовых файлов") !== null).toBe(local);
  expect(screen.queryByLabelText("Отправлять начало текстовых файлов") === null).toBe(local);
});

test("the line about the data follows the checkbox at once", async () => {
  await ai(cloud(), { change_setting: () => new Promise(() => undefined) });
  fireEvent.click(box(ASK_FIRST));
  expect(text(SILENT)).toBe(true);
});

test("sending the text of files brings the question back and says so", async () => {
  await ai(cloud(undefined, { confirm_cloud_each_scan: false }));
  expect(text(AGAIN)).toBe(false);
  fireEvent.click(box("Отправлять начало текстовых файлов"));
  await settled();
  expect(box(ASK_FIRST).checked).toBe(true);
  expect(text(AGAIN)).toBe(true);

  // The user's own switch needs no words.
  fireEvent.click(box(ASK_FIRST));
  await settled();
  fireEvent.click(box(ASK_FIRST));
  await settled();
  expect(box(ASK_FIRST).checked).toBe(true);
  expect(text(AGAIN)).toBe(false);
});

test.each<[LlmHealthStatus, string]>([
  ["ok", "Готово, ответ за 0,4 с"],
  ["model_missing", "Модель не установлена"],
  ["unreachable", `Не отвечает: ${LOCAL}`],
  ["no_api_key", "Нужен ключ"],
  ["auth_failed", "Ключ не подошёл"],
  ["error", "Ошибка: HTTP 500"],
])("connection: %s", async (status, shown) => {
  const answer: LlmHealth = {
    ...health,
    status,
    latency_ms: 412,
    error: status === "error" ? "HTTP 500" : null,
    pull_command: status === "model_missing" ? "ollama pull m" : null,
  };
  await ai(llm({ mode: "local" }), { llm_health_check: answer });
  expect(screen.getByText((content) => content.replace(/\s/g, " ") === shown)).toBeTruthy();
  const command = screen.queryByLabelText<HTMLTextAreaElement>("Команда для установки модели");
  expect(command?.value).toBe(status === "model_missing" ? "ollama pull m" : undefined);
});

test("the command is copied", async () => {
  const writeText = vi.fn(() => Promise.resolve());
  vi.stubGlobal("navigator", Object.assign(Object.create(navigator), { clipboard: { writeText } }));
  await ai(llm({ mode: "local" }), {
    llm_health_check: { ...health, status: "model_missing", pull_command: "ollama pull m" },
  });
  press("Скопировать");
  await settled();
  expect(writeText).toHaveBeenCalledWith("ollama pull m");
});

test.each([
  ["the cloud", cloud({ kind: "stored" })],
  ["another computer", foreign()],
])("%s is asked only when the user wants that", async (_, first) => {
  const { asked } = await ai(first);
  expect(text("Не проверялось")).toBe(true);
  expect(asked("llm_health_check") + asked("probe_llm_server")).toBe(0);
  press("Проверить");
  await settled();
  expect(asked("llm_health_check")).toBe(1);
  expect(text(/^Готово/)).toBe(true);
});

test("another model of the cloud is not checked by itself", async () => {
  const { asked, sent } = await ai(cloud({ kind: "stored" }), {
    get_recommended_models: [recommended("anthropic", "claude-x"), recommended("ollama", "q")],
  });
  press("Проверить");
  await settled();
  expect(options("Модель")[0]).toBe("claude-haiku-4-5");
  expect(options("Модель")[1]).toMatch(/^claude-x · /);
  expect(options("Модель")).toHaveLength(3);
  fireEvent.change(select("Модель"), { target: { value: "claude-x" } });
  await settled();
  expect(text("Не проверялось")).toBe(true);

  choose("Модель", "Другая…");
  type(screen.getByLabelText("Название модели"), "claude-y");
  fireEvent.keyDown(screen.getByLabelText("Название модели"), { key: "Enter" });
  await settled();
  expect(sent().map(({ value }) => value)).toEqual(["claude-x", "claude-y"]);
  expect(select("Модель").value).toBe("claude-y");
  expect(asked("llm_health_check")).toBe(1);
});

test("the servers of this computer and their models", async () => {
  const studio = server("http://127.0.0.1:1234", { kind: "openai_compat", models: ["phi"] });
  const { sent, asked } = await ai(llm({ mode: "local" }), {
    find_llm_servers: [server(LOCAL), studio],
    get_recommended_models: [recommended("ollama", "other:1b")],
  });
  expect(options("Сервер")).toHaveLength(3);
  expect(options("Сервер")[0]).toBe("Ollama, 127.0.0.1:11434");
  expect(options("Модель")[1]).toMatch(/^other:1b · /);
  fireEvent.change(select("Сервер"), { target: { value: studio.endpoint } });
  await settled();
  expect(sent()).toEqual([
    { field: "local_server", value: { kind: "openai_compat", endpoint: studio.endpoint } },
  ]);
  // The saved model stays, the server does not have it.
  expect(options("Модель")).toEqual(["qwen2.5:7b-instruct", "phi"]);
  expect(asked("llm_health_check")).toBe(2);
});

test("a model that is not installed says so", async () => {
  await ai(llm({ mode: "local" }), {
    find_llm_servers: [server(LOCAL, { models: ["phi"] })],
    llm_health_check: { ...health, status: "model_missing" },
  });
  expect(options("Модель")).toEqual(["qwen2.5:7b-instruct · не установлена", "phi"]);
});

test("nothing is found, then the server is started", async () => {
  let found: LlmServerDto[] = [];
  await ai(llm({ mode: "local" }), { find_llm_servers: () => found });
  expect(text(/^ИИ на этом компьютере не найден/)).toBe(true);
  expect(options("Сервер")).toEqual(["Ollama, 127.0.0.1:11434 · Не отвечает", "Другой адрес…"]);
  found = [server(LOCAL)];
  press("Проверить снова");
  await settled();
  expect(text(/^ИИ на этом компьютере не найден/)).toBe(false);
  expect(options("Сервер")).toEqual(["Ollama, 127.0.0.1:11434", "Другой адрес…"]);
});

test("another address: its kind is found out, and it is checked", async () => {
  const { sent, asked } = await ai(llm({ mode: "local" }, {}), {
    probe_llm_server: server(FOREIGN, { kind: "openai_compat" }),
  });
  choose("Сервер", "Другой адрес…");
  expect(focused()).toBe(screen.getByLabelText("Адрес"));
  expect(text(STAYS)).toBe(false);
  type(screen.getByLabelText("Адрес"), FOREIGN);
  fireEvent.keyDown(screen.getByLabelText("Адрес"), { key: "Enter" });
  await settled();
  expect(sent()).toEqual([
    { field: "local_server", value: { kind: "openai_compat", endpoint: FOREIGN } },
  ]);
  expect(asked("probe_llm_server")).toBe(1);
  expect(asked("llm_health_check")).toBe(2);
  expect(text(ASKS)).toBe(true);
  expect(focused()).toBe(select("Сервер"));
  expect(options("Модель")).toContain("other:1b");
});

test("an address that does not answer is saved, a wrong one stays in the field", async () => {
  const { sent } = await ai(llm({ mode: "local" }), {
    probe_llm_server: ({ endpoint }: { endpoint: string }) =>
      endpoint === FOREIGN ? null : refuse("bad_endpoint")(),
  });
  choose("Сервер", "Другой адрес…");
  const field = screen.getByLabelText("Адрес");
  type(field, "ftp://x");
  fireEvent.keyDown(field, { key: "Enter" });
  await settled();
  expect(sent()).toEqual([]);
  expect(field.getAttribute("aria-invalid")).toBe("true");
  type(field, FOREIGN);
  fireEvent.keyDown(field, { key: "Enter" });
  await settled();
  expect(sent()).toEqual([{ field: "local_server", value: { kind: "ollama", endpoint: FOREIGN } }]);
  expect(options("Сервер")[0]).toBe("Ollama, 192.168.1.5:11434 · Не отвечает");
});

test("the kind of the saved server is corrected once it answers", async () => {
  const endpoint = "http://127.0.0.1:5000";
  const first = llm({ mode: "local", local: at(endpoint, "m") });
  const { sent } = await ai(first, {
    probe_llm_server: server(endpoint, { kind: "openai_compat" }),
  });
  expect(sent()).toEqual([{ field: "local_server", value: { kind: "openai_compat", endpoint } }]);
});

/** Answers of a Windows that keeps the key; `env` is what is left without it. */
function store(first: SettingsDto, env: ApiKeyState = { kind: "none" }): Answers {
  let now = first;
  return {
    get_settings: () => now,
    set_llm_api_key: () => {
      now = { ...now, api_key: { kind: "stored" } };
      return null;
    },
    clear_llm_api_key: () => {
      now = { ...now, api_key: env };
      return null;
    },
  };
}

test("no key: it is saved, checked and shown nowhere", async () => {
  const { calls, asked } = await ai(cloud(), store(cloud()));
  expect(keyField().type).toBe("password");
  type(keyField(), KEY);
  press("Сохранить ключ");
  await settled();
  expect(calls).toContainEqual(["set_llm_api_key", { key: KEY }]);
  expect(asked("llm_health_check")).toBe(1);
  expect(text(/Сохранён в Windows/)).toBe(true);
  expect(text(/На чужом компьютере удалите его/)).toBe(true);
  expect(focused()).toBe(button("Заменить"));
  expect(document.body.innerHTML).not.toContain(KEY);

  press("Заменить");
  expect(focused()).toBe(keyField());
  expect(keyField().value).toBe("");
  fireEvent.keyDown(keyField(), { key: "Escape" });
  // Neither the screen nor the tab is closed.
  expect(focused()).toBe(button("Заменить"));
});

test("a key that was not saved stays in the field", async () => {
  const failed = { ...cmdError("key_save_failed"), args: { error: "код 5" } };
  const { asked } = await ai(cloud(), {
    set_llm_api_key: () => {
      // eslint-disable-next-line @typescript-eslint/only-throw-error
      throw failed;
    },
  });
  type(keyField(), KEY);
  press("Сохранить ключ");
  await settled();
  expect(alerts()).toEqual(["Не удалось сохранить ключ: код 5"]);
  expect(keyField().value).toBe(KEY);
  expect(asked("llm_health_check")).toBe(0);
});

test("a stored key is deleted after a question; one of the environment is shown then", async () => {
  const first = cloud({ kind: "stored" });
  const { asked } = await ai(first, store(first, { kind: "env_var", name: "ANTHROPIC_API_KEY" }));
  press("Удалить ключ");
  expect(focused()).toBe(button("Не удалять"));
  press("Не удалять");
  expect(focused()).toBe(button("Удалить ключ"));
  expect(asked("clear_llm_api_key")).toBe(0);
  press("Удалить ключ");
  press("Удалить ключ");
  await settled();
  expect(asked("clear_llm_api_key")).toBe(1);
  expect(text(/Взят из переменной ANTHROPIC_API_KEY/)).toBe(true);
  expect(focused()).toBe(button("Задать другой"));
  expect(missing("Удалить ключ")).toBe(true);
});

test("the last key is deleted: the field is there", async () => {
  const first = cloud({ kind: "stored" });
  await ai(first, store(first));
  press("Удалить ключ");
  press("Удалить ключ");
  await settled();
  expect(focused()).toBe(keyField());
});

test("the key works with a config file that may not be changed", async () => {
  const first = { ...cloud(), file: { kind: "newer" } as const };
  await ai(first, store(first));
  expect(select("Модель").disabled).toBe(true);
  expect(box(ASK_FIRST).disabled).toBe(true);
  type(keyField(), KEY);
  press("Сохранить ключ");
  await settled();
  expect(text(/Сохранён в Windows/)).toBe(true);
});

test("what the AI will see is prepared only on request", async () => {
  const items = [{ id: "1", summary: { path: "{HOME}/Strange" } }];
  let scan_finished_at: string | null = null;
  const { asked } = await ai(cloud(), { llm_preview: () => ({ items, scan_finished_at }) });
  expect(asked("llm_preview")).toBe(0);
  const open = () => button("Что уйдёт в облако");
  expect(open().getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(open());
  await settled();
  expect(text("Пример, не ваши данные")).toBe(true);
  const shown = screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Что уйдёт в облако" });
  expect(JSON.parse(shown.value)).toEqual(items);

  fireEvent.click(open());
  await act(() => new Promise((resolve) => setTimeout(resolve, 5)));
  scan_finished_at = "2026-12-20T09:00:00Z";
  fireEvent.click(open());
  await settled();
  expect(text(/^Из скана от /)).toBe(true);
});
