/** «Add folder…» (SPEC-11 §4.13). */
import { act, fireEvent, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, test, vi } from "vitest";

import { forgetResults } from "../../api/results";
import type { CmdError, Finding, JobFinished } from "../../bindings";
import { applyLanguage } from "../../i18n";
import { useAppStore } from "../../store/app";
import { useResultsStore } from "../../store/results";
import { cmdError, end, JOB, refuse, settled, tellFolder, type Answers } from "../../test-backend";
import { evidence, finding, report } from "../../test-findings";
import {
  batch,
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
  openChanging,
  plain,
  press,
  row,
  search,
} from "./test-helpers";

beforeEach(() => {
  applyLanguage("ru");
  mockLayout();
  scrollIntoView.mockClear();
  Element.prototype.scrollIntoView = scrollIntoView;
});

const scrollIntoView = vi.fn();

const DIALOG = "plugin:dialog|open";
const ADD = "Добавить папку…";
const store = () => useResultsStore.getState();
const button = () => screen.getByRole("button", { name: ADD });
const NEW = finding("new", {
  title: "Projects",
  category: "user_files",
  default_selected: true,
  evidence: [evidence({ kind: "user" }, { message_key: "evidence.user_added" })],
});

/** The user will choose this folder. */
const setup = (findings?: Finding[], answers?: Answers) =>
  openChanging(findings, { [DIALOG]: "D:\\Projects", ...answers });

async function add() {
  // As a real click does.
  act(() => {
    button().focus();
  });
  press(ADD);
  await settled();
}

const finish = (outcome: JobFinished["outcome"], error: CmdError | null = null) =>
  end(outcome, error, { kind: "add_folder" });

describe("a folder is added", () => {
  test("a new one is in the list with the focus; the rest stays as the user has left it", async () => {
    const { calls, change } = await setup();
    act(() => {
      store().setSort("title");
      store().setGrouping("app");
    });
    expandAll();
    check("hades");
    await batch();
    await add();
    expect(calls).toContainEqual([DIALOG, { options: { directory: true, title: expect.any(String) as string } }]);
    expect(calls).toContainEqual(["add_user_finding", { path: "D:\\Projects" }]);
    expect(screen.getByText("Проверяем папку…")).toBeTruthy();
    expect(button().getAttribute("aria-disabled")).toBe("true");
    expect(useAppStore.getState().activeJob).toEqual({ id: JOB, kind: "add_folder" });

    // A click the backend has not got yet.
    check("ssh");
    const { opened, sort } = store();
    change([...FINDINGS, NEW], ["new"]);
    await tellFolder({ kind: "added", id: "new", also_selected: 0 });
    await finish("ok");
    await settled();
    expect(focused()).toBe("new");
    expect(checked("new")).toBe("true");
    expect(checked("hades")).toBe("true");
    expect(checked("ssh")).toBe("false");
    expect(store().grouping).toBe("app");
    expect(store().sort).toBe(sort);
    for (const it of opened) {
      expect(store().opened).toContain(it);
    }
    expect(screen.queryByText("Проверяем папку…")).toBeNull();
    expect(button().hasAttribute("aria-disabled")).toBe(false);
    expect(useAppStore.getState().activeJob).toBeUndefined();
  });

  test("a filter that shows it stays, another one goes away", async () => {
    const { change } = await setup();
    find("proj");
    await add();
    change([...FINDINGS, NEW], ["new"]);
    await tellFolder({ kind: "added", id: "new", also_selected: 0 });
    await settled();
    expect(search().value).toBe("proj");
    expect(focused()).toBe("new");
    expect(keys()).toEqual(["user_files", "new"]);

    find("hades");
    await finish("ok");
    await add();
    await tellFolder({ kind: "already_listed", id: "new" });
    await finish("ok");
    await settled();
    expect(search().value).toBe("");
    expect(focused()).toBe("new");
    expect(screen.getByText("Эта папка уже в списке, теперь она выбрана")).toBeTruthy();
  });

  test("findings inside it are selected too", async () => {
    const { change } = await setup();
    await add();
    change([...FINDINGS, NEW], ["new", "hades", "total"]);
    await tellFolder({ kind: "added", id: "new", also_selected: 2 });
    await finish("ok");
    await settled();
    expect(screen.getByText("Вместе с папкой выбрано находок внутри: 2")).toBeTruthy();
    press("Закрыть");
    expect(screen.queryByText(/Вместе с папкой/)).toBeNull();
    expect(focused()).toBe("new");
  });

  test("a part of a selected finding is not added: that one has the focus", async () => {
    const { count } = await setup();
    await add();
    await tellFolder({ kind: "already_included", parent: "elden" });
    await finish("ok");
    await settled();
    expect(screen.getByText("Уже входит в «ELDEN RING»")).toBeTruthy();
    expect(focused()).toBe("elden");
    expect(count("get_report")).toBe(1);
  });

  test("the focus is not taken from the search", async () => {
    const { change } = await setup();
    await add();
    act(() => {
      search().focus();
    });
    change([...FINDINGS, NEW], ["new"]);
    await tellFolder({ kind: "added", id: "new", also_selected: 0 });
    await settled();
    expect(document.activeElement).toBe(search());
    expect(store().focusedId).toBe("new");
    expect(row("new").getAttribute("tabindex")).toBe("0");
  });

  test("the first finding of an empty report", async () => {
    const { change } = await setup([]);
    expect(screen.getByText("Скан ничего не нашёл")).toBeTruthy();
    await add();
    change([NEW], ["new"]);
    await tellFolder({ kind: "added", id: "new", also_selected: 0 });
    await finish("ok");
    await settled();
    expect(focused()).toBe("new");
  });

  test("the user is on another screen when it is ready", async () => {
    const { change } = await setup();
    await add();
    act(() => {
      useAppStore.getState().go("journal");
    });
    await settled();
    change([...FINDINGS, NEW], ["new"]);
    await tellFolder({ kind: "added", id: "new", also_selected: 0 });
    await finish("ok");
    act(() => {
      useAppStore.getState().goBack();
    });
    await settled();
    expect(focused()).toBe("new");
  });
});

