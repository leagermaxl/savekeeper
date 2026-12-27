import { act, fireEvent, screen } from "@testing-library/react";
import { beforeEach, describe, expect, test } from "vitest";

import { applyLanguage } from "../../i18n";
import { useResultsStore } from "../../store/results";
import { JOB, journal, record } from "../../test-backend";
import { finding } from "../../test-findings";
import { check, expandAll, find, FINDINGS, mockLayout, open, press } from "./test-helpers";

beforeEach(() => {
  applyLanguage("ru");
  mockLayout();
});

describe("0 serious problems of accessibility", () => {
  // Contrast needs a layout: it is checked in Edge and by `styles/tokens.test.ts`.
  const problems = async () => {
    const { default: axe } = await import("axe-core");
    const { violations } = await axe.run(document.body, {
      rules: { "color-contrast": { enabled: false } },
    });
    return violations
      .filter(({ impact }) => impact === "serious" || impact === "critical")
      .map(({ id, nodes }) => `${id}: ${nodes.map((it) => it.html).join(" ")}`);
  };

  test("the list, the filters, the question and the message", async () => {
    await open(FINDINGS, {
      get_journal: journal({ kind: "report", scan_id: JOB, finished_at: "2026-12-25T09:04:00Z", findings: 9, reopened: true }, [record("drive_missing")]),
    });
    expandAll();
    expect(await problems()).toEqual([]);
    check("hades");
    press("Сбросить");
    act(() => {
      useResultsStore.setState({ grabFocus: true });
    });
    expect(await problems()).toEqual([]);
    fireEvent.click(screen.getByRole("button", { name: "Фильтры" }));
    await screen.findByRole("dialog");
    expect(await problems()).toEqual([]);
  }, 30_000);

  test("nothing found, nothing selected, no findings", async () => {
    await open([finding("one")]);
    find("zzzzzz");
    expect(await problems()).toEqual([]);
  }, 30_000);
});
