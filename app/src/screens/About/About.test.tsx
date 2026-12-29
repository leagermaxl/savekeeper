import { fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";

import { App } from "../../App";
import type { AppInfoDto, Config } from "../../bindings";
import { applyLanguage } from "../../i18n";
import { useAppStore } from "../../store/app";
import { type Answers, backend, config, refuse, settings, settled } from "../../test-backend";

const plain = (text: string | null | undefined) => (text ?? "").replace(/\s+/g, " ").trim();
const button = (name: string) => screen.getByRole("button", { name });
const press = async (name: string) => {
  fireEvent.click(button(name));
  await settled();
};
const heading = () => screen.getByRole("heading", { level: 1 }).textContent;
const data = () => screen.getByRole("region", { name: "Что программа делает с вашими данными" });
const alerts = () => screen.queryAllByRole("alert").map((it) => plain(it.textContent));

const LINKS: AppInfoDto["links"] = {
  project: "https://example.org/project",
  ludusavi_license: "https://example.org/ludusavi",
  pcgw_license: "https://example.org/pcgw",
};

function appInfo(more: Partial<AppInfoDto["info"]> = {}, links = LINKS) {
  const info = { version: "0.1.0+g1a2b3c4d", git_hash: "1a2b3c4d", build_date: "2026-12-26" };
  return { info: { ...info, portable: true, ...more }, links };
}

async function open(answers: Answers = {}) {
  const calls = backend({ app_info: appInfo(), ...answers });
  render(<App />);
  await settled();
  await press("О программе");
  return calls;
}

function configOf(games: Partial<Config["games"]>, llm: Partial<Config["llm"]> = {}): Config {
  const all = config();
  return { ...all, games: { ...all.games, ...games }, llm: { ...all.llm, ...llm } };
}

/** The rows of the table for these settings. */
async function uses(of: Config) {
  // Rust tells whether the address is on this computer.
  const is_local = /127\.0\.0\.1|localhost/.test(of.llm.local.endpoint);
  await open({
    get_settings: settings({ config: of, local_endpoint: { is_local, encrypted: false } }),
  });
  return within(data())
    .getAllByRole("definition")
    .map((it) => plain(it.textContent));
}

beforeEach(() => {
  applyLanguage("ru");
});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("the version", () => {
  test.each<[Partial<AppInfoDto["info"]>, string]>([
    [{}, "Сборка 1a2b3c4d от 26 декабря 2026 г."],
    [{ version: "0.1.0", git_hash: "unknown" }, "Сборка от 26 декабря 2026 г."],
    [{ version: "0.1.0+g1a2b3c4d.dirty" }, "Сборка 1a2b3c4d от 26 декабря 2026 г., с изменениями"],
  ])("%j", async (info, build) => {
    await open({ app_info: appInfo(info) });
    expect(heading()).toBe("О программе");
    expect(screen.getByText("SaveKeeper 0.1.0")).toBeDefined();
    expect(screen.getByText(/^Сборка/).textContent).toBe(build);
  });

  const TEXT = "SaveKeeper 0.1.0+g1a2b3c4d (2026-12-26)";
  const clipboard = (writeText: (text: string) => Promise<void>) => {
    vi.stubGlobal(
      "navigator",
      Object.assign(Object.create(navigator), { clipboard: { writeText } }),
    );
  };

  test("is copied in full", async () => {
    const copied: string[] = [];
    clipboard((text) => {
      copied.push(text);
      return Promise.resolve();
    });
    await open();
    await press("Скопировать версию");
    expect(copied).toEqual([TEXT]);
    expect(screen.getByText("Скопировано").getAttribute("role")).toBe("status");
    expect(screen.getByText(TEXT).hidden).toBe(true);
  });

  test("the clipboard is busy: the text appears, selected", async () => {
    clipboard(() => Promise.reject(new Error("busy")));
    await open();
    await press("Скопировать версию");
    expect(screen.getByText(/^Не удалось скопировать/)).toBeDefined();
    expect(screen.getByText(TEXT).hidden).toBe(false);
    expect(getSelection()?.toString()).toBe(TEXT);
  });

  test("is not known: the rest of the screen stays", async () => {
    await open({ app_info: refuse("no_data_dir") });
    expect(alerts()).toHaveLength(1);
    expect(within(data()).getAllByRole("definition")).toHaveLength(2);
    expect(button("Лицензия MIT")).toBeDefined();
    expect(screen.queryByRole("button", { name: "Скопировать версию" })).toBeNull();
  });
});

describe("what goes over the network", () => {
  test.each([
    [{ auto_update: true, update_interval_hours: 168 }, "раз в неделю, скачать"],
    [{ auto_update: true, update_interval_hours: 48 }, "раз в 2 дня, скачать"],
    [{ auto_update: true, update_interval_hours: 5 }, "раз в 5 часов, скачать"],
    [{ auto_update: true, update_interval_hours: 0 }, "перед каждым сканом, скачать"],
    [{ auto_update: false, update_interval_hours: 168 }, "только по вашей команде"],
  ])("the game database: %j", async (games, text) => {
    expect((await uses(configOf(games)))[0]).toBe(text);
  });

  const local = (endpoint: string) =>
    ({ mode: "local", local: { endpoint } }) as Partial<Config["llm"]>;
  const NAMES = "отправляет имена папок и файлов";
  const AFTER = `${NAMES} после вашего разрешения`;
  test.each<[string, Partial<Config["llm"]>, string]>([
    ["off", { mode: "off" }, "выключен"],
    ["on this computer", local("http://127.0.0.1:11434"), "на этом компьютере, без сети"],
    [
      "on another one",
      { ...local("http://192.168.0.5:11434"), confirm_cloud_each_scan: true },
      AFTER,
    ],
    ["cloud", { mode: "cloud", confirm_cloud_each_scan: true }, AFTER],
    ["cloud without a question", { mode: "cloud", confirm_cloud_each_scan: false }, NAMES],
  ])("AI: %s", async (_, llm, text) => {
    expect((await uses(configOf({}, llm)))[1]).toBe(text);
    expect(screen.getByText(/имя компьютера и содержимое файлов не отправляются/)).toBeDefined();
  });

  test("the contents of files are not said to stay here if they do not", async () => {
    await uses(configOf({}, { mode: "cloud", allow_content_peek_cloud: true }));
    expect(screen.getByText(/начало небольших текстовых файлов/)).toBeDefined();
    expect(screen.queryByText(/содержимое файлов не отправляются/)).toBeNull();
  });

  test("the permission changes nothing while AI is here", async () => {
    await uses(
      configOf({}, { ...local("http://localhost:11434"), allow_content_peek_cloud: true }),
    );
    expect(screen.getByText(/содержимое файлов не отправляются/)).toBeDefined();
  });

  test("the settings can not be read: nothing is promised", async () => {
    await open({ get_settings: refuse("internal") });
    expect(alerts()).toEqual(["Не удалось прочитать настройки"]);
    expect(within(data()).queryAllByRole("definition")).toEqual([]);
    expect(screen.queryByText(/не отправляются/)).toBeNull();
    expect(screen.getByText("SaveKeeper 0.1.0")).toBeDefined();
    expect(button("Лицензия MIT")).toBeDefined();
  });

  test("the errors with a text of their own lead to the Journal too", async () => {
    await open({
      get_settings: refuse("scan_internal", "action:1"),
      open_path: refuse("open_failed", "action:2"),
    });
    await press("Страница проекта");
    const [settings, link, ...more] = alerts();
    expect(settings).toBe("Не удалось прочитать настройки Подробнее");
    expect(link).toMatch(/^Не удалось открыть браузер\. Адрес: .+ Подробнее$/);
    expect(more).toEqual([]);
  });

  test("leads to Settings and back", async () => {
    await open();
    await press("Изменить в настройках");
    expect(heading()).toBe("Настройки");
    await press("Назад");
    expect(heading()).toBe("О программе");
    await press("Назад");
    expect(useAppStore.getState().screen).toBe("welcome");
  });
});

describe("licenses and links", () => {
  const opened = (calls: [string, unknown][]) =>
    calls.filter(([name]) => name === "open_path").map(([, args]) => args);

  test("each button says what to open, never an address", async () => {
    const calls = await open();
    await press("Лицензия MIT");
    await press("Лицензии компонентов");
    await press("Страница проекта");
    expect(screen.queryByRole("button", { name: "Лицензия Ludusavi Manifest" })).toBeNull();
    const data = screen.getByRole("button", { expanded: false });
    fireEvent.click(data);
    expect(data.getAttribute("aria-expanded")).toBe("true");
    await press("Лицензия Ludusavi Manifest");
    await press("Лицензия данных PCGamingWiki");
    expect(opened(calls)).toEqual([
      { target: { kind: "license" } },
      { target: { kind: "third_party_licenses" } },
      { target: { kind: "link", link: "project" } },
      { target: { kind: "link", link: "ludusavi_license" } },
      { target: { kind: "link", link: "pcgw_license" } },
    ]);
    expect(alerts()).toEqual([]);
  });

  test("a file is missing: the project page is offered", async () => {
    await open({ open_path: refuse("file_missing") });
    await press("Лицензии компонентов");
    expect(alerts()).toEqual(["Файл не найден рядом с программой"]);
    expect(screen.getAllByRole("button", { name: "Страница проекта" })).toHaveLength(2);
  });

  test("without an address there is no link", async () => {
    await open({ app_info: appInfo({}, {}), open_path: refuse("file_missing") });
    await press("Лицензия MIT");
    expect(alerts()).toEqual(["Файл не найден рядом с программой"]);
    expect(screen.queryByRole("button", { name: "Страница проекта" })).toBeNull();
  });

  test("no browser: the address is shown", async () => {
    await open({ open_path: refuse("open_failed") });
    await press("Страница проекта");
    expect(alerts()).toEqual(["Не удалось открыть браузер. Адрес: https://example.org/project"]);
  });

  test("a bug leads to the Journal", async () => {
    await open();
    await press("Нашли ошибку? Откройте Журнал");
    expect(useAppStore.getState().screen).toBe("journal");
  });
});