describe("the row is on the screen", () => {
  const MANY = [
    ...FINDINGS,
    ...Array.from({ length: 200 }, (_, index) => finding(`many${String(index)}`)),
  ];
  const scrolledTo = () =>
    scrollIntoView.mock.contexts.map((it) => (it as HTMLElement).dataset["key"]);

  test.each([
    { kind: "added", id: "new", also_selected: 0 },
    { kind: "already_listed", id: "new" },
    { kind: "already_included", parent: "new" },
  ] as const)("the focus was in the list: $kind", async (outcome) => {
    const listed = outcome.kind === "added" ? MANY : [...MANY, NEW];
    const { change } = await setup(listed);
    expandAll();
    await add();
    focusRow("elden");
    key("End");
    change([...MANY, NEW], ["new"]);
    scrollIntoView.mockClear();
    await tellFolder(outcome);
    await finish("ok");
    await settled();
    expect(focused()).toBe("new");
    expect(scrolledTo()).toEqual(["new"]);
  });

  test("the user is typing", async () => {
    const { change } = await setup(MANY);
    await add();
    act(() => {
      search().focus();
    });
    change([...MANY, NEW], ["new"]);
    scrollIntoView.mockClear();
    await tellFolder({ kind: "added", id: "new", also_selected: 0 });
    await settled();
    expect(document.activeElement).toBe(search());
    expect(scrolledTo()).toEqual(["new"]);
  });
});

describe("the user looks for another finding in the Journal meanwhile", () => {
  /** A folder is added while the Journal is open. */
  async function addFromJournal() {
    const it = await setup();
    await add();
    act(() => {
      useAppStore.getState().go("journal");
    });
    await settled();
    it.change([...FINDINGS, NEW], ["new"]);
    await tellFolder({ kind: "added", id: "new", also_selected: 0 });
    await finish("ok");
    return it;
  }

  test("that one has the focus", async () => {
    await addFromJournal();
    act(() => {
      store().reveal("hades");
      useAppStore.getState().go("results");
    });
    await settled();
    expect(focused()).toBe("hades");
    expandAll();
    expect(keys()).toContain("new");
    expect(store().wanted).toBeUndefined();
  });

  test("another report: only what the user has asked for is looked for there", async () => {
    await addFromJournal();
    expect(store().wanted).toEqual({ id: "new", added: true });
    act(() => {
      forgetResults();
    });
    expect(store().wanted).toBeUndefined();
    act(() => {
      store().reveal("hades");
      store().revealAdded("new");
      forgetResults();
      useAppStore.getState().go("results");
    });
    await settled();
    expect(focused()).toBe("hades");
  });
});

