import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, test } from "vitest";

import { applyLanguage } from "../../i18n";
import { useAppStore } from "../../store/app";
import { useJournalStore } from "../../store/journal";
import { useResultsStore } from "../../store/results";
import {
  cmdError,
  end,
  JOB,
  journal,
  record,
  refuse,
  settled,
} from "../../test-backend";
import { finding, report, selection, stats } from "../../test-findings";
import {
  attribute,
  batch,
  box,
  check,
  checked,
  expandAll,
  find,
  FINDINGS,
  focused,
  focusRow,
  grid,
  key,
  keys,
  mockLayout,
  open,
  plain,
  press,
  row,
  search,
  total,
  updates,
} from "./test-helpers";

beforeEach(() => {
  applyLanguage("ru");
  mockLayout();
});

const store = () => useResultsStore.getState();
const at = () => useAppStore.getState().screen;
const go = (to: "welcome" | "results") => {
  act(() => {
    useAppStore.getState().go(to);
  });
};

describe("states", () => {
  test("at first everything is closed; the numbers are there", async () => {
    await open();
    expect(keys()).toEqual(["game_save", "app_config", "credentials"]);
    expect(plain(row("app_config").textContent)).toContain("выбрано 3 из 4 · 300 Б");
    expect(total()).toBe("Выбрано: 5 находок · 1,4 КБ · 1 чувствительная");
    expect(document.activeElement).toBe(screen.getByRole("heading", { level: 1 }));
    expect(screen.queryByText(/Прошлый скан/)).toBeNull();
    expect(screen.queryByText(/Предупреждения скана/)).toBeNull();
  });

  test("loading is said only when it takes long", async () => {
    let answer: () => void = () => undefined;
    const dto = report(FINDINGS);
    const opened = open(dto, {
      get_report: () =>
        new Promise((resolve) => {
          answer = () => {
            resolve(dto);
          };
        }),
    });
    expect(screen.queryByText("Открываем результаты…")).toBeNull();
    expect(await screen.findByText("Открываем результаты…")).toBeTruthy();
    answer();
    await opened;
    expect(keys()).toHaveLength(3);
  });

  test("the report cannot be read", async () => {
    let broken = true;
    const dto = report(FINDINGS);
    await open(dto, { get_report: () => (broken ? refuse("report_unreadable")() : dto) });
    expect(screen.queryByRole("treegrid")).toBeNull();
    broken = false;
    press("Повторить");
    await settled();
    expect(keys()).toHaveLength(3);
  });

  test("0 findings: what may be wrong, the warnings and a way to change it", async () => {
    await open([], { get_journal: journal(REPORT_SCAN, [record("folders_unread")]) });
    expect(screen.getByRole("heading", { level: 2 }).textContent).toBe("Скан ничего не нашёл");
    expect(screen.getByRole("button", { name: "Предупреждения скана: 1" })).toBeTruthy();
    screen.getByRole("button", { name: "Настройки поиска" }).focus();
    press("Настройки поиска");
    const { screen: place, settingsTab, back } = useAppStore.getState();
    expect([place, settingsTab, back]).toEqual(["settings", "search", ["results"]]);
    act(() => {
      useAppStore.getState().goBack();
    });
    await settled();
    expect(document.activeElement?.textContent).toBe("Настройки поиска");
    press("Изменить, что искать");
    expect(at()).toBe("welcome");
  });

  test("nothing found: the button brings everything back and the list has the focus", async () => {
    await open();
    find("zzzzzz");
    expect(screen.getByText("Ничего не найдено")).toBeTruthy();
    press("Сбросить фильтры");
    expect(search().value).toBe("");
    expect(keys()).toHaveLength(3);
    expect(focused()).toBe("game_save");
  });

  test("a saved scan: its date and a new scan", async () => {
    await open(FINDINGS, { get_journal: journal({ ...REPORT_SCAN, reopened: true }) });
    expect(plain(screen.getByText(/^Прошлый скан от/).textContent)).toMatch(
      /^Прошлый скан от 25 декабря 2026/,
    );
    expect(screen.getByRole("button", { name: "Сканировать заново" })).toBeTruthy();
  });

  test("the warnings of the scan lead to the Journal and back to where the user was", async () => {
    await open(FINDINGS, {
      get_journal: journal(REPORT_SCAN, [record("folders_unread"), record("drive_missing")]),
    });
    expect(useJournalStore.getState().scanAttention).toBe(2);
    find("ha");
    focusRow("hades");
    const link = screen.getByRole("button", { name: "Предупреждения скана: 2" });
    link.focus();
    fireEvent.click(link);
    await settled();
    expect(at()).toBe("journal");
    key("Escape");
    await settled();
    expect(at()).toBe("results");
    expect(search().value).toBe("ha");
    expect(keys()).toEqual(["game_save", "hades"]);
    expect(store().focusedId).toBe("hades");
    expect(document.activeElement?.textContent).toBe("Предупреждения скана: 2");
  });

  test("a new scan: nothing is left of the old report", async () => {
    let dto = report(FINDINGS);
    await open(dto, { get_report: () => dto, get_selection: () => selection(dto) });
    find("ha");
    go("welcome");
    dto = report([finding("new")], { scan_id: JOB });
    act(() => {
      useAppStore.setState({ activeJob: { id: JOB, kind: "scan" } });
    });
    await end("ok");
    go("results");
    await settled();
    expect(search().value).toBe("");
    expect(keys()).toEqual(["app_config"]);
  });
});

