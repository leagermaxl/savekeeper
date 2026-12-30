import { act, fireEvent, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, test } from "vitest";

import { setFolder } from "../../api/restore";
import type { RestoreWarningDto } from "../../bindings";
import { applyLanguage } from "../../i18n";
import { useAppStore } from "../../store/app";
import { refuse } from "../../test-backend";
import { box, checked, focusRow, focused, key, mockLayout, row } from "../Results/test-helpers";
import { actions, finding, homeless, plan } from "./test-helpers";
import { body, button, comeBack, expand, isOff, openPlan, pause, plain, press } from "./test-screen";

beforeEach(() => {
  applyLanguage("ru");
  sessionStorage.clear();
  mockLayout();
});

const restore = () => button("Восстановить");
const select = (index: number) => screen.getAllByRole<HTMLSelectElement>("combobox")[index];
const details = () => within(screen.getByRole("complementary"));

const elden = finding("elden", { title: "ELDEN RING" });
const hades = finding("hades", { title: "Hades" });
const replaced = finding("hades", {
  title: "Hades",
  strategy: "overwrite",
  conflicts: 2,
  actions: actions({ overwrite: 2, create: 1 }),
});

test("the title, the date and the computer; nothing is changed yet", async () => {
  await openPlan(plan([elden]));
  expect(body()).toContain(
    "Бэкап от 25 декабря 2026 г., компьютер DESKTOP-01. Пока ничего не изменено.",
  );
  expect(document.activeElement?.textContent).toBe("Что вернуть");
  expect(screen.queryByText("Сначала программы")).toBeNull();
});

describe("facts about the backup", () => {
  test.each<[string, RestoreWarningDto]>([
    [
      "Бэкап не прошёл проверку. Часть файлов может не восстановиться.",
      { kind: "incomplete_backup", status: "verify_failed" },
    ],
    ["При бэкапе сохранилось не всё.", { kind: "incomplete_backup", status: "complete_with_issues" }],
    ["Бэкап с другого компьютера: OLD-PC.", { kind: "different_machine", machine: "OLD-PC" }],
    [
      "Профиль назывался Max, теперь Maxim. Пути исправлены.",
      { kind: "different_user", old: "Max", new: "Maxim" },
    ],
    [
      "Раньше папки были в OneDrive, здесь он не настроен. Файлы вернутся в обычные папки.",
      { kind: "one_drive_missing" },
    ],
    ["Здесь папки в OneDrive. Файлы вернутся туда.", { kind: "one_drive_new" }],
    [
      "Диск D: сейчас другой. Проверьте, куда вернутся его файлы.",
      { kind: "different_drive_letter", drive: "D", now: "E" },
    ],
    [
      "Аккаунт Steam другой: файлы вернутся в 222.",
      { kind: "steam_account_changed", from: "111", to: "222" },
    ],
    [
      "Среди настроек есть команды, которые Windows может запускать: ELDEN RING. Восстанавливайте их, только если это ваш бэкап.",
      { kind: "starts_programs", findings: ["elden"] },
    ],
    ["На диске C: не хватает 1 ГБ.", { kind: "insufficient_space", drive: "C", missing: 1024 ** 3 }],
    [
      "Не хватает 1 ГБ: \\\\nas\\home.",
      { kind: "insufficient_space", drive: "\\\\nas\\home", missing: 1024 ** 3 },
    ],
  ])("%s", async (text, warning) => {
    await openPlan(plan([elden], { warnings: [warning] }));
    expect(body()).toContain(text);
  });

  test("many findings with commands are not all named", async () => {
    const many = Array.from({ length: 8 }, (_, index) => finding(`f${String(index)}`));
    const findings = many.map(({ id }) => id);
    await openPlan(plan(many, { warnings: [{ kind: "starts_programs", findings }] }));
    expect(body()).toContain("f0, f1, f2, f3, f4 и ещё 3.");
  });
});