describe("a folder is not added", () => {
  test("the dialog is closed without a folder", async () => {
    const { count } = await setup(FINDINGS, { [DIALOG]: null });
    await add();
    expect(count("add_user_finding")).toBe(0);
    expect(button().hasAttribute("aria-disabled")).toBe(false);
  });

  test.each([
    ["folder_not_allowed", "Системный диск целиком"],
    ["busy", "Сейчас выполняется другая операция"],
  ])("`%s` is explained above the list", async (code, words) => {
    await setup(FINDINGS, { add_user_finding: refuse(code) });
    await add();
    expect(plain(screen.getByRole("alert").textContent)).toContain(words);
    expect(button().hasAttribute("aria-disabled")).toBe(false);
  });

  test("`folder_unreadable` comes at the end", async () => {
    await setup();
    await add();
    await finish("error", cmdError("folder_unreadable"));
    expect(plain(screen.getByRole("alert").textContent)).toContain("Папка не читается");
    // The next attempt starts without it.
    await add();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  test("an error with a record in the Journal is a message with a way there", async () => {
    await setup();
    await add();
    await finish("error", { ...cmdError("scan_internal"), journal_id: "action:1" });
    const alert = screen.getByRole("alert");
    expect(plain(alert.textContent)).toContain("Не удалось добавить папку");
    expect(within(alert).getByRole("button", { name: /журнал|Подробнее/i })).toBeTruthy();
  });

  test("«Cancel» stops the measuring", async () => {
    const { calls, count } = await setup();
    await add();
    press("Отмена");
    await settled();
    expect(calls).toContainEqual(["cancel_job", { job: JOB }]);
    await finish("cancelled");
    expect(screen.queryByText("Проверяем папку…")).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(count("get_report")).toBe(1);
  });

  test("the end comes before the answer", async () => {
    let answer: (job: string) => void = () => undefined;
    await setup(FINDINGS, {
      add_user_finding: () =>
        new Promise((resolve) => {
          answer = resolve;
        }),
    });
    await add();
    await finish("cancelled");
    answer(JOB);
    await settled();
    expect(button().hasAttribute("aria-disabled")).toBe(false);
    expect(useAppStore.getState().activeJob).toBeUndefined();
  });

  test.each(["scan", "backup"] as const)("not during a %s", async (kind) => {
    const { count } = await setup();
    act(() => {
      useAppStore.setState({ activeJob: { id: JOB, kind } });
    });
    expect(button().getAttribute("aria-disabled")).toBe("true");
    const description = "Недоступно, пока идёт скан или бэкап";
    expect(screen.getByRole("button", { name: ADD, description })).toBeTruthy();
    await add();
    expect(count(DIALOG)).toBe(0);
  });

  test("the list stays if the new one does not come", async () => {
    let broken = false;
    const dto = report(FINDINGS);
    await setup(FINDINGS, { get_report: () => (broken ? refuse("no_report")() : dto) });
    await add();
    broken = true;
    await tellFolder({ kind: "added", id: "new", also_selected: 0 });
    await finish("ok");
    await settled();
    expect(grid()).toBeTruthy();
    expect(plain(screen.getByRole("alert").textContent)).toContain("Не удалось обновить список");
  });
});

test("another report closes the panel and the message", async () => {
  await setup();
  expandAll();
  fireEvent.click(row("hades"));
  await add();
  await tellFolder({ kind: "already_included", parent: "elden" });
  await finish("ok");
  expect(screen.getByText(/Уже входит/)).toBeTruthy();
  await end("ok");
  await settled();
  expect(screen.queryByText(/Уже входит/)).toBeNull();
  expect(screen.queryByRole("complementary")).toBeNull();
});