const REPORT_SCAN = {
  kind: "report",
  scan_id: JOB,
  finished_at: "2026-12-25T09:04:00Z",
  findings: 9,
  reopened: false,
} as const;

describe("the selection", () => {
  test("a click: shown at once, sent a little later", async () => {
    const calls = await open();
    expandAll();
    check("hades");
    expect(checked("hades")).toBe("true");
    expect(total()).toBe("Выбрано: 6 находок · 1,9 КБ · 1 чувствительная");
    expect(checked("game_save")).toBe("true");
    check("ssh");
    expect(updates(calls)).toEqual([]);
    await batch();
    expect(updates(calls)).toEqual([
      [
        "update_selection",
        { changes: [{ id: "hades", selected: true }, { id: "ssh", selected: false }] },
      ],
    ]);
  });

  test("a click on a group takes neither the alternatives nor what a filter hides", async () => {
    await open();
    expandAll();
    check("app_config");
    expect(checked("app_config")).toBe("true");
    expect(checked("total")).toBe("true");
    expect(checked("bundle")).toBe("false");
    check("bundle");
    expect(checked("app_config")).toBe("true");
    find("keys");
    expect(plain(row("app_config").textContent)).toContain("ещё 5 скрыто фильтром");
    check("app_config");
    expect(checked("app_config")).toBe("false");
    act(() => {
      store().clearFilters();
    });
    expect(["total", "settings", "keys", "bundle"].map(checked)).toEqual([
      "true",
      "true",
      "false",
      "true",
    ]);
  });

  test("a part follows its parent, an alternative is a finding of its own", async () => {
    await open();
    expandAll();
    expect(plain(row("hosts").textContent)).toContain("входит в «Windows»");
    expect(plain(row("bundle").textContent)).toContain("другой способ сохранить «Windows»");
    expect([checked("hosts"), box("hosts").getAttribute("aria-disabled")]).toEqual(["true", "true"]);
    check("windows");
    expect([checked("hosts"), box("hosts").getAttribute("aria-disabled")]).toEqual(["false", null]);
    expect(plain(row("hosts").textContent)).not.toContain("входит в");
    check("hosts");
    expect([checked("windows"), checked("hosts")]).toEqual(["false", "true"]);
  });

  test("what is selected but hidden: the number and a way to it", async () => {
    await open();
    find("hades");
    expect(plain(screen.getByText(/скрыто фильтром/, { selector: "p" }).textContent)).toBe(
      "из них 5 скрыто фильтром Показать",
    );
    press("Показать");
    expect(keys()).toHaveLength(3);
    expect(focused()).toBe("game_save");
  });

  test("nothing is selected: «To backup» says why it does nothing", async () => {
    await open([finding("one")]);
    const button = screen.getByRole("button", { name: "К бэкапу" });
    expect(button.getAttribute("aria-disabled")).toBe("true");
    expect(document.getElementById(button.getAttribute("aria-describedby") ?? "")?.textContent).toBe(
      "Выберите хотя бы одну находку",
    );
    fireEvent.click(button);
    await settled();
    expect(at()).toBe("results");
  });

  test("«Reset» without changes of the user asks nothing", async () => {
    const calls = await open();
    press("Сбросить");
    await batch();
    expect(updates(calls)).toEqual([["reset_selection", {}]]);
  });

  test("«Reset» asks first, then brings back hidden findings too", async () => {
    const calls = await open();
    expandAll();
    check("hades");
    check("elden");
    find("ssh");
    press("Сбросить");
    expect(screen.getByRole("group", { name: /^Вернуть рекомендуемый выбор/ })).toBeTruthy();
    expect(document.activeElement?.textContent).toBe("Отмена");
    key("Escape");
    expect(document.activeElement?.textContent).toBe("Сбросить");
    expect(store().selected.has("hades")).toBe(true);
    press("Сбросить");
    press("Вернуть");
    expect(total()).toBe("Выбрано: 5 находок · 1,4 КБ · 1 чувствительная");
    await batch();
    expect(updates(calls).map(([command]) => command)).toEqual([
      "update_selection",
      "reset_selection",
    ]);
  });

  test("an error: the clicks are taken back, a message with the way to its record", async () => {
    const failure = { ...cmdError("internal"), journal_id: "action:3" };
    await open(FINDINGS, {
      update_selection: () => {
        // The backend rejects with this object, not with an Error.
        // eslint-disable-next-line @typescript-eslint/only-throw-error
        throw failure;
      },
    });
    expandAll();
    check("hades");
    await batch();
    expect(checked("hades")).toBe("false");
    const toast = screen.getByRole("alert");
    expect(toast.textContent).toContain("Не удалось изменить выбор");
    fireEvent.click(within(toast).getByRole("button", { name: "Подробнее" }));
    await settled();
    expect(at()).toBe("journal");
    expect(screen.queryByRole("alert")).toBeNull();
  });
});