test("titles of the backup are plain text", async () => {
  await openPlan(plan([finding("a", { title: "<img src=x> {{count}} $t(x)" })]));
  expand();
  expect(document.querySelector("img")).toBeNull();
  expect(row("a").textContent).toContain("<img src=x> {{count}} $t(x)");
});

test("strategies for all and for one finding", async () => {
  const { asked } = await openPlan(plan([elden, hades]));
  expect([...(select(0)?.options ?? [])].map((it) => it.text)).toEqual([
    "Оставить как есть",
    "Заменить, старый сохранить",
    "Заменить, если в бэкапе новее",
    "Сохранить оба",
  ]);
  expect(asked().strategy).toBe("skip");
  for (const strategy of ["overwrite", "newer_wins", "rename"]) {
    fireEvent.change(select(0) as Element, { target: { value: strategy } });
    await pause();
    expect(asked().strategy).toBe(strategy);
  }

  expand();
  fireEvent.click(row("hades"));
  const own = details().getByRole<HTMLSelectElement>("combobox");
  expect(own.selectedOptions[0]?.text).toBe("Как для всех: Сохранить оба");
  fireEvent.change(own, { target: { value: "skip" } });
  await pause();
  expect(asked()).toMatchObject({
    strategy: "rename",
    strategies: [{ id: "hades", strategy: "skip" }],
  });
  fireEvent.change(own, { target: { value: "" } });
  await pause();
  expect(asked().strategies).toEqual([]);
});

describe("the tree", () => {
  test("everything that can go back is marked, and a mark leads to one new plan", async () => {
    const { asked, count } = await openPlan(plan([elden, hades, homeless("shots")]));
    expand();
    expect(checked("elden")).toBe("true");
    expect(checked("shots")).toBe("false");
    expect(box("shots").getAttribute("aria-disabled")).toBe("true");
    expect(plain(row("game_save").textContent)).toContain("выбрано 2 из 2");
    expect(body()).toContain("Вернётся: 2 находки · 8 МБ");
    expect(asked().excluded).toEqual([]);

    focusRow("elden");
    key(" ");
    // At once, without an answer of Rust.
    expect(checked("elden")).toBe("false");
    expect(body()).toContain("Вернётся: 1 находка · 4 МБ");
    expect(isOff(restore())).toBe(true);
    fireEvent.click(box("hades"));
    await pause();
    expect(count("restore_plan")).toBe(2);
    expect(asked().excluded).toEqual(["elden", "hades"]);
    expect(isOff(restore())).toBe(true);
    expect(body()).toContain("Выберите, что вернуть");
  });

  test("keys of «Results»", async () => {
    await openPlan(plan([elden, hades]));
    focusRow("game_save");
    key("ArrowRight");
    key("ArrowRight");
    expect(focused()).toBe("elden");
    key("End");
    expect(focused()).toBe("hades");
    key("Enter");
    expect(details().getByRole("heading", { level: 2 }).textContent).toBe("Hades");
    key("Escape");
    expect(screen.queryByRole("complementary")).toBeNull();
    expect(focused()).toBe("hades");
    key("ArrowLeft");
    expect(focused()).toBe("game_save");
  });

  test("an answer that comes too late is not shown", async () => {
    const answers: ((made: unknown) => void)[] = [];
    let slow = false;
    await openPlan(() =>
      slow ? new Promise((resolve) => answers.push(resolve)) : plan([elden, hades]),
    );
    slow = true;
    expand();
    fireEvent.click(box("elden"));
    await pause();
    fireEvent.click(box("hades"));
    await pause();
    expect(answers).toHaveLength(2);
    await act(async () => {
      answers[1]?.(plan([elden, hades], { wifi: { networks: [], adapter: false } }));
      await Promise.resolve();
      answers[0]?.(plan([elden]));
      await Promise.resolve();
    });
    expect(body()).toContain("На этом компьютере нет Wi-Fi");
    expect(row("hades")).toBeTruthy();
  });

  test("a plan that was replaced says nothing, another error can be tried again", async () => {
    let answer: () => unknown = () => plan([elden]);
    const { count } = await openPlan(() => answer());
    expand();
    answer = refuse("cancelled");
    fireEvent.click(box("elden"));
    await pause();
    expect(screen.queryByRole("alert")).toBeNull();
    answer = refuse("busy");
    fireEvent.click(box("elden"));
    await pause();
    expect(screen.queryByRole("alert")).not.toBeNull();
    expect(isOff(restore())).toBe(true);
    answer = () => plan([elden]);
    const before = count("restore_plan");
    await press("Повторить");
    expect(count("restore_plan")).toBe(before + 1);
    expect(screen.queryByRole("alert")).toBeNull();
    expect(isOff(restore())).toBe(false);
  });
});

