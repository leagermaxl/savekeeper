import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, test, vi } from "vitest";

import { App } from "../../App";
import type { JournalDto } from "../../bindings";
import { applyLanguage } from "../../i18n";
import { useAppStore } from "../../store/app";
import {
  backend,
  changeJournal,
  detail,
  JOB,
  journal,
  record,
  refuse,
  settled,
  snapshot,
} from "../../test-backend";
import {
  ai,
  button,
  cache,
  drive,
  escape,
  FAILED,
  failure,
  folders,
  item,
  missing,
  open,
  place,
  plain,
  press,
  REPORT,
  sections,
  title,
  titles,
} from "./test-helpers";

beforeEach(() => {
  applyLanguage("ru");
  // jsdom has no layout.
  Element.prototype.scrollIntoView = vi.fn();
});

describe("states", () => {
  const CLEAN = "Скан прошёл без проблем";
  const EMPTY = "Пока пусто. Здесь появятся сообщения скана, бэкапа и ошибки";

  test.each<[string, JournalDto, string | null, string[], RegExp | null]>([
    ["a scan without messages", journal(REPORT), CLEAN, [], /^Журнал ?Скан от 25 декабря 2026/],
    ["only notes", journal(REPORT, [cache]), CLEAN, ["Мелкие заметки: 1"], null],
    ["no scan, no messages", journal({ kind: "none" }), EMPTY, [], null],
    ["no scan, an error", journal({ kind: "none" }, [failure]), null, ["Стоит знать"], null],
    ["a running scan", journal({ kind: "running", job: JOB }, [folders]), null,
      ["Могло не сохраниться"], /Идёт скан$/],
    ["a running scan without messages", journal({ kind: "running", job: JOB }), EMPTY, [], /Идёт скан$/],
    ["a saved scan", journal({ ...REPORT, reopened: true }, [folders]), null,
      ["Могло не сохраниться"], /Прошлый скан от 25 декабря 2026/],
    // An error of the program says nothing about the scan.
    ["a clean scan and an error", journal(REPORT, [failure]), CLEAN, ["Стоит знать"], null],
  ])("%s", async (_, dto, text, headings, header) => {
    await open(dto);
    for (const it of [CLEAN, EMPTY]) {
      expect(screen.queryByText(it) !== null, it).toBe(it === text);
    }
    expect(sections()).toEqual(headings);
    if (header) {
      expect(plain(title().parentElement?.textContent)).toMatch(header);
    }
    expect(missing(/^Скопировать для отчёта/)).toBe(text === EMPTY);
    expect(document.activeElement).toBe(title());
  });

  test("a failed scan: the reason and its messages", async () => {
    const { calls } = await open(journal(FAILED, [folders, drive]), {
      answers: { get_selection: { changed: true } },
    });
    const banner = screen.getByText(/^Скан не завершён:/);
    expect(banner.textContent).toContain("Не удалось определить папки Windows.");
    expect(titles()).toEqual(["Не удалось прочитать папки", "Диск не подключён"]);
    // Neither of the buttons asks: there are no results to replace.
    expect(button("Повторить скан: диск не подключён")).toBeDefined();
    press("Повторить скан");
    await settled();
    expect(calls.map(([name]) => name)).not.toContain("get_selection");
    expect(place()).toBe("scanning");
  });

  test("the Journal cannot be read", async () => {
    await open(journal({ kind: "none" }), { answers: { get_journal: refuse("scan_environment") } });
    expect(plain(screen.getByRole("alert").textContent)).toBe(
      "Не удалось открыть журналНе удалось определить папки Windows.",
    );
  });
});

test("the logs are there when the Journal is not", async () => {
  const { calls } = await open(journal(REPORT), {
    answers: { get_journal: refuse("scan_environment") },
  });
  press("Открыть логи");
  await settled();
  expect(calls.at(-1)).toEqual(["open_path", { target: { kind: "log_file" } }]);
});

