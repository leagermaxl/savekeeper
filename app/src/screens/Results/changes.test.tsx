/** What changes under the open screen: the report, the language, the groups. */
import { act, fireEvent, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, test } from "vitest";

import { openScan, rescan } from "../../api/mutations";
import { applyLanguage } from "../../i18n";
import { useAppStore } from "../../store/app";
import { useResultsStore } from "../../store/results";
import { end, JOB, settled } from "../../test-backend";
import { finding, report, selection } from "../../test-findings";
import {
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
  search,
} from "./test-helpers";

beforeEach(() => {
  applyLanguage("ru");
  mockLayout();
});

const store = () => useResultsStore.getState();

describe("another report while the screen is open", () => {
  const OLD = report(FINDINGS);
  const NEW = report([finding("new", { category: "credentials" })], { scan_id: JOB });
  /** The open report, and a command that answers when the test says so. */
  async function setup(command: string, result: unknown) {
    let dto = OLD;
    let answer: () => void = () => undefined;
    await open(OLD, {
      get_report: () => dto,
      get_selection: () => selection(dto),
      [command]: () =>
        new Promise((resolve) => {
          answer = () => {
            resolve(result);
          };
        }),
    });
    return {
      openNew: () => {
        dto = NEW;
      },
      answer: () => {
        answer();
      },
    };
  }

  test("a saved scan has been read after the user came back to the screen", async () => {
    const { openNew, answer } = await setup("load_scan", null);
    act(() => {
      useAppStore.getState().go("welcome");
    });
    const loading = openScan(JOB);
    await settled();
    act(() => {
      store().reveal("hades");
      useAppStore.getState().go("results");
    });
    await settled();
    expect(focused()).toBe("hades");
    openNew();
    answer();
    await act(() => loading);
    await settled();
    expect(keys()).toEqual(["credentials"]);
  });

  test("a scan from this screen ends before `start_scan` answers", async () => {
    const { openNew, answer } = await setup("start_scan", JOB);
    const starting = rescan();
    await settled();
    openNew();
    await end("ok");
    answer();
    await act(() => starting);
    await settled();
    expect(useAppStore.getState().screen).toBe("results");
    expect(keys()).toEqual(["credentials"]);
  });

  test("the old report comes after the new one is open: it is not shown", async () => {
    let dto = OLD;
    let answer: () => void = () => undefined;
    const opening = open(OLD, {
      get_selection: () => selection(dto),
      get_report: () => {
        const it = dto;
        return it === NEW
          ? it
          : new Promise((resolve) => {
              answer = () => {
                resolve(it);
              };
            });
      },
    });
    await screen.findByText("Открываем результаты…");
    dto = NEW;
    await end("ok");
    answer();
    await opening;
    expect(keys()).toEqual(["credentials"]);
  });
});

describe("the language changes", () => {
  test("the rows are in the new order at once", async () => {
    await open([
      finding("rights", { tags: ["needs_elevation"] }),
      finding("conflict", { tags: ["conflict"] }),
      finding("rule"),
    ]);
    expandAll();
    const header = within(grid()).getByRole("columnheader", { name: "Почему" });
    fireEvent.click(within(header).getByRole("button"));
    // Известные…, Источники…, Нужны…
    expect(keys().slice(1)).toEqual(["rule", "conflict", "rights"]);
    act(() => {
      applyLanguage("en");
    });
    // Known…, Needs…, Sources…
    expect(keys().slice(1)).toEqual(["rule", "rights", "conflict"]);
  });

  test("the search finds the titles of the new one", async () => {
    await open([
      finding("translated", { title: "X — heuristic.title.app_data" }),
      finding("named", { title: "app data", category: "user_files" }),
    ]);
    find("app data");
    expect(keys()).toEqual(["user_files", "named"]);
    act(() => {
      applyLanguage("en");
    });
    expect(keys()).toEqual(["app_config", "translated", "user_files", "named"]);
    expect(search().value).toBe("app data");
  });
});

describe("the row with the focus goes into a closed group: the group has the focus", () => {
  test("the search is cleared", async () => {
    await open();
    find("hosts");
    focusRow("hosts");
    key("/");
    key("Escape");
    key("Escape");
    expect(focused()).toBe("app_config");
    expect(store().focusedId).toBeUndefined();
  });

  test("the closest group that is open", async () => {
    await open();
    find("hosts");
    focusRow("hosts");
    const [, settings] = store().view?.tree.roots ?? [];
    useResultsStore.setState({ opened: new Set([settings?.key ?? ""]) });
    act(() => {
      store().clearFilters();
    });
    expect(focused()).toBe("windows");
  });

  test("other groups", async () => {
    await open();
    expandAll();
    focusRow("hades");
    act(() => {
      useResultsStore.setState({ opened: new Set() });
      store().setGrouping("app");
    });
    expect(focused()).toBe("no_app");
  });
});
