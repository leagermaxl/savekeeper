import { fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test } from "vitest";

import type { JournalDetailDto, JournalRecordDto } from "../../bindings";
import { applyLanguage } from "../../i18n";
import { useAppStore } from "../../store/app";
import { useResultsStore } from "../../store/results";
import { detail, JOB, journal, record, settled } from "../../test-backend";
import { report, selection } from "../../test-findings";
import { FINDINGS, focused, keys, mockLayout, search } from "../Results/test-helpers";
import { button, item, missing, open, press, REPORT, sections, titles } from "./test-helpers";

beforeEach(() => {
  applyLanguage("ru");
  mockLayout();
});

const answers = { get_report: report(FINDINGS), get_selection: selection(report(FINDINGS)) };
const about = (finding: string | null, path: string): JournalDetailDto => ({
  ...detail("issue.scan.dirs_unreadable", { count: "3" }, path),
  finding,
});
/** Opens the Journal with one record after the user has searched for something else. */
async function openWith(it: JournalRecordDto) {
  await open(journal(REPORT, [it]), { answers });
  expect([sections().length, titles().length]).toEqual([1, 1]);
  useResultsStore.getState().setQuery("elden");
}

test("a record about one finding: the search goes, the groups open, it gets the focus", async () => {
  await openWith(
    record("folders_unread", {
      details: [about("hosts", "D:\\Hosts")],
      action: { kind: "show_finding", id: "hosts" },
    }),
  );
  press(/^Показать в результатах/);
  await settled();
  expect(useAppStore.getState().screen).toBe("results");
  expect(search().value).toBe("");
  expect(focused()).toBe("hosts");
  expect(keys()).toContain("windows");
  // The other groups are as they were.
  expect(keys()).not.toContain("elden");
});

test("a record about several: every line has its button", async () => {
  await openWith(
    record("folders_unread", {
      count: 3,
      details: [about("ssh", "D:\\Keys"), about(null, "D:\\Nobody"), about("hades", "D:\\Hades")],
    }),
  );
  expect(missing(/^Показать в результатах/)).toBe(true);
  const heading = titles()[0] ?? "";
  fireEvent.click(item(heading).querySelector("button") as HTMLElement);
  const names = screen
    .getAllByRole("button", { name: /^Показать в результатах/ })
    .map((it) => it.getAttribute("aria-label"));
  expect(names).toHaveLength(2);
  expect(names[0]).toContain("D:\\Keys");
  expect(names[1]).toContain("D:\\Hades");
  fireEvent.click(button(names[1] ?? ""));
  await settled();
  expect(focused()).toBe("hades");
});

test("the results have not been open yet: the finding is shown when they are", async () => {
  await openWith(
    record("folders_unread", {
      details: [about("ssh", "D:\\Keys")],
      action: { kind: "show_finding", id: "ssh" },
    }),
  );
  useResultsStore.getState().close();
  press(/^Показать в результатах/);
  await settled();
  expect(focused()).toBe("ssh");
});

test("not during a scan: there are no results to open", async () => {
  useAppStore.setState({ activeJob: { id: JOB, kind: "scan" } });
  await open(
    journal({ kind: "running", job: JOB }, [
      record("folders_unread", {
        details: [about("ssh", "D:\\Keys")],
        action: { kind: "show_finding", id: "ssh" },
      }),
    ]),
    { answers },
  );
  expect(missing(/^Показать в результатах/)).toBe(true);
});
