import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, test } from "vitest";

import { App } from "../../App";
import type { CollectorToggles, DriveInfo, ScanSummaryDto, StartInfoDto } from "../../bindings";
import { applyLanguage } from "../../i18n";
import { useAppStore } from "../../store/app";
import { useScanChoice } from "../../store/scan-choice";
import {
  backend,
  config,
  drive,
  end,
  health,
  info,
  JOB,
  refuse,
  send,
  settled,
  snapshot,
  type Answers,
} from "../../test-backend";

const plain = (text: string | null | undefined) => (text ?? "").replace(/\s+/g, " ").trim();
const button = (name: string) => screen.getByRole("button", { name });
const box = (name: RegExp) => screen.getByRole<HTMLInputElement>("checkbox", { name });
const press = (name: string) => {
  fireEvent.click(button(name));
};
/** The line of settings, without the button after it. */
const summary = () => {
  const id = button("Изменить").getAttribute("aria-controls") ?? "";
  return plain(document.getElementById(id)?.textContent);
};
const focused = () => document.activeElement;

async function open(answers: Answers = {}) {
  const calls = backend(answers);
  render(<App />);
  await settled();
  const sent = () => calls.filter(([name]) => name === "start_scan").map(([, args]) => args);
  return { calls, sent };
}

beforeEach(() => {
  applyLanguage("ru");
});

describe("the line of settings", () => {
  const all: CollectorToggles = { rules: true, games: true, system: true, heuristics: true };
  const none: CollectorToggles = { rules: false, games: false, system: false, heuristics: false };
  const start = (more: Partial<StartInfoDto>) => ({ get_start_info: { ...info, ...more } });

  test.each<[string, Answers, Partial<CollectorToggles>, string]>([
    ["everything", {}, {}, "Ищем всё. Ваши файлы — на дисках C: и D:. ИИ выключен."],
    [
      "one drive",
      { list_drives: [drive("C")] },
      {},
      "Ищем всё. Ваши файлы — на диске C:. ИИ выключен.",
    ],
    [
      "folders of the settings",
      start({ extra_roots: 2 }),
      {},
      "Ищем всё. Ваши файлы — на дисках C: и D:. И ещё папок из настроек: 2. ИИ выключен.",
    ],
    [
      "something is off",
      {},
      { games: false, system: false },
      "Не ищем: сохранения и настройки игр, настройки Windows и список программ. " +
        "Ваши файлы — на дисках C: и D:. ИИ выключен.",
    ],
    [
      "no files of the user: no drives",
      start({ extra_roots: 2 }),
      { heuristics: false },
      "Не ищем: ваши файлы, проекты и неизвестные папки. ИИ выключен.",
    ],
    [
      "local AI",
      { get_config: config("local") },
      {},
      "Ищем всё. Ваши файлы — на дисках C: и D:. ИИ на этом компьютере.",
    ],
    [
      "cloud AI",
      { get_config: config("cloud"), ...start({ cloud_key: true }) },
      {},
      "Ищем всё. Ваши файлы — на дисках C: и D:. Облачный ИИ.",
    ],
    [
      "cloud AI without a key",
      { get_config: config("cloud") },
      {},
      "Ищем всё. Ваши файлы — на дисках C: и D:. ИИ выключен.",
    ],
  ])("%s", async (_, answers, off, text) => {
    useScanChoice.setState({ collectors: { ...all, ...off } });
    await open(answers);
    expect(summary()).toBe(text);
  });

  test("nothing is chosen: no scan", async () => {
    useScanChoice.setState({ collectors: none });
    const { sent } = await open();
    const start = button("Начать сканирование");
    expect(start.getAttribute("aria-disabled")).toBe("true");
    const reason = document.getElementById(start.getAttribute("aria-describedby") ?? "");
    expect(reason?.textContent).toBe("Выберите, что искать");
    fireEvent.click(start);
    await settled();
    expect(sent()).toEqual([]);
  });

  test("in English", async () => {
    applyLanguage("en");
    await open();
    const line = button("Change").parentElement?.textContent;
    expect(plain(line)).toBe(
      "Searching for everything. Your files: on drives C: and D:. AI is off. Change",
    );
  });
});

