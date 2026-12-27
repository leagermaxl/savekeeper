/** Helpers of the tests of the backup settings. */
import { act, fireEvent, render, screen } from "@testing-library/react";

import { App } from "../../App";
import type {
  BackupEstimate,
  BackupOptionsDto,
  BackupTargetDto,
  DriveInfo,
  EstimateBlocker,
  EstimateWarning,
  Finding,
} from "../../bindings";
import { applyLanguage } from "../../i18n";
import { useAppStore } from "../../store/app";
import { backend, drive, selected, settled, type Answers } from "../../test-backend";

export const GB = 1024 ** 3;

export const plain = (text: string | null | undefined) => (text ?? "").replace(/\s+/g, " ").trim();
export const button = (name: string | RegExp) => screen.getByRole("button", { name });
export const missing = (name: string | RegExp) => screen.queryByRole("button", { name }) === null;
export const radio = (name: RegExp) => screen.getByRole<HTMLInputElement>("radio", { name });
export const box = (name: RegExp) => screen.getByRole<HTMLInputElement>("checkbox", { name });
export const focused = () => document.activeElement;
export const page = () => plain(document.body.textContent);
export const alerts = () => screen.queryAllByRole("alert").map((it) => plain(it.textContent));
/** What `aria-describedby` of an element says. */
export const about = (element: Element) =>
  plain(
    (element.getAttribute("aria-describedby") ?? "")
      .split(" ")
      .map((id) => document.getElementById(id)?.textContent ?? "")
      .join(" "),
  );

export async function press(name: string | RegExp) {
  fireEvent.click(button(name));
  await settled();
}
export async function choose(name: RegExp) {
  fireEvent.click(radio(name));
  await settled();
}
export const START = "Начать бэкап";
export const isDisabled = () => button(START).getAttribute("aria-disabled") === "true";

export function space(letter: string, free: number, more: Partial<DriveInfo> = {}): DriveInfo {
  return drive(letter, { total_bytes: 500 * GB, free_bytes: free * GB, ...more });
}

/** C: with Windows, D: on the same disk, E: is an external one. */
export const DRIVES = [
  space("C", 3, { disk_numbers: [0] }),
  space("D", 312, { label: "Data", disk_numbers: [0] }),
  space("E", 58, { label: "Backups", bus: "usb", fs: "exFAT", disk_numbers: [1] }),
];

export function estimate(
  blockers: EstimateBlocker[] = [],
  warnings: EstimateWarning[] = [],
): BackupEstimate {
  return {
    total_bytes: 5.8 * GB,
    file_count: 10,
    estimated_archive_bytes: 4.1 * GB,
    free_bytes: 58 * GB,
    fs_kind: { kind: "ex_fat" },
    largest_file_bytes: null,
    blockers,
    warnings,
  };
}

/** A report with these titles by id; `drivers` is the export of the drivers. */
export function findings(titles: Record<string, string>) {
  const list = Object.entries(titles).map(([id, title]) => ({
    id,
    title,
    target:
      id === "drivers"
        ? { kind: "system_export", exporter_id: "drivers", params: null }
        : { kind: "file" },
  }));
  return { findings: list as unknown as Finding[] };
}

export type Asked = { target: BackupTargetDto; options: BackupOptionsDto };

/** Opens the screen; `sensitive` findings are selected. */
export async function open(answers: Answers = {}, sensitive = 0) {
  applyLanguage("ru");
  const calls = backend({
    list_drives: DRIVES,
    get_selection: { changed: false, totals: { ...selected, sensitive_selected: sensitive } },
    estimate_size: ({ options }: { options: BackupOptionsDto }) => ({
      total_bytes: 5.8 * GB,
      file_count: 10,
      estimated_archive_bytes: 4.1 * GB,
      required_bytes: 9.1 * GB * (options.encrypt ? 2 : 1),
    }),
    estimate_backup: estimate(),
    ...answers,
  });
  render(<App />);
  act(() => {
    useAppStore.getState().go("backup-setup");
  });
  await settled();
  const asked = () =>
    calls.filter(([name]) => name === "estimate_backup").map(([, args]) => args as Asked);
  return { calls, asked };
}

export async function type(label: string, value: string) {
  fireEvent.change(screen.getByLabelText(label), { target: { value } });
  await settled();
}
