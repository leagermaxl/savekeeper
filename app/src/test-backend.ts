import { mockIPC } from "@tauri-apps/api/mocks";
import { act } from "@testing-library/react";

import { queryClient } from "./api/queries";
import {
  events,
  type CmdError,
  type Config,
  type DriveInfo,
  type JobFinished,
  type LlmHealth,
  type ScanProgressDto,
  type StartInfoDto,
} from "./bindings";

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

/** The part of the config the pages read. */
export function config(mode: Config["llm"]["mode"] = "off", allDrives = true): Config {
  return {
    llm: { mode },
    heuristics: { usr: { scan_all_fixed_drives: allDrives } },
  } as Config;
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

/**
 * A backend with two internal drives and without scans. Returns the calls: the name of the
 * command and its arguments.
 */
export function backend(answers: Answers = {}): [command: string, args: unknown][] {
  const all: Answers = {
    app_info: { info: { version: "0.1.0" }, links: {} },
    get_scan_progress: null,
    get_start_info: info,
    get_config: config(),
    list_drives: [drive("C", { label: "Windows" }), drive("D", { label: "Data" })],
    list_recent_scans: [],
    llm_health_check: health,
    start_scan: JOB,
    cancel_job: null,
    load_scan: null,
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

/** An answer that rejects like a command of Rust. */
export function refuse(code: string) {
  return () => {
    // The backend rejects with this object, not with an Error.
    // eslint-disable-next-line @typescript-eslint/only-throw-error
    throw cmdError(code);
  };
}

/** Rust sends a snapshot. */
export async function send(progress: ScanProgressDto): Promise<void> {
  await act(() => events.skScanProgress.emit(progress));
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