describe("start", () => {
  test("one press starts a scan with the defaults", async () => {
    const { sent } = await open();
    expect(focused()).toBe(screen.getByRole("heading", { level: 1 }));
    press("Начать сканирование");
    await settled();
    const collectors = { rules: true, games: true, system: true, heuristics: true };
    expect(sent()).toEqual([{ opts: { drives: ["C", "D"], collectors, llm: "off" } }]);
    expect(useAppStore.getState().screen).toBe("scanning");
    expect(useAppStore.getState().activeJob).toEqual({ id: JOB, kind: "scan" });
  });

  test("a press before the drives are read waits for them", async () => {
    const calls = backend();
    render(<App />);
    press("Начать сканирование");
    await settled();
    await waitFor(() => {
      expect(useAppStore.getState().screen).toBe("scanning");
    });
    const sent = calls.filter(([name]) => name === "start_scan");
    expect(sent).toHaveLength(1);
    expect(sent[0]?.[1]).toMatchObject({ opts: { drives: ["C", "D"] } });
  });

  test("a second press changes nothing", async () => {
    const { sent } = await open({ start_scan: () => new Promise(() => undefined) });
    press("Начать сканирование");
    await settled();
    press("Начать сканирование");
    await settled();
    expect(sent()).toHaveLength(1);
  });

  test("a refusal is shown here", async () => {
    await open({ start_scan: refuse("busy") });
    press("Начать сканирование");
    expect((await screen.findByRole("alert")).textContent).toMatch(/^Сейчас выполняется/);
    expect(useAppStore.getState().screen).toBe("welcome");
  });

  test("Tab goes from the button down and to the top bar at the end", async () => {
    await open({ list_recent_scans: [scan(new Date())] });
    const names = screen.getAllByRole("button").map((it) => it.textContent);
    expect(names).toEqual([
      "Начать сканирование",
      "Восстановить из бэкапа",
      "Изменить",
      "Подробнее",
      "Открыть",
      "Настройки",
      "?",
    ]);
  });
});

describe("«Change»", () => {
  const DRIVES: DriveInfo[] = [
    drive("C", { label: "Windows" }),
    drive("D", { label: "Data" }),
    drive("E", { label: "Backups", bus: "usb" }),
    drive("F", { kind: "removable", bus: "unknown" }),
    drive("N", { kind: "network" }),
    drive("O", { kind: "cd_rom" }),
  ];

  test("the focus goes to the first setting and comes back", async () => {
    await open();
    const toggle = button("Изменить");
    toggle.focus();
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(toggle);
    expect(focused()).toBe(box(/^Сохранения и настройки игр/));
    expect(button("Свернуть").getAttribute("aria-expanded")).toBe("true");
    button("Свернуть").focus();
    press("Свернуть");
    expect(focused()).toBe(button("Изменить"));
  });

  test("external drives have no mark, the one with Windows cannot be left out", async () => {
    const { sent } = await open({ list_drives: DRIVES });
    press("Изменить");
    const drives = within(screen.getByRole("group", { name: "Где искать:" }));
    const shown = drives.getAllByRole<HTMLInputElement>("checkbox").map((it) => {
      return [plain(it.closest("label")?.textContent), it.checked, it.disabled];
    });
    expect(shown).toEqual([
      ["C: Windows · Windows стоит здесь", true, true],
      ["D: Data", true, false],
      ["E: Backups, USB", false, false],
      ["F:, съёмный", false, false],
    ]);
    fireEvent.click(box(/^D:/));
    fireEvent.click(box(/^E:/));
    press("Начать сканирование");
    await settled();
    expect(sent()).toMatchObject([{ opts: { drives: ["C", "E"] } }]);
  });

  test("the config may leave only the drive with Windows", async () => {
    await open({ list_drives: DRIVES, get_config: config("off", false) });
    expect(summary()).toContain("на диске C:.");
  });

  test("the drives are not active without the search for files", async () => {
    await open();
    press("Изменить");
    fireEvent.click(box(/^Ваши файлы/));
    const group = screen.getByRole<HTMLFieldSetElement>("group", { name: "Где искать:" });
    expect(group.disabled).toBe(true);
    // What was marked stays for the case that the search is switched on again.
    expect(box(/^D:/).checked).toBe(true);
  });

  test("a drive that is gone disappears and comes back as a new one", async () => {
    let drives = DRIVES;
    await open({ list_drives: () => drives });
    press("Изменить");
    fireEvent.click(box(/^E:/));
    expect(box(/^E:/).checked).toBe(true);

    drives = DRIVES.slice(0, 2);
    fireEvent.focus(window);
    await waitFor(() => {
      expect(screen.queryByRole("checkbox", { name: /^E:/ })).toBeNull();
    });
    drives = DRIVES;
    fireEvent.focus(window);
    await waitFor(() => {
      expect(box(/^E:/).checked).toBe(false);
    });
  });

  test("the choice stays after a stopped scan and is forgotten after a finished one", async () => {
    let job = JOB;
    await open({ start_scan: () => job });
    press("Изменить");
    fireEvent.click(box(/^D:/));
    fireEvent.click(box(/^Настройки программ/));
    press("Начать сканирование");
    await settled();
    await send(snapshot());
    await end("cancelled");
    await settled();
    const line = "Не ищем: настройки программ. Ваши файлы — на диске C:. ИИ выключен.";
    expect(summary()).toBe(line);

    job = "2";
    press("Начать сканирование");
    await settled();
    await end("ok", null, { job });
    expect(useAppStore.getState().screen).toBe("results");
    expect(useScanChoice.getState().drives).toEqual({});
    expect(useScanChoice.getState().collectors.rules).toBe(true);
  });

  test("the local AI is checked when it is chosen", async () => {
    const { calls, sent } = await open({
      llm_health_check: { ...health, status: "unreachable" },
    });
    press("Изменить");
    expect(calls.some(([name]) => name === "llm_health_check")).toBe(false);
    fireEvent.click(screen.getByRole("radio", { name: "На этом компьютере" }));
    await settled();
    expect(calls).toContainEqual(["llm_health_check", { mode: "local" }]);
    const status = screen.getByRole("status");
    expect(status.textContent).toBe(
      "Недоступно. Не удалось подключиться к серверу. Скан пройдёт без ИИ.",
    );
    // The scan is still allowed.
    press("Начать сканирование");
    await settled();
    expect(sent()).toMatchObject([{ opts: { llm: "local" } }]);
  });

  test("the cloud without a key leads to the settings of the AI", async () => {
    await open({ get_config: config("cloud") });
    press("Изменить");
    expect(screen.queryByRole("radio", { name: "Облачный" })).toBeNull();
    expect(screen.getByRole<HTMLInputElement>("radio", { name: "Выключен" }).checked).toBe(true);
    const group = within(screen.getByRole("group", { name: "Анализ с помощью ИИ" }));
    fireEvent.click(group.getByRole("button", { name: "Настройки" }));
    expect(useAppStore.getState()).toMatchObject({ screen: "settings", settingsTab: "ai" });
  });

  test("the cloud with a key is a choice, and nothing is asked over the network", async () => {
    const { calls, sent } = await open({ get_start_info: { ...info, cloud_key: true } });
    press("Изменить");
    fireEvent.click(screen.getByRole("radio", { name: "Облачный" }));
    press("Начать сканирование");
    await settled();
    expect(sent()).toMatchObject([{ opts: { llm: "cloud" } }]);
    expect(calls.some(([name]) => name === "llm_health_check")).toBe(false);
  });
});

