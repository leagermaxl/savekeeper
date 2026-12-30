import { mockIPC } from "@tauri-apps/api/mocks";
import { act } from "@testing-library/react";

import { queryClient } from "./api/queries";
import {
  events,
  type CloseKind,
  type CloudConfirmationDto,
  type CmdError,
  type Config,
  type DriveInfo,
  type JobFinished,
  type JournalChanged,
  type JournalDetailDto,
  type JournalDto,
  type JournalKind,
  type JournalRecordDto,
  type JournalScan,
  type LlmHealth,
  type ManifestOutcome,
  type ScanProgressDto,
  type SelectionTotals,
  type SettingsDto,
  type StartInfoDto,
  type UserFindingOutcome,
} from "./bindings";
import { report, selection } from "./test-findings";

/** Answers of the commands by their names in Rust; a function gets the arguments. */
export type Answers = Record<string, unknown>;

export const JOB = "11111111-0000-4000-8000-000000000001";

export const info: StartInfoDto = {
  machine_name: "DESKTOP-01",
  user_name: "Max",
  is_elevated: false,
  system_drive: "C",
  extra_roots: 0,
  cloud_key: false,
  data_dir_warning: null,
};

/** An empty selection. */
export const selected: SelectionTotals = {
  selected_count: 0,
  selected_bytes: 0,
  sensitive_selected: 0,
  elevation_needed: 0,
};

/** The part of the config the pages read. */
export function config(mode: Config["llm"]["mode"] = "off", allDrives = true): Config {
  return {
    ui: { language: "auto", theme: "system" },
    backup: { format: "zip", compression_level: 6, encrypt: false, verify: true },
    scan: { extra_roots: [], exclude_globs: [], ignored_templates: [] as string[] },
    games: { auto_update: true, update_interval_hours: 168 },
    llm: {
      mode,
      local: { kind: "ollama", endpoint: "http://127.0.0.1:11434", model: "qwen2.5:7b-instruct" },
      cloud: { kind: "anthropic", model: "claude-haiku-4-5" },
      allow_content_peek: false,
      allow_content_peek_cloud: false,
      confirm_cloud_each_scan: true,
    },
    heuristics: { usr: { scan_all_fixed_drives: allDrives } },
  } as unknown as Config;
}

/** Settings of a program on a flash drive. */
export function settings(more: Partial<SettingsDto> = {}): SettingsDto {
  return {
    config: config(),
    excludes: [],
    api_key: { kind: "none" },
    local_endpoint: { is_local: true, encrypted: false },
    file: { kind: "ok" },
    config_path: "E:\\Tools\\savekeeper.config.json",
    data_dir: "E:\\Tools\\savekeeper-data",
    portable: true,
    data_dir_warning: null,
    ...more,
  };
}

export function drive(letter: string, more: Partial<DriveInfo> = {}): DriveInfo {
  return {
    letter,
    kind: "fixed",
    media: "ssd",
    fs: "NTFS",
    label: null,
    volume_serial: letter.charCodeAt(0),
    total_bytes: 1,
    free_bytes: 1,
    bus: "internal",
    disk_numbers: [],
    ...more,
  };
}

export const health: LlmHealth = {
  mode: "local",
  status: "ok",
  provider: "ollama",
  model: "m",
  is_local: true,
  latency_ms: 1,
  server_version: null,
  pull_command: null,
  error: null,
};

export function cmdError(code: string): CmdError {
  return { code, message_key: `error.${code}`, args: {}, journal_id: null };
}

/** The first snapshot of a scan of everything without AI. */
export function snapshot(more: Partial<ScanProgressDto> = {}): ScanProgressDto {
  return {
    job: JOB,
    state: { kind: "running" },
    stages: [
      { stage: "known", status: "running", done: null, total: null, current: null },
      { stage: "folders", status: "pending", done: null, total: null, current: null },
      { stage: "sizes", status: "pending", done: null, total: null, current: null },
    ],
    known: { rules: true, games: true, system: true, heuristics: true },
    found: null,
    elapsed_ms: 0,
    slow: false,
    ...more,
  };
}

export function detail(
  message_key: string,
  args: Record<string, string>,
  path: string | null = null,
): JournalDetailDto {
  return { message_key, args, path, finding: null };
}

/** A record of the scan in the first section, with one message. */
export function record(
  kind: JournalKind | null,
  more: Partial<JournalRecordDto> = {},
): JournalRecordDto {
  const details = more.details ?? [];
  return {
    id: `scan:${String(kind)}`,
    section: "lost",
    origin: "scan",
    kind,
    source: null,
    at: null,
    count: 1,
    details,
    details_total: details.length,
    action: null,
    ...more,
  };
}

export function journal(scan: JournalScan, records: JournalRecordDto[] = []): JournalDto {
  const attention = (wanted: JournalRecordDto["origin"]) =>
    records.filter(({ origin, section }) => origin === wanted && section !== "minor").length;
  return {
    scan,
    scan_attention: attention("scan"),
    backup_attention: attention("backup"),
    records,
  };
}