describe("leaving the screen", () => {
  test("«To backup» waits for the last click", async () => {
    let answer: (it: unknown) => void = () => undefined;
    const calls = await open(FINDINGS, {
      update_selection: () =>
        new Promise((resolve) => {
          answer = resolve;
        }),
    });
    expandAll();
    check("hades");
    press("К бэкапу");
    await settled();
    expect(updates(calls)).toHaveLength(1);
    expect(at()).toBe("results");
    await act(async () => {
      answer(null);
      await Promise.resolve();
    });
    await waitFor(() => {
      expect(at()).toBe("backup-setup");
    });
  });

  test("the last click is not saved: the screen stays", async () => {
    await open(FINDINGS, { update_selection: refuse("internal") });
    expandAll();
    check("hades");
    press("К бэкапу");
    await batch();
    expect(at()).toBe("results");
    expect(screen.getByRole("alert")).toBeTruthy();
  });

  test("any other way out sends it at once", async () => {
    const calls = await open();
    expandAll();
    check("hades");
    go("welcome");
    await settled();
    expect(updates(calls)).toHaveLength(1);
    go("results");
    await settled();
    // The answer of the backend is what it has always been here; the open groups stay.
    expect(attribute("game_save", "expanded")).toBe("true");
  });
});

describe("«Worth checking»", () => {
  const REVIEWED = [
    ...FINDINGS,
    finding("what", { category: "unknown", title: "What", stats: stats(10), default_selected: true }),
  ];
  const pressed = (name: RegExp) =>
    screen.getByRole("button", { name }).getAttribute("aria-pressed");

  test("the numbers do not depend on filters, zeros are not shown", async () => {
    await open(REVIEWED);
    const block = screen.getByRole("group", { name: "Стоит проверить" });
    const buttons = () => within(block).getAllByRole("button").map((it) => plain(it.textContent));
    const all = [
      "Не распознано1 выбрано 1",
      "Нужны права1 выбрано 0",
      "Спорные1 выбрано 0",
    ];
    expect(buttons()).toEqual(all);
    find("ssh");
    expect(buttons()).toEqual(all);
    press(/^Спорные/);
    expect(search().value).toBe("");
    expect(keys()).toEqual(["game_save", "hades"]);
    // A finding does not leave the list when the user has decided.
    check("hades");
    expect(keys()).toEqual(["game_save", "hades"]);
    expect(buttons()[2]).toBe("Спорные1 выбрано 1");
  });

  test("one button at a time; a second click or any other filter releases it", async () => {
    await open(REVIEWED);
    press(/^Спорные/);
    press(/^Нужны права/);
    expect([pressed(/^Спорные/), pressed(/^Нужны права/)]).toEqual(["false", "true"]);
    press(/^Нужны права/);
    expect(keys()).toHaveLength(4);
    press(/^Спорные/);
    find("ssh");
    expect(pressed(/^Спорные/)).toBe("false");
    expect(keys()).toEqual(["credentials", "ssh"]);
  });

  test("nothing to check", async () => {
    await open([finding("one")]);
    expect(screen.getByText("Спорных находок нет")).toBeTruthy();
  });
});

