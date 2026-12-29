/** The answers of the backend for the checks of every screen (`test-screens.ts`). */
import type { BackupResultDto, SettingsDto } from "./bindings";
import {
  config,
  detail,
  drive,
  health,
  JOB,
  journal,
  record,
  selected,
  settings,
  snapshot,
  type Answers,
} from "./test-backend";
import { app, evidence, finding, report, selection, stats } from "./test-findings";

export const GB = 1024 ** 3;
export const DATE = "2026-12-25T09:04:00Z";
export const LONG_PATH =
  "C:\\Users\\Max\\AppData\\Local\\Some Company With A Long Name\\Product\\profiles\\default\\settings.json";

export const FOLDER = finding("folder", {
  title: LONG_PATH,
  category: "unknown",
  target: {
    kind: "file_set",
    root: "{LOCALAPPDATA}\\Some Company With A Long Name\\Product\\profiles",
    resolved: LONG_PATH,
    include: [],
    exclude: [],
  },
  app: app("obs", "OBS Studio"),
  evidence: [
    evidence({ kind: "user" }, { message_key: "evidence.user_added", confidence: 1 }),
    ...Array.from({ length: 7 }, (_, index) =>
      evidence(undefined, { message_args: { via: `Nested ${String(index)}` } }),
    ),
  ],
  stats: { ...stats(3 * GB, DATE), file_count: 1200, truncated: true },
  sensitivity: "high",
  requires_elevation: true,
  score: { value: 0.42, components: { irreplaceability: 0.6, size_penalty: 0.1, value: 0.42 } },
  tags: ["below_threshold", "git-unsaved", "needs_elevation", "too_large_default", "cloud-synced"],
});
export const FINDINGS = [
  FOLDER,
  finding("elden", {
    category: "game_save",
    title: "ELDEN RING",
    default_selected: true,
    tags: ["conflict"],
  }),
  finding("windows", { title: "Windows", default_selected: true, children: ["bundle", "hosts"] }),
  finding("bundle", { title: "Bundle", tags: ["alternative"] }),
  finding("hosts", { title: "Hosts", tags: ["nested"] }),
  finding("large", { title: "Large", tags: ["too_large_default"] }),
  finding("rights", { title: "Rights", tags: ["needs_elevation"], requires_elevation: true }),
  finding("unknown", { title: "{LOCALAPPDATA}\\Strange", category: "unknown" }),
  finding("cache", { title: "Cache", category: "cache", stats: null }),
  ...Array.from({ length: 30 }, (_, index) =>
    finding(`app${String(index)}`, { title: `Application ${String(index)}` }),
  ),
];
export const REPORT = report(FINDINGS, {
  unknown_summaries: [
    {
      path: "{LOCALAPPDATA}\\Some Company With A Long Name\\Product\\profiles",
      total_bytes: 3 * GB,
      file_count: 1200,
      dir_count: 3,
      max_depth: 2,
      newest_mtime: null,
      oldest_mtime: null,
      ext_histogram: [
        { ext: "dat", count: 1100, bytes: 2 * GB },
        { ext: "", count: 100, bytes: GB },
      ],
      sample_names: [],
      top_children: [{ name: "A very long name of a subfolder in the profile", files: 700, bytes: 2 * GB }],
      markers: ["chromium_profile"],
      truncated: false,
    },
  ],
});
export const REOPENED = journal(
  { kind: "report", scan_id: JOB, finished_at: DATE, findings: 36, reopened: true },
  [record("drive_missing")],
);
export const RESULTS: Answers = {
  get_report: REPORT,
  get_selection: selection(REPORT),
  update_selection: null,
  get_journal: REOPENED,
};

export const DRIVES = [
  drive("C", { label: "Windows", total_bytes: 500 * GB, free_bytes: 3 * GB, disk_numbers: [0] }),
  drive("D", { label: "Data", total_bytes: 500 * GB, free_bytes: 312 * GB, disk_numbers: [0] }),
  drive("E", { label: "Backups", bus: "usb", total_bytes: 64 * GB, free_bytes: 58 * GB }),
  drive("Z", { label: "Share of the team", kind: "network", total_bytes: 0, free_bytes: 0 }),
];
export const SETUP: Answers = {
  list_drives: DRIVES,
  get_selection: { changed: false, totals: { ...selected, sensitive_selected: 3 } },
  get_report: REPORT,
  get_running_apps: [
    { name: "Google Chrome", findings: 1 },
    { name: "OBS Studio", findings: 1 },
  ],
  estimate_size: {
    total_bytes: 5.8 * GB,
    file_count: 10,
    estimated_archive_bytes: 4.1 * GB,
    required_bytes: 9.1 * GB,
  },
  estimate_backup: {
    total_bytes: 5.8 * GB,
    file_count: 10,
    estimated_archive_bytes: 4.1 * GB,
    free_bytes: 58 * GB,
    fs_kind: { kind: "ex_fat" },
    largest_file_bytes: null,
    blockers: [],
    warnings: [
      { kind: "stale_partial", path: "E:\\SaveKeeper-PC.partial", modified: DATE, bytes: GB },
      { kind: "huge_file", finding: "folder", bytes: 60 * GB },
      { kind: "requires_elevation", ids: ["folder"] },
      { kind: "unknown_size", ids: ["cache"] },
      { kind: "large_selection" },
      { kind: "exclusions_changed" },
    ],
  },
};

export const NOT_SAVED: Partial<BackupResultDto> = {
  path: "E:\\SaveKeeper-DESKTOP-01-20260928-1430.zip.age",
  leftovers: [LONG_PATH],
  not_saved: [
    { finding: "folder", title: "Google Chrome", code: "locked", files: 3, maybe_folders: false },
    { finding: null, title: LONG_PATH, code: "access_denied", files: 1, maybe_folders: true },
  ],
  not_saved_total: 120,
  drivers_missing: true,
};

export function llm(mode: "local" | "cloud", more: Partial<SettingsDto> = {}): SettingsDto {
  const all = config();
  return settings({ config: { ...all, llm: { ...all.llm, mode } }, ...more });
}
export const AI: Answers = {
  find_llm_servers: [],
  probe_llm_server: null,
  get_recommended_models: [],
  llm_health_check: { ...health, status: "model_missing", pull_command: "ollama pull m" },
  llm_preview: { items: [{ id: "1", summary: { path: "{HOME}/Strange" } }], scan_finished_at: DATE },
};

export const RECORDS = [
  record("folders_unread", {
    count: 14,
    details: [
      detail("heuristic.access_denied", {}, "{HOME}\\Documents\\Old"),
      { ...detail("issue.scan.dirs_unreadable", { count: "3" }, LONG_PATH), finding: "folder" },
    ],
    details_total: 14,
  }),
  record("drive_missing", {
    details: [detail("issue.scan.drive_missing", { drive: "E" })],
    action: { kind: "rescan" },
  }),
  record("ai_incomplete", { section: "know", action: { kind: "settings", tab: "ai" } }),
  record("cache_reset", { section: "minor" }),
];

export const RUNNING = snapshot({
  stages: [
    { stage: "known", status: "done", done: null, total: null, current: null },
    { stage: "folders", status: "done", done: 318_204, total: null, current: null },
    { stage: "sizes", status: "running", done: 340, total: 1342, current: LONG_PATH },
    { stage: "ai", status: "pending", done: null, total: null, current: null },
  ],
  found: 412,
  elapsed_ms: 134_000,
  slow: true,
});