/**
 * A backend with two internal drives and without scans. Returns the calls: the name of the
 * command and its arguments.
 */
export function backend(answers: Answers = {}): [command: string, args: unknown][] {
  const all: Answers = {
    app_info: {
      info: {
        version: "0.1.0+g1a2b3c4d",
        git_hash: "1a2b3c4d",
        build_date: "2026-12-26",
        portable: true,
      },
      links: {},
    },
    get_scan_progress: null,
    get_cloud_confirmation: null,
    get_journal: journal({ kind: "none" }),
    get_environment: { os: { product: "Windows 10 Pro", build: "19045.5011" } },
    get_report: report([]),
    get_selection: selection(report([])),
    get_start_info: info,
    get_config: config(),
    list_drives: [drive("C", { label: "Windows" }), drive("D", { label: "Data" })],
    list_recent_scans: [],
    llm_health_check: health,
    start_scan: JOB,
    cancel_job: null,
    load_scan: null,
    get_settings: settings(),
    check_extra_roots: [],
    get_manifest_info: { games: 19342, checked_at: "2026-12-20T09:00:00Z", embedded_date: null },
    open_path: null,
    default_backup_name: "SaveKeeper-DESKTOP-01-20260928-1430",
    get_running_apps: [],
    estimate_size: { total_bytes: 0, file_count: 0, estimated_archive_bytes: 0, required_bytes: 0 },
    add_user_finding: JOB,
    ignore_unknown: null,
    close_request_shown: null,
    confirm_close: null,
    clear_taskbar_error: null,
    find_backups: [],
    get_restore_state: null,
    restore_close: null,
    ...answers,
  };
  const calls: [string, unknown][] = [];
  mockIPC(
    (command, args) => {
      calls.push([command, args]);
      if (!(command in all)) {
        throw new Error(`no answer for ${command}`);
      }
      const answer = all[command];
      return typeof answer === "function" ? (answer as (args: unknown) => unknown)(args) : answer;
    },
    { shouldMockEvents: true },
  );
  return calls;
}

/** An answer that rejects like a command of Rust; `journal_id` is its record in the Journal. */
export function refuse(code: string, journal_id: string | null = null) {
  return () => {
    // The backend rejects with this object, not with an Error.
    // eslint-disable-next-line @typescript-eslint/only-throw-error
    throw { ...cmdError(code), journal_id };
  };
}

/** Rust sends a snapshot. */
export async function send(progress: ScanProgressDto): Promise<void> {
  await act(() => events.skScanProgress.emit(progress));
}

/** What a scan wants to send. */
export function question(more: Partial<CloudConfirmationDto> = {}): CloudConfirmationDto {
  return {
    job: JOB,
    provider: "anthropic",
    model: "claude-haiku-4-5",
    host: "api.anthropic.com",
    item_count: 143,
    peek_count: 0,
    total_bytes: 212 * 1024,
    est_cost_usd: 0.04,
    sample: [{ id: "0123456789abcdef", summary: { path: "{LOCALAPPDATA}/Strange" } }],
    can_remember: true,
    ...more,
  };
}

/** Rust asks about the cloud. */
export async function askCloud(confirmation = question()): Promise<void> {
  await act(() => events.skCloudConfirmation.emit({ confirmation }));
}

/** Rust tells about a change of the Journal. */
export async function changeJournal(change: JournalChanged): Promise<void> {
  const { scan_attention, backup_attention } = change;
  await act(() => events.skJournalChanged.emit({ scan_attention, backup_attention }));
}

/** Rust asks because the user closes the window. */
export async function pressCross(kind: CloseKind): Promise<void> {
  await act(() => events.skCloseRequested.emit({ kind }));
}

/** Rust tells what came of an update of the game database. */
export async function tellManifest(outcome: ManifestOutcome, job = JOB): Promise<void> {
  await act(() => events.skManifestUpdated.emit({ job, outcome }));
}

/** Rust tells what came of a folder of the user. */
export async function tellFolder(outcome: UserFindingOutcome, job = JOB): Promise<void> {
  await act(() => events.skUserFinding.emit({ job, outcome }));
}

/** Rust ends the job, a scan if nothing else is said. */
export async function end(
  outcome: JobFinished["outcome"],
  error: CmdError | null = null,
  { job = JOB, kind = "scan" }: Partial<Pick<JobFinished, "job" | "kind">> = {},
): Promise<void> {
  await act(() => events.skJobFinished.emit({ job, kind, outcome, error }));
}

/** Lets the page take the answers it has asked for, and what it asks for after that. */
export async function settled(): Promise<void> {
  // React Query tells about an answer in a timer of its own: one round for every step.
  for (let round = 0; round < 5 || queryClient.isFetching() > 0; round += 1) {
    await act(() => new Promise((resolve) => setTimeout(resolve, 0)));
  }
}