describe("the computer and the user", () => {
  test("who is searched and how to search another user", async () => {
    await open();
    expect(screen.getByText("Компьютер DESKTOP-01, профиль Max")).toBeDefined();
    const how = screen.getByText(/^Чтобы проверить другого/);
    expect(how.hidden).toBe(true);
    press("Подробнее");
    expect(how.hidden).toBe(false);
    expect(screen.queryByText(/администратора/)).toBeNull();
  });

  test("administrator rights may mean another account", async () => {
    await open({ get_start_info: { ...info, is_elevated: true } });
    expect(screen.getByText(/^Запущено от имени администратора/)).toBeDefined();
  });

  test("an unknown environment is an error here, not an empty screen", async () => {
    await open({ get_start_info: refuse("scan_environment") });
    expect(screen.getByRole("alert").textContent).toBe("Не удалось определить папки Windows.");
    expect(summary()).toContain("Ищем всё.");
  });

  test.each(["list_drives", "get_config"])("no %s: why there are no settings", async (command) => {
    await open({ [command]: refuse("scan_internal", "action:1") });
    expect(screen.getByRole("alert").textContent).toBe("Внутренняя ошибка программы. Подробнее");
    // It would open nothing.
    expect(screen.queryByRole("button", { name: "Изменить" })).toBeNull();
  });

  test("the last scan is not known", async () => {
    await open({ list_recent_scans: refuse("scan_internal") });
    expect(screen.getByRole("alert").textContent).toBe("Внутренняя ошибка программы.");
    expect(summary()).toContain("Ищем всё.");
  });

  // Equal errors have one record.
  test.each([0, 1])("back from the Journal the focus is on the link %i", async (index) => {
    await open({
      list_drives: refuse("scan_internal", "action:1"),
      list_recent_scans: refuse("scan_internal", "action:1"),
    });
    const links = () =>
      screen.getAllByRole("alert").map((it) => within(it).getByRole("button"));
    links()[index]?.focus();
    fireEvent.click(focused() ?? document.body);
    await settled();
    expect(useAppStore.getState().screen).toBe("journal");
    press("Назад");
    await settled();
    expect(links()).toHaveLength(2);
    expect(focused()).toBe(links()[index]);
  });

  test("without a warning nothing is above the title", async () => {
    await open();
    const title = screen.getByRole("heading", { level: 1 });
    expect(title.previousElementSibling).toBeNull();
    expect(title.hasAttribute("aria-describedby")).toBe(false);
  });

  test.each([
    ["inside_zip", /^Программа запущена из архива/],
    ["not_writable", /^В папку программы нельзя писать/],
  ])("the folder of the program: %s", async (warning, text) => {
    await open({ get_start_info: { ...info, data_dir_warning: warning } });
    const banner = screen.getByText(text);
    const title = screen.getByRole("heading", { level: 1 });
    expect(banner.compareDocumentPosition(title)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    // The focus is on the title already: it is read out with the warning.
    const described = document.getElementById(title.getAttribute("aria-describedby") ?? "");
    expect(described?.contains(banner)).toBe(true);
    expect(button("Начать сканирование").getAttribute("aria-disabled")).toBe("false");
  });
});

function scan(finished: Date, findings = 1342): ScanSummaryDto {
  return { scan_id: `scan-${String(findings)}`, finished_at: finished.toISOString(), findings };
}

describe("the previous scan", () => {
  const HOUR = 3_600_000;
  const ago = (hours: number) => new Date(Date.now() - hours * HOUR);

  test("no scans, no block", async () => {
    await open();
    expect(screen.queryByRole("button", { name: "Открыть" })).toBeNull();
  });

  test("the newest one is offered and opened", async () => {
    const { calls } = await open({ list_recent_scans: [scan(new Date()), scan(ago(50), 7)] });
    const text = plain(button("Открыть").parentElement?.textContent);
    expect(text).toMatch(/^Прошлый скан: сегодня в \d+:\d\d, 1 342 находки/);
    press("Открыть");
    await settled();
    expect(calls).toContainEqual(["load_scan", { scanId: "scan-1342" }]);
    expect(useAppStore.getState().screen).toBe("results");
  });

  describe("a slow one", () => {
    let answer: () => void;
    const slow = {
      list_recent_scans: [scan(new Date())],
      load_scan: () =>
        new Promise((resolve) => {
          answer = () => {
            resolve(null);
          };
        }),
    };

    test("does not take the user away from a running scan", async () => {
      await open(slow);
      press("Открыть");
      press("Начать сканирование");
      await settled();
      expect(useAppStore.getState().screen).toBe("scanning");
      answer();
      await settled();
      expect(useAppStore.getState().screen).toBe("scanning");
      await end("ok");
      expect(useAppStore.getState().screen).toBe("results");
    });

    test("does not open while a scan is starting", async () => {
      let started: (job: string) => void = () => undefined;
      await open({ ...slow, start_scan: () => new Promise((resolve) => (started = resolve)) });
      press("Открыть");
      press("Начать сканирование");
      await settled();
      answer();
      await settled();
      expect(useAppStore.getState().screen).toBe("welcome");
      started(JOB);
      await settled();
      expect(useAppStore.getState().screen).toBe("scanning");
    });

    test.each(["Настройки", "О программе"])("does not close «%s»", async (name) => {
      await open(slow);
      press("Открыть");
      press(name);
      const { screen: other } = useAppStore.getState();
      expect(other).not.toBe("welcome");
      answer();
      await settled();
      expect(useAppStore.getState()).toMatchObject({ screen: other, back: ["welcome"] });
    });
  });

  test("after 24 hours the files may have changed", async () => {
    await open({ list_recent_scans: [scan(ago(24.1))] });
    const text = plain(button("Открыть").parentElement?.textContent);
    expect(text).toMatch(/^Скан от .+ С тех пор файлы могли измениться/);
  });

  test("a broken report takes the block away", async () => {
    await open({ list_recent_scans: [scan(new Date())], load_scan: refuse("scan_unreadable") });
    press("Открыть");
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toBe("Не удалось открыть прошлый скан.");
    expect(screen.queryByRole("button", { name: "Открыть" })).toBeNull();
    expect(useAppStore.getState().screen).toBe("welcome");
  });

  test("one that cannot be opened now is still offered", async () => {
    let load: () => unknown = refuse("busy");
    await open({ list_recent_scans: [scan(new Date())], load_scan: () => load() });
    press("Открыть");
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toMatch(/^Сейчас выполняется другая операция/);
    expect(useAppStore.getState().screen).toBe("welcome");
    load = () => null;
    press("Открыть");
    await settled();
    expect(useAppStore.getState().screen).toBe("results");
  });
});
