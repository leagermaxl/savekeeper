import { describe, expect, test } from "vitest";

import type { AppInfo, JournalScan, OsInfo } from "../../bindings";
import { cmdError, detail, JOB, journal, record } from "../../test-backend";
import { formatReport } from "./report-text";

const APP: AppInfo = {
  version: "0.3.0+ga1b2c3d",
  git_hash: "a1b2c3d",
  build_date: "2026-12-20",
  data_dir: "X:\\tools\\savekeeper-data",
  portable: true,
};
const OS: OsInfo = {
  product: "Windows 10 Pro",
  display_version: "22H2",
  build: "19045.5011",
  arch: "x86_64",
  ui_language: "ru-RU",
};
/** Local time, as on the screen. */
const at = (hour: number, minute: number) => new Date(2026, 11, 25, hour, minute).toISOString();
const SCAN: JournalScan = {
  kind: "report",
  scan_id: JOB,
  finished_at: at(12, 4),
  findings: 1342,
  reopened: false,
};

const denied = (n: number) => detail("heuristic.access_denied", {}, `D:\\${String(n)}`);
const lines = (text: string) => text.split("\n");

test("the example of SPEC-11 §4.17", () => {
  const folders = record("folders_unread", {
    count: 14,
    details: [
      detail("heuristic.access_denied", {}, "{HOME}\\Documents\\Old"),
      detail("issue.scan.dirs_unreadable", { count: "3" }, "D:\\Archive\\2019"),
    ],
    details_total: 14,
  });
  const failed = record("action_failed", {
    id: "action:17",
    section: "know",
    origin: "action",
    at: at(14, 20),
    details: [detail("error.config_save_failed", { error: "denied\r\n  by the system\n" })],
  });
  expect(lines(formatReport(journal(SCAN, [folders, failed]), APP, OS))).toEqual([
    "SaveKeeper 0.3.0 (a1b2c3d, 2026-12-20), portable",
    "Windows 10 Pro 19045.5011",
    "Scan: 2026-12-25 12:04, 1342 findings",
    "",
    "[lost] folders_unread, scan, 14",
    "  heuristic.access_denied | {HOME}\\Documents\\Old",
    "  issue.scan.dirs_unreadable | D:\\Archive\\2019 | count=3",
    "  +12 more",
    "[know] action_failed, action, 1, 14:20",
    "  config_save_failed | error=denied by the system",
  ]);
});

test.each<[JournalScan, string]>([
  [{ kind: "none" }, "none"],
  [{ kind: "running", job: JOB }, "running"],
  [{ kind: "failed", error: cmdError("scan_environment") }, "failed | scan_environment"],
])("the state of the scan: %j", (scan, text) => {
  expect(lines(formatReport(journal(scan), APP, OS))[2]).toBe(`Scan: ${text}`);
});

test("what is not known is said", () => {
  const unknown = record(null, { id: "scan:new.key", details: [detail("new.key", {})] });
  const text = formatReport(journal({ kind: "none" }, [unknown]), undefined, undefined);
  expect(lines(text)).toEqual([
    "SaveKeeper, unknown version",
    "Unknown version of Windows",
    "Scan: none",
    "",
    "[lost] new.key, scan, 1",
    "  new.key",
  ]);
});

test("a build with changes, not next to the program", () => {
  const app = { ...APP, version: "0.3.0+ga1b2c3d.dirty", portable: false };
  expect(lines(formatReport(journal({ kind: "none" }), app, OS))[0]).toBe(
    "SaveKeeper 0.3.0 (a1b2c3d.dirty, 2026-12-20), not portable",
  );
});

describe("limits", () => {
  test("twenty lines of a record", () => {
    const of = (count: number, total: number) => {
      const details = Array.from({ length: count }, (_, n) => denied(n));
      const all = record("folders_unread", { details, details_total: total });
      return lines(formatReport(journal(SCAN, [all]), APP, OS)).slice(5);
    };
    expect(of(20, 20)).toHaveLength(20);
    expect(of(21, 21).slice(19)).toEqual(["  heuristic.access_denied | D:\\19", "  +1 more"]);
    expect(of(100, 14_000)[20]).toBe("  +13980 more");
  });

  test("60 KB of the text, in whole lines", () => {
    // Two bytes for a letter.
    const long = detail("collector.failed", { error: "я".repeat(5_000) });
    const records = Array.from({ length: 10 }, () => record("search_failed", { details: [long] }));
    const text = formatReport(journal(SCAN, records), APP, OS);
    const bytes = new TextEncoder().encode(text).length;
    expect(bytes).toBeLessThanOrEqual(60 * 1024);
    expect(bytes).toBeGreaterThan(50 * 1024);
    expect(lines(text).at(-1)).toBe("truncated");
    expect(lines(text).filter((line) => line.includes("я"))).toHaveLength(6);
    for (const line of lines(text).filter((it) => it.includes("я"))) {
      expect(line).toHaveLength("  collector.failed | error=".length + 5_000);
    }
  });
});
