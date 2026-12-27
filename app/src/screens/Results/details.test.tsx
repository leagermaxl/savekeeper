/** The panel with the details of a finding (SPEC-11 FR-11-05, FR-11-06, §4.10). */
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, test } from "vitest";

import type { FolderSummary } from "../../bindings";
import { applyLanguage } from "../../i18n";
import { useResultsStore } from "../../store/results";
import { refuse, settled } from "../../test-backend";
import { app, evidence, finding, report, stats } from "../../test-findings";
import {
  check,
  checked,
  expandAll,
  find,
  focused,
  focusRow,
  key,
  mockLayout,
  open,
  plain,
  press,
  row,
} from "./test-helpers";

beforeEach(() => {
  applyLanguage("ru");
  mockLayout();
});

const panel = () => screen.getByRole("complementary");
const isOpen = () => screen.queryByRole("complementary") !== null;
const title = () => within(panel()).getByRole("heading", { level: 2 }).textContent;
const text = () => plain(panel().textContent);
/** Opens the details of a finding with the keyboard. */
const details = (id: string) => {
  focusRow(id);
  key("Enter");
};

const summary: FolderSummary = {
  path: "{HOME}\\folder",
  total_bytes: 3000,
  file_count: 3,
  dir_count: 1,
  max_depth: 1,
  newest_mtime: null,
  oldest_mtime: null,
  ext_histogram: [
    { ext: "dat", count: 2, bytes: 2048 },
    { ext: "", count: 1, bytes: 100 },
  ],
  sample_names: ["secret-name.dat"],
  top_children: [{ name: "Big", bytes: 2048 } as FolderSummary["top_children"][number]],
  markers: ["config_like"],
  truncated: false,
};
const FOLDER = finding("folder", {
  category: "unknown",
  target: {
    kind: "file_set",
    root: "{HOME}\\folder",
    resolved: "C:\\Users\\Max\\folder",
    include: [],
    exclude: [],
  },
  app: app("obs", "OBS Studio"),
  evidence: [
    evidence({ kind: "user" }, { message_key: "evidence.user_added", confidence: 1 }),
    evidence(undefined, { message_args: { via: "Nested one" }, confidence: 0.55 }),
  ],
  stats: {
    ...stats(3000, "2026-11-02T10:00:00Z"),
    file_count: 3,
    cloud_only_files: 1,
    cloud_only_bytes: 1024,
    truncated: true,
  },
  sensitivity: "high",
  requires_elevation: true,
  score: {
    value: 0.42,
    components: { irreplaceability: 0.6, size_penalty: 0.1, adjustments: 0.05, value: 0.42 },
  },
  tags: ["below_threshold", "git-unsaved", "something-else"],
});
const REPORT = report([FOLDER, finding("other")], { unknown_summaries: [summary] });

describe("opening and closing", () => {
  test("Enter opens the details of a finding, Esc closes them and keeps the row", async () => {
    await open();
    expandAll();
    expect(isOpen()).toBe(false);
    details("hades");
    expect(title()).toBe("Hades");
    expect(focused()).toBe("hades");
    expect(row("hades").className).toContain("bg-selected");
    expect(screen.getByText("Открыты подробности: Hades. К ним ведёт клавиша Tab")).toBeTruthy();
    key("Escape");
    expect(isOpen()).toBe(false);
    expect(focused()).toBe("hades");
    expect(row("hades").className).not.toContain("bg-selected");
  });

  test("the panel follows the focus, also to a group", async () => {
    await open();
    expandAll();
    details("elden");
    key("ArrowDown");
    expect(title()).toBe("Hades");
    key("ArrowDown");
    expect(title()).toBe("Настройки программ");
    expect(text()).toContain("Выберите находку");
    // Enter still belongs to the group.
    key("Enter");
    expect(row("app_config").getAttribute("aria-expanded")).toBe("false");
    expect(isOpen()).toBe(true);
  });

  test("Esc inside the panel and the button lead back to the row", async () => {
    await open();
    expandAll();
    for (const close of [
      () => key("Escape"),
      () => fireEvent.click(document.activeElement as HTMLElement),
    ]) {
      details("hades");
      const button = within(panel()).getByRole("button", { name: "Закрыть подробности" });
      act(() => {
        button.focus();
      });
      close();
      expect(isOpen()).toBe(false);
      expect(focused()).toBe("hades");
    }
  });

  test("a click on a row opens them, a click on its checkbox does not", async () => {
    await open();
    expandAll();
    check("hades");
    expect(checked("hades")).toBe("true");
    expect(isOpen()).toBe(false);
    fireEvent.mouseDown(row("hades"));
    fireEvent.click(row("hades"));
    expect(title()).toBe("Hades");
    expect(focused()).toBe("hades");
  });

  test("Tab leads from the list to the details and then to the bottom bar", async () => {
    await open();
    expandAll();
    details("hades");
    const follows = (first: Element, second: Element) =>
      (first.compareDocumentPosition(second) & Node.DOCUMENT_POSITION_FOLLOWING) !== 0;
    expect(follows(row("hades"), panel())).toBe(true);
    expect(follows(panel(), screen.getByRole("button", { name: "К бэкапу" }))).toBe(true);
  });

  test("a search that hides everything leaves the panel without a finding", async () => {
    await open();
    expandAll();
    details("hades");
    find("zzzzzz");
    expect(title()).toBe("Подробности");
    key("Escape");
    expect(isOpen()).toBe(true);
  });
});

