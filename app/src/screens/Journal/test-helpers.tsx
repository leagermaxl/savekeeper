/** Helpers of the tests of the Journal. */
import { act, fireEvent, render, screen } from "@testing-library/react";

import { App } from "../../App";
import type { JournalDto, JournalScan } from "../../bindings";
import { useAppStore } from "../../store/app";
import {
  backend,
  changeJournal,
  cmdError,
  detail,
  JOB,
  record,
  settled,
  type Answers,
} from "../../test-backend";

export const plain = (text: string | null | undefined) => (text ?? "").replace(/\s+/g, " ").trim();
export const button = (name: string | RegExp) => screen.getByRole("button", { name });
export const missing = (name: string | RegExp) => screen.queryByRole("button", { name }) === null;
export const press = (name: string | RegExp) => {
  fireEvent.click(button(name));
};
export const escape = () => fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
export const title = () => screen.getByRole("heading", { level: 1 });
export const sections = () => screen.queryAllByRole("heading", { level: 2 }).map((it) => it.textContent);
export const titles = () => screen.queryAllByRole("heading", { level: 3 }).map((it) => it.textContent);
export const item = (name: string) => {
  const it = screen.getByRole("heading", { level: 3, name }).closest("li");
  if (!it) {
    throw new Error(`${name} is not in a list`);
  }
  return it;
};
export const place = () => {
  const { screen: open, back } = useAppStore.getState();
  return [...back, open].join(" > ");
};

export const REPORT = {
  kind: "report",
  scan_id: JOB,
  finished_at: "2026-12-25T09:04:00Z",
  findings: 1342,
  reopened: false,
} satisfies JournalScan;
export const FAILED: JournalScan = { kind: "failed", error: cmdError("scan_environment") };

export const folders = record("folders_unread", {
  count: 14,
  details: [
    detail("heuristic.access_denied", {}, "{HOME}\\Documents\\Old"),
    detail("issue.scan.dirs_unreadable", { count: "3" }, "D:\\Archive\\2019"),
  ],
  details_total: 14,
});
export const drive = record("drive_missing", {
  details: [detail("issue.scan.drive_missing", { drive: "E" })],
  action: { kind: "rescan" },
});
export const ai = record("ai_incomplete", {
  section: "know",
  details: [detail("llm.no_api_key", {})],
  action: { kind: "settings", tab: "ai" },
});
export const cache = record("cache_reset", { section: "minor" });
export const failure = record("action_failed", {
  id: "action:17",
  section: "know",
  origin: "action",
  at: "2026-12-25T11:20:00Z",
  details: [detail("error.scan_internal", { error: "os error 5" })],
});

/** Opens the Journal over «Results», or `from`. */
export async function open(
  dto: JournalDto,
  { answers = {}, at, from = "results" }: { answers?: Answers; at?: string; from?: "scanning" | "results" } = {},
) {
  let now = dto;
  const calls = backend({ get_journal: () => now, ...answers });
  render(<App />);
  act(() => {
    useAppStore.getState().go(from);
    useAppStore.getState().openJournal(at);
  });
  await settled();
  return {
    calls,
    change: async (next: JournalDto) => {
      now = next;
      await changeJournal(next);
      await settled();
    },
  };
}