describe("filters", () => {
  const running: RestoreWarningDto = { kind: "running_app", app: "Chrome", findings: ["elden"] };

  test("each one shows its findings and is hidden without any", async () => {
    await openPlan(plan([elden, replaced, homeless("shots")], { warnings: [running] }));
    const shown = (name: string) => {
      fireEvent.click(button(name));
      expect(button(name).getAttribute("aria-pressed")).toBe("true");
      return ["elden", "hades", "shots"].filter((id) =>
        document.querySelector(`[data-key="${id}"]`),
      );
    };
    expect(shown("Некуда вернуть: 1")).toEqual(["shots"]);
    expect(shown("Уже есть другие файлы: 1")).toEqual(["hades"]);
    expect(shown("Закройте: Chrome")).toEqual(["elden"]);
  });

  test("none without a reason", async () => {
    await openPlan(plan([elden]));
    expect(screen.queryByRole("group", { name: "Что требует внимания" })).toBeNull();
    expect(screen.queryByRole("button", { name: /Некуда вернуть/ })).toBeNull();
  });

  test("«Put on the desktop» is about all findings without a place", async () => {
    let made = plan([elden, homeless("a.b"), homeless("shots")]);
    const { asked } = await openPlan(() => made);
    expect(screen.queryByRole("button", { name: "Сложить на рабочий стол" })).toBeNull();
    fireEvent.click(button("Некуда вернуть: 2"));
    made = plan([elden, finding("a.b"), finding("shots")]);
    fireEvent.click(button("Сложить на рабочий стол"));
    await pause();
    expect(asked().to_desktop).toEqual([
      { id: "a.b", name: "a.b" },
      { id: "shots", name: "shots" },
    ]);
    // Nothing is left for the filter, and the focus is in the tree.
    expect(screen.queryByRole("button", { name: /Некуда вернуть/ })).toBeNull();
    expect(focused()).toBeDefined();
    expect(body()).toContain("Вернётся: 3 находки");
  });

  test("the program was closed: the user is back in the window", async () => {
    let made = plan([elden], { warnings: [running] });
    await openPlan(() => made);
    made = plan([elden]);
    await comeBack();
    await pause();
    expect(screen.queryByRole("button", { name: "Закройте: Chrome" })).toBeNull();
  });
});