describe("a record", () => {
  test("says what it means; the messages are on request", async () => {
    await open(journal(REPORT, [folders]));
    const it = item("Не удалось прочитать папки");
    expect(it.textContent).toContain("Файлы из них могут не попасть в бэкап.");
    expect(it.textContent).toContain("14 сообщений");
    // No keys and no codes before the details.
    expect(document.body.textContent).not.toMatch(/heuristic|folders_unread|access_denied/);
    expect(it.textContent).not.toContain("Documents");

    const details = button("Подробности: не удалось прочитать папки");
    expect(details.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(details);
    expect(details.getAttribute("aria-expanded")).toBe("true");
    const lines = within(it).getAllByRole("listitem").map((line) => plain(line.textContent));
    expect(lines).toHaveLength(3);
    expect(lines[0]).toMatch(/^\{HOME\}\\Documents\\Old/);
    expect(lines[1]).toBe("D:\\Archive\\2019Не удалось прочитать подпапки: 3");
    expect(lines[2]).toBe("и ещё 12");
    fireEvent.click(details);
    expect(within(it).queryAllByRole("listitem")).toEqual([]);
  });

  test("one message has no number; the time and the backup are named", async () => {
    vi.useFakeTimers({ toFake: ["Date"], now: new Date(2026, 11, 26, 15, 0) });
    try {
      const at = (day: number, hour: number) => new Date(2026, 11, day, hour, 20).toISOString();
      const backup = { origin: "backup", at: at(25, 20) } as const;
      const lost = record("backup_not_saved", { ...backup, id: "backup:1", count: 7 });
      await open(journal(REPORT, [lost, { ...failure, at: at(26, 14) }]));
      const text = plain(item("В бэкап попало не всё").textContent);
      expect(text).toContain("Бэкап · вчера в 20:20");
      expect(text).toContain("Находок с несохранёнными файлами: 7.");
      expect(text).not.toContain("сообщ");
      expect(plain(item("Внутренняя ошибка программы.").textContent)).toContain("сегодня в 14:20");
    } finally {
      vi.useRealTimers();
    }
  });

  test("findings that were not saved are one message for a screen reader", async () => {
    const lost = record("backup_not_saved", { id: "backup:1", origin: "backup", count: 7 });
    await open(journal(REPORT, [lost, folders]));
    expect(screen.getByRole("status").textContent).toBe("Сообщений в журнале: 15");
  });

  test.each([
    ["rules", "Могли не найтись: настройки программ."],
    ["games", "Могли не найтись: сохранения игр."],
    ["new", "Могла не найтись часть данных."],
    [null, "Могла не найтись часть данных."],
  ])("what could not be found by %s", async (source, hint) => {
    await open(journal(REPORT, [record("search_failed", { source })]));
    expect(item("Часть поиска не сработала").textContent).toContain(hint);
  });

  test("what the program does not know", async () => {
    const known = record(null, {
      id: "scan:llm.no_api_key",
      details: [detail("llm.no_api_key", {})],
    });
    const unknown = record(null, { id: "scan:new.key", details: [detail("new.key", {})] });
    await open(journal(REPORT, [known, unknown]));
    // The title of the first one is its message: there is nothing more to say.
    expect(titles()[1]).toBe("Неизвестное сообщение");
    expect(screen.getAllByRole("button", { name: /^Подробности/ })).toHaveLength(1);
    press("Подробности: неизвестное сообщение");
    expect(item("Неизвестное сообщение").textContent).toContain("new.key");
  });

  test("a failed command shows what the system has said", async () => {
    await open(journal(REPORT, [failure]));
    press("Подробности: внутренняя ошибка программы.");
    expect(item("Внутренняя ошибка программы.").textContent).toContain("os error 5");
  });

  test("the notes are closed", async () => {
    await open(journal(REPORT, [folders, ai, cache]));
    expect(sections()).toEqual(["Могло не сохраниться", "Стоит знать", "Мелкие заметки: 1"]);
    expect(titles()).toEqual(["Не удалось прочитать папки", "ИИ разобрал не все папки"]);
    press("Мелкие заметки: 1");
    expect(button("Мелкие заметки: 1").getAttribute("aria-expanded")).toBe("true");
    expect(titles()[2]).toBe("Временные данные не прочитались");
  });
});

describe("«Scan again»", () => {
  const RESCAN = "Повторить скан: диск не подключён";
  const QUESTION = /Результаты заменит новый скан/;
  const started = (calls: [string, unknown][]) => calls.filter(([name]) => name === "start_scan");

  test("starts with the defaults if there was no scan", async () => {
    const { calls } = await open(journal(REPORT, [drive]));
    press(RESCAN);
    await settled();
    const collectors = { rules: true, games: true, system: true, heuristics: true };
    expect(started(calls)).toEqual([
      ["start_scan", { opts: { drives: ["C", "D"], collectors, llm: "off" } }],
    ]);
    expect(place()).toBe("scanning");
  });

  test("asks if the user has changed the selection; Esc closes only the question", async () => {
    const { calls } = await open(journal(REPORT, [drive]), {
      answers: { get_selection: { changed: true } },
    });
    for (const refusal of [() => { press("Отмена"); }, escape]) {
      press(RESCAN);
      await settled();
      expect(screen.getByRole("group", { name: QUESTION })).toBeDefined();
      expect(document.activeElement).toBe(button("Отмена"));
      refusal();
      expect(screen.queryByRole("group")).toBeNull();
      expect(document.activeElement).toBe(button(RESCAN));
      expect(place()).toBe("results > journal");
    }
    expect(started(calls)).toEqual([]);
    press(RESCAN);
    await settled();
    press("Сканировать");
    await settled();
    expect(started(calls)).toHaveLength(1);
    expect(place()).toBe("scanning");
  });

  test("without an open report there is nothing to ask, another refusal is shown", async () => {
    const { calls } = await open(journal({ kind: "none" }, [drive]), {
      answers: { get_selection: refuse("no_report"), start_scan: refuse("busy") },
    });
    press(RESCAN);
    await settled();
    expect(started(calls)).toHaveLength(1);
    expect(screen.getByRole("alert").textContent).toMatch(/^Сейчас выполняется другая операция/);
    expect(place()).toBe("results > journal");
  });

  test.each(["scan", "backup"] as const)("is not there during a %s", async (kind) => {
    const running = journal({ kind: "running", job: JOB }, [drive, ai]);
    await open(running);
    expect(missing(RESCAN)).toBe(false);
    act(() => {
      useAppStore.setState({ activeJob: { id: JOB, kind } });
    });
    expect(missing(/^Повторить скан/)).toBe(true);
    expect(missing(/^Настройки/)).toBe(true);
  });
});

test("the report of a backup opens from its record", async () => {
  const lost = record("backup_not_saved", {
    id: "backup:backup_not_saved",
    origin: "backup",
    action: { kind: "open_report", job: JOB },
  });
  const { calls } = await open(journal(REPORT, [lost]));
  press("Открыть отчёт: в бэкап попало не всё");
  await settled();
  expect(calls.at(-1)).toEqual(["open_path", { target: { kind: "report", job: JOB } }]);
});

describe("the settings a record leads to", () => {
  const off = record("exclusions_off", { action: { kind: "settings", tab: "search" } });

  test("open their tab, and «Back» returns to the Journal", async () => {
    await open(journal(REPORT, [ai, off]));
    press(/^Настройки поиска: /);
    await settled();
    expect(place()).toBe("results > journal > settings");
    expect(screen.getByRole("tab", { selected: true }).textContent).toBe("Поиск");
    press("Назад");
    await settled();
    press(/^Настройки ИИ: /);
    expect(screen.getByRole("tab", { selected: true }).textContent).toBe("ИИ");
  });

  test.each(["scan", "backup"] as const)("are closed during a %s", async (kind) => {
    await open(journal(REPORT, [ai]));
    act(() => {
      useAppStore.setState({ activeJob: { id: JOB, kind } });
    });
    expect(missing(/^Настройки ИИ/)).toBe(true);
  });
});

describe("the way in and back", () => {
  test("a link leads to its record, also to a closed one", async () => {
    await open(journal(REPORT, [folders, failure, cache]), { at: "action:17" });
    expect(document.activeElement?.textContent).toBe("Внутренняя ошибка программы.");
    act(() => {
      useAppStore.getState().openJournal("scan:cache_reset");
    });
    expect(document.activeElement?.textContent).toBe("Временные данные не прочитались");
    // The same one again: the user may have moved on.
    title().focus();
    act(() => {
      useAppStore.getState().openJournal("scan:cache_reset");
    });
    expect(document.activeElement?.textContent).toBe("Временные данные не прочитались");
  });

  test("the first record of a backup", async () => {
    const backup = record("folders_unread", {
      id: "backup:folders_unread",
      origin: "backup",
      at: "2026-12-25T10:00:00Z",
    });
    await open(journal(REPORT, [failure, folders, backup]), { at: "backup" });
    expect(document.activeElement?.closest("li")?.textContent).toContain("Бэкап");
  });

  test("a record that is gone: the start", async () => {
    await open(journal(REPORT, [folders]), { at: "action:1" });
    expect(document.activeElement).toBe(title());
  });

  test("Results, Journal, Settings and back", async () => {
    await open(journal(REPORT, [folders]));
    const { openSettings, openJournal } = useAppStore.getState();
    act(() => {
      openSettings("ai");
    });
    expect(place()).toBe("results > journal > settings");
    act(() => {
      openJournal();
    });
    expect(place()).toBe("results > journal");
    await settled();
    escape();
    expect(place()).toBe("results");
  });

  test("the focus returns to the link of the scan screen", async () => {
    backend({ get_scan_progress: snapshot(), get_journal: journal(REPORT) });
    render(<App />);
    await settled();
    await changeJournal({ scan_attention: 3, backup_attention: 0 });
    const link = button("Предупреждения: 3 (показать)");
    link.focus();
    fireEvent.click(link);
    expect(place()).toBe("scanning > journal");
    await settled();
    press("Назад");
    expect(document.activeElement).toBe(button("Предупреждения: 3 (показать)"));
  });
});