describe("the list", () => {
  test("a search opens what it finds; after it everything is as before", async () => {
    await open();
    act(() => {
      const [group] = store().view?.tree.roots ?? [];
      if (group) {
        store().setOpen(group, true);
      }
    });
    const before = keys();
    find("ssh");
    expect(keys()).toEqual(["credentials", "ssh"]);
    fireEvent.click(row("credentials"));
    expect(keys()).toEqual(["credentials"]);
    find("");
    expect(keys()).toEqual(before);
  });

  test("typing is searched for after a pause", async () => {
    await open();
    fireEvent.change(search(), { target: { value: "ssh" } });
    expect(store().query).toBe("");
    await batch();
    expect(keys()).toEqual(["credentials", "ssh"]);
  });

  test("by programs", async () => {
    await open();
    fireEvent.change(screen.getByLabelText("Группы:"), { target: { value: "app" } });
    expect(keys()).toEqual(["app:code", "no_app"]);
    expect(plain(row("no_app").textContent)).toContain("Без программы");
  });

  test("the headers sort and say how", async () => {
    await open();
    expandAll();
    const header = (name: string) => within(grid()).getByRole("columnheader", { name });
    const saves = () => keys().slice(1, 3);
    fireEvent.click(within(header("Размер")).getByRole("button"));
    expect(header("Размер").getAttribute("aria-sort")).toBe("descending");
    expect(saves()).toEqual(["elden", "hades"]);
    fireEvent.click(within(header("Размер")).getByRole("button"));
    expect(header("Размер").getAttribute("aria-sort")).toBe("ascending");
    expect(saves()).toEqual(["hades", "elden"]);
    fireEvent.click(within(header("Название")).getByRole("button"));
    expect(header("Размер").getAttribute("aria-sort")).toBeNull();
    expect(saves()).toEqual(["elden", "hades"]);
  });

  test("the menu of the filters", async () => {
    await open();
    fireEvent.click(screen.getByRole("button", { name: "Фильтры" }));
    const menu = await screen.findByRole("dialog", { name: "Фильтры" });
    fireEvent.click(within(menu).getByLabelText("Выбранные"));
    fireEvent.change(within(menu).getByLabelText("Размер от, МБ"), { target: { value: "0,0005" } });
    expect(store().filters).toMatchObject({ onlySelected: true, minBytes: 524.288 });
    expect(keys()).toEqual(["game_save", "elden"]);
    fireEvent.change(within(menu).getByLabelText("Размер от, МБ"), { target: { value: "много" } });
    expect(within(menu).getByLabelText("Размер от, МБ").getAttribute("aria-invalid")).toBe("true");
    expect(store().filters.minBytes).toBeUndefined();
    fireEvent.click(within(menu).getByRole("button", { name: "Сбросить фильтры" }));
    expect(store().filters.onlySelected).toBe(false);
  });

  test("the language changes: the titles do too", async () => {
    await open([finding("one", { title: "ELDEN RING — heuristic.title.app_data" })]);
    expandAll();
    const text = () => plain(row("one").textContent);
    const ru = text();
    act(() => {
      applyLanguage("en");
    });
    expect(text()).toContain("ELDEN RING — app data");
    expect(ru).not.toBe(text());
  });
});