describe("what the panel says", () => {
  test("the parts are in their order, the score is folded", async () => {
    await open(REPORT);
    expandAll();
    details("folder");
    const headings = within(panel()).getAllByRole("heading", { level: 3 });
    expect(headings.map((it) => it.textContent)).toEqual([
      "Почему это важно",
      "Что внутри",
      "Где лежит",
      "Как посчитана оценка",
    ]);
    expect(within(panel()).queryByText("Незаменимость")).toBeNull();
  });

  test("the evidence with its source, the warnings, the numbers", async () => {
    await open(REPORT);
    expandAll();
    details("folder");
    for (const part of [
      "Не распознано · OBS Studio",
      "Вы добавили эту папку вручную",
      "Добавлено вами · уверенность 100 %",
      "Из вложенной находки «Nested one»",
      "Известные программы · уверенность 55 %",
      "пароли, ключи",
      "Нужны права администратора",
      "Размер2,9 КБ",
      "Файлов3",
      "Последнее изменение02.11.2026",
      "Только в облаке1 КБ",
      "Подсчитано не всё",
    ]) {
      expect(text()).toContain(part);
    }
  });

  test("the summary of an unknown folder, without the names of files", async () => {
    await open(REPORT);
    expandAll();
    details("folder");
    for (const part of ["В основном файлы настроек", ".dat22 КБ", "без расширения1100 Б", "Big2 КБ"]) {
      expect(text()).toContain(part);
    }
    expect(text()).not.toContain("secret-name");
    details("other");
    expect(within(panel()).queryByRole("button", { name: "Игнорировать" })).toBeNull();
    expect(text()).not.toContain("Файлы по типам");
  });

  test("the parts of the score and the tags", async () => {
    await open(REPORT);
    expandAll();
    details("folder");
    const button = within(panel()).getByRole("button", { name: "Как посчитана оценка" });
    fireEvent.click(button);
    expect(button.getAttribute("aria-expanded")).toBe("true");
    for (const part of [
      "Незаменимость0,6",
      "Штраф за размер-0,1",
      "Бонусы и штрафы+0,05",
      "Итоговая оценка0,42",
      "Недостаточно важно",
      "Есть несохранённая работа",
    ]) {
      expect(text()).toContain(part);
    }
    expect(text()).not.toContain("something-else");
    // For the next finding too.
    details("other");
    expect(text()).toContain("Итоговая оценка0,5");
  });

  test("many reasons of nested findings are folded", async () => {
    const nested = Array.from({ length: 8 }, (_, index) =>
      evidence(undefined, { message_args: { via: `Nested ${String(index)}` } }),
    );
    await open([finding("one", { evidence: [evidence(), ...nested] })]);
    expandAll();
    details("one");
    expect(text()).not.toContain("Nested 5");
    press("Показать ещё: 3");
    expect(text()).toContain("Nested 7");
  });

  test("the registry and an export have no folder", async () => {
    await open([
      finding("registry", {
        target: { kind: "registry", hive: "hkcu", key: "Software\\App", view: null } as never,
        stats: null,
      }),
      finding("wifi", { target: { kind: "system_export", exporter_id: "wifi", params: null }, stats: null }),
    ]);
    expandAll();
    details("registry");
    expect(text()).toContain("HKCU\\Software\\App");
    expect(text()).toContain("Размер станет известен во время бэкапа");
    expect(within(panel()).queryByRole("button", { name: "Открыть в Проводнике" })).toBeNull();
    details("wifi");
    expect(text()).toContain("Отдельной папки нет");
    expect(within(panel()).queryByRole("button", { name: "Открыть в Проводнике" })).toBeNull();
  });
});

describe("where it is", () => {
  test("both paths are there in full, Explorer gets the id only", async () => {
    const calls = await open(REPORT);
    expandAll();
    details("folder");
    expect(within(panel()).getByTitle("{HOME}\\folder").className).toContain("select-text");
    expect(within(panel()).getByText("C:\\Users\\Max\\folder").className).toContain("select-text");
    press("Открыть в Проводнике");
    await settled();
    expect(calls).toContainEqual(["open_path", { target: { kind: "finding", id: "folder" } }]);
  });

  test("a folder that is gone is told about under the button", async () => {
    await open(REPORT, { open_path: refuse("file_missing") });
    expandAll();
    details("folder");
    press("Открыть в Проводнике");
    const alert = await within(panel()).findByRole("alert");
    expect(plain(alert.textContent)).toContain("не найден");
  });
});

describe("0 serious problems of accessibility", () => {
  test("the panel with everything open", async () => {
    await open(REPORT);
    expandAll();
    details("folder");
    press("Как посчитана оценка");
    press("Игнорировать");
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Не показывать" })).toBeTruthy();
    });
    const { default: axe } = await import("axe-core");
    const { violations } = await axe.run(document.body, {
      rules: { "color-contrast": { enabled: false } },
    });
    const serious = violations.filter(
      ({ impact }) => impact === "serious" || impact === "critical",
    );
    expect(serious.map(({ id }) => id)).toEqual([]);
    expect(useResultsStore.getState().details).toBe(true);
  }, 30_000);
});