describe("details", () => {
  test("the place, another folder and the way back", async () => {
    const { asked, sent } = await openPlan(plan([elden, homeless("shots")]), {
      "plugin:dialog|open": "D:\\Here",
    });
    expand();
    fireEvent.click(row("elden"));
    expect(details().getByText("C:\\Users\\Max\\elden")).toBeTruthy();
    fireEvent.click(row("shots"));
    expect(details().getByText("Steam — не установлена")).toBeTruthy();
    fireEvent.click(details().getByRole("button", { name: "Другая папка…" }));
    await pause();
    expect(sent("plugin:dialog|open")).toMatchObject([
      { options: { directory: true, defaultPath: "D:\\Games" } },
    ]);
    expect(asked().folders).toEqual([{ id: "shots", folder: "D:\\Here" }]);
    fireEvent.click(details().getByRole("button", { name: "Вернуть прежнюю папку" }));
    await pause();
    expect(asked().folders).toEqual([]);
  });

  test("«Choose folder…» in the row", async () => {
    const { asked } = await openPlan(plan([homeless("shots")]), {
      "plugin:dialog|open": "D:\\Here",
    });
    expand();
    fireEvent.click(within(row("shots")).getByRole("button", { name: "Выбрать папку…" }));
    await pause();
    expect(asked().folders).toEqual([{ id: "shots", folder: "D:\\Here" }]);
    expect(screen.queryByRole("complementary")).toBeNull();
  });

  test("the files that are there, with both dates, page by page", async () => {
    const file = (index: number) => ({
      target: `C:\\Users\\Max\\hades\\Profile${String(index)}.sav`,
      kind: index === 0 ? "target_newer" : "identical",
      action: { kind: "overwrite" },
      saved_at: "2026-12-20T10:00:00",
      existing_at: "2026-12-26T11:00:00",
    });
    const { sent } = await openPlan(plan([replaced]), {
      restore_conflicts: (args: unknown) => {
        const { offset } = args as { offset: number };
        return Array.from({ length: offset === 0 ? 100 : 2 }, (_, index) => file(offset + index));
      },
    });
    expand();
    fireEvent.click(row("hades"));
    await pause();
    const items = () => details().getAllByRole("listitem");
    expect(items()).toHaveLength(100);
    expect(plain(items()[0]?.textContent)).toMatch(
      /^Profile0\.sav ?В бэкапе: 20 декабря 2026.*10:00 ?Здесь: 26 декабря 2026.*11:00 ?Заменится, старый сохранится$/,
    );
    expect(items()[1]?.textContent).toContain("Такой же, уже на месте");
    await press("Показать ещё");
    expect(items()).toHaveLength(102);
    expect(sent("restore_conflicts")).toEqual([
      { id: "hades", offset: 0, limit: 100 },
      { id: "hades", offset: 100, limit: 100 },
    ]);
    expect(screen.queryByRole("button", { name: "Показать ещё" })).toBeNull();
  });

  test("a registry key has neither a folder nor files", async () => {
    const registry = { key: "HKCU\\Software\\7-Zip", exists: true };
    await openPlan(plan([finding("zip", { is_registry: true, registry, target: null, actions: actions({}) })]));
    expand();
    fireEvent.click(row("zip"));
    expect(details().getByText("HKCU\\Software\\7-Zip")).toBeTruthy();
    expect(details().queryByRole("button", { name: "Другая папка…" })).toBeNull();
    expect(details().queryByRole("combobox")).toBeNull();
    expect(isOff(restore())).toBe(false);
  });
});

describe("a registry key that cannot go back has no folder either", () => {
  test.each([
    ["of another user", { status: { kind: "blocked", reason: "foreign_hive" } as const }],
    ["not saved", { status: { kind: "ready" } as const }],
  ])("%s", async (_, status) => {
    const key = finding("key", {
      ...status,
      restorable: false,
      target: null,
      is_registry: true,
      actions: actions({}),
    });
    await openPlan(plan([elden, key]));
    expand();
    fireEvent.click(row("key"));
    expect(details().queryByRole("button", { name: "Другая папка…" })).toBeNull();
    expect(details().queryByRole("combobox")).toBeNull();
    // Even if a folder was picked for it, there is nothing the user could do.
    act(() => {
      setFolder("key", "D:\\Here");
    });
    await pause();
    expect(screen.queryByRole("button", { name: /Некуда вернуть/ })).toBeNull();
    expect(within(row("key")).queryByRole("button")).toBeNull();
  });
});

describe("Wi-Fi, drivers and what is not restored", () => {
  const network = (name: string, more = {}) => ({ name, exists: false, damaged: false, ...more });
  const check = (name: RegExp) => screen.getByRole<HTMLInputElement>("checkbox", { name });

  test("Wi-Fi is marked, drivers are not", async () => {
    const networks = [network("a"), network("b", { exists: true }), network("c")];
    await openPlan(
      plan([], { wifi: { networks, adapter: true }, drivers: { packages: 18, bytes: 1 } }),
    );
    expect(check(/^Wi-Fi: 3 сети ?· уже есть здесь: 1/).checked).toBe(true);
    const drivers = check(/^Драйверы: 18 ?· Нужны.*Windows спросит разрешение/);
    expect(drivers.checked).toBe(false);
    expect(isOff(restore())).toBe(false);
    fireEvent.click(drivers);
    expect(body()).toContain("Вернётся: Wi-Fi · драйверы");
    fireEvent.click(drivers);
    fireEvent.click(check(/^Wi-Fi/));
    expect(body()).toContain("Выберите, что вернуть");
  });

  test("no adapter, or nothing to add", async () => {
    await openPlan(plan([elden], { wifi: { networks: [network("a")], adapter: false } }));
    expect(check(/^Wi-Fi: 1 сеть ?· На этом компьютере нет Wi-Fi/).disabled).toBe(true);
    expect(check(/^Wi-Fi/).checked).toBe(false);
  });

  test("what the backup was made without, and what is for the user", async () => {
    await openPlan(
      plan([elden], {
        unsaved: [
          { exporter_id: "wifi", reason: "elevation_denied" },
          { exporter_id: "drivers", reason: "unavailable" },
        ],
        by_hand: [{ title: "hosts", folder: "system/hosts", problem: null }],
      }),
    );
    expect(body()).toContain("Сети Wi-Fi — не сохранено: не было прав администратора");
    expect(body()).not.toContain("сохранять было нечего");
    await press("Вернуть вручную: 1");
    expect(body()).toContain("hosts — system/hosts");
  });
});

describe("«Restore»", () => {
  const question = /Заменить файлов: 2\? Старые сохранятся в C:\\\.savekeeper-restore-backup/;

  test("asks before it replaces files", async () => {
    await openPlan(plan([elden, replaced]));
    await press("Восстановить");
    expect(screen.getByRole("group", { name: question })).toBeTruthy();
    expect(document.activeElement).toBe(button("Отмена"));
    await press("Отмена");
    expect(document.activeElement).toBe(restore());
    await press("Восстановить");
    // Another choice makes another question.
    fireEvent.change(select(0) as Element, { target: { value: "rename" } });
    expect(screen.queryByRole("group", { name: question })).toBeNull();
    await pause();
    await press("Восстановить");
    await press("Заменить и восстановить");
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Восстанавливаем");
    await press("Назад");
    expect(body()).toContain("Что вернуть");
  });

  test("goes on at once if nothing is replaced", async () => {
    await openPlan(plan([elden]));
    await press("Восстановить");
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Восстанавливаем");
  });

  test.each([
    [
      "Не хватает места: снимите часть находок",
      plan([elden], { warnings: [{ kind: "insufficient_space", drive: "C", missing: 1 }] }),
    ],
    [
      "Возвращать нечего: выбранное уже есть на компьютере",
      plan([finding("elden", { actions: actions({ identical: 3 }) })]),
    ],
    ["Выберите, что вернуть", plan([homeless("shots")])],
  ])("is off: %s", async (reason, made) => {
    await openPlan(made);
    expect(isOff(restore())).toBe(true);
    const about = document.getElementById(restore().getAttribute("aria-describedby") ?? "");
    expect(about?.textContent).toBe(reason);
    await press("Восстановить");
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Что вернуть");
  });
});

test("the Journal and back: the backup stays open", async () => {
  const { count } = await openPlan(plan([elden]));
  act(() => {
    useAppStore.getState().openJournal();
  });
  await pause();
  act(() => {
    useAppStore.getState().goBack();
  });
  await pause();
  expect(body()).toContain("Что вернуть");
  expect(count("restore_close")).toBe(0);
});
