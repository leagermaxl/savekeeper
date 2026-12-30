/**
 * Every screen, tab and dialog in the states that have the most on them, for the checks of
 * accessibility (SPEC-11 §6). Nothing here depends on the language.
 */
import { act, fireEvent, screen } from "@testing-library/react";

import type { BackupResultDto } from "./bindings";
import i18n from "./i18n";
import { BACKUP, finish, lock, phase, written } from "./screens/BackupProgress/test-helpers";
import { useAppStore } from "./store/app";
import { useBackupStore } from "./store/backup";
import { useJobStore } from "./store/job";
import { useResultsStore } from "./store/results";
import { useScanChoice } from "./store/scan-choice";
import { useToastStore } from "./store/toast";
import {
  askCloud,
  cmdError,
  config,
  health,
  info,
  JOB,
  journal,
  pressCross,
  question,
  refuse,
  send,
  settings,
  settled,
  type Answers,
} from "./test-backend";
import {
  AI,
  DATE,
  DRIVES,
  GB,
  LONG_PATH,
  NOT_SAVED,
  RECORDS,
  REOPENED,
  RESULTS,
  RUNNING,
  SETUP,
  llm,
} from "./test-screens-data";
import { RESTORE_SHOTS } from "./test-screens-restore";

export interface Shot {
  name: string;
  /** What the backend says besides the usual. */
  answers?: Answers;
  /** A text that only this state has. */
  text: () => string;
  /** Leads from the start screen to the state. */
  show: () => Promise<void>;
}

const t = (key: string, args: Record<string, unknown> = {}) => i18n.t(key, args);

/** Presses the first button with this text; `|` stands for an argument that is not known. */
async function press(key: string, args: Record<string, unknown> = {}): Promise<void> {
  // Up to an argument the text is the same.
  const [name = ""] = t(key, args).split("|");
  const [button] = screen.getAllByRole("button", { name: (it) => it.startsWith(name) });
  if (button) {
    fireEvent.click(button);
  }
  await settled();
}

async function go(change: () => void): Promise<void> {
  act(change);
  await settled();
}

const { openSettings, openJournal, go: open } = useAppStore.getState();

async function openResults(): Promise<void> {
  await go(() => {
    open("results");
  });
  await go(() => {
    const { view, setOpen } = useResultsStore.getState();
    const [root] = view?.tree.roots ?? [];
    if (view && root) {
      const opened = new Set([...view.tree.groups.map((it) => it.key), ...view.tree.byId.keys()]);
      useResultsStore.setState({ opened });
      setOpen(root, true);
    }
  });
}

async function openSetup(): Promise<void> {
  await go(() => {
    open("backup-setup");
  });
}

async function choosePlace(letter: string): Promise<void> {
  const radios = screen.getAllByRole("radio", { name: (it) => it.startsWith(`${letter}:`) });
  radios.forEach((it) => {
    fireEvent.click(it);
  });
  await settled();
}

async function startBackup(encrypt = true): Promise<void> {
  await go(() => {
    useBackupStore.getState().begin(BACKUP, { verify: true, encrypt }, {} as never);
  });
}

const summary = (more: Partial<BackupResultDto>) => async () => {
  await startBackup();
  await finish(more);
  await settled();
};

const tab = (name: Parameters<typeof openSettings>[0]) => () =>
  go(() => {
    openSettings(name);
  });

async function startScan(): Promise<void> {
  await go(() => {
    useJobStore.getState().begin(JOB);
  });
  await send(RUNNING);
  await settled();
}

export const SHOTS: Shot[] = [
  {
    name: "start",
    text: () => t("screen.welcome.summary.all"),
    show: settled,
  },
  {
    name: "start with everything on it",
    text: () => t("screen.welcome.data_dir.not_writable"),
    answers: {
      get_start_info: { ...info, is_elevated: true, data_dir_warning: "not_writable" },
      list_recent_scans: [{ scan_id: JOB, finished_at: DATE, findings: 1342 }],
      get_config: config("local"),
      llm_health_check: { ...health, status: "unreachable" },
    },
    show: async () => {
      await press("screen.welcome.more");
      await press("screen.welcome.change");
    },
  },
  {
    name: "start without anything to search for",
    text: () => t("screen.welcome.nothing"),
    show: async () => {
      await press("screen.welcome.change");
      for (const name of ["games", "rules", "system", "heuristics"]) {
        fireEvent.click(screen.getByLabelText(t(`screen.welcome.what.${name}`)));
      }
      await settled();
    },
  },
  {
    name: "start without answers",
    text: () => t("error.scan_environment"),
    answers: {
      get_start_info: refuse("scan_environment"),
      list_drives: refuse("scan_internal"),
      list_recent_scans: refuse("scan_internal"),
    },
    show: settled,
  },
  {
    name: "scan",
    text: () => t("screen.scan.slow"),
    answers: { get_journal: REOPENED },
    show: startScan,
  },
  {
    name: "question about stopping the scan",
    text: () => t("screen.scan.stop_question"),
    show: async () => {
      await startScan();
      await press("screen.scan.stop");
    },
  },
  {
    name: "failed scan",
    text: () => t("screen.scan.failed"),
    show: async () => {
      await startScan();
      await go(() => {
        useScanChoice.setState({ lastOptions: {} as never });
      });
      const error = cmdError("scan_environment");
      await send({ ...RUNNING, state: { kind: "failed", error } });
    },
  },
  {
    name: "results",
    text: () => t("screen.results.review.title"),
    answers: RESULTS,
    show: openResults,
  },
  {
    name: "results with details and a toast",
    text: () => t("screen.results.ignore.question"),
    answers: RESULTS,
    show: async () => {
      await openResults();
      await go(() => {
        useResultsStore.getState().openDetails("folder");
        const error = { ...cmdError("scan_internal"), journal_id: "action:1" };
        useToastStore.getState().showFailure(t("screen.results.selection_failed"), error);
      });
      await press("screen.results.details.score");
      await press("screen.results.ignore.button");
    },
  },
  {
    name: "filters",
    text: () => t("screen.results.filters.only_sensitive"),
    answers: RESULTS,
    show: async () => {
      await openResults();
      await press("screen.results.filters.title");
    },
  },
  {
    name: "results without a match",
    text: () => t("screen.results.nothing_found"),
    answers: RESULTS,
    show: async () => {
      await openResults();
      await go(() => {
        useResultsStore.getState().setQuery("zzzzzz");
      });
    },
  },
  {
    name: "scan without findings",
    text: () => t("screen.results.no_findings_hint"),
    show: openResults,
  },
  {
    name: "results that did not load",
    text: () => t("error.no_report"),
    answers: { get_selection: refuse("no_report") },
    show: openResults,
  },
  {
    name: "backup settings",
    text: () => t("screen.backup.encryption.different"),
    answers: SETUP,
    show: async () => {
      await openSetup();
      await choosePlace("E");
      // Both fields with their errors.
      fireEvent.change(screen.getByLabelText(t("screen.backup.encryption.password")), {
        target: { value: "short" },
      });
      await press("screen.backup.start");
      await press("screen.backup.name_format", { name: "|" });
    },
  },
  {
    name: "backup settings with blockers",
    text: () => t("screen.backup.blocker.not_writable.drive"),
    answers: {
      ...SETUP,
      list_drives: DRIVES.slice(0, 2),
      estimate_backup: {
        ...(SETUP["estimate_backup"] as object),
        blockers: [
          { kind: "insufficient_space", required_bytes: 9 * GB },
          { kind: "target_inside_source", finding: "folder" },
          { kind: "not_writable" },
        ],
        warnings: [{ kind: "target_on_system_drive" }],
      },
    },
    show: async () => {
      await openSetup();
      await choosePlace("C");
    },
  },
  {
    name: "backup",
    text: () => LONG_PATH,
    show: async () => {
      await startBackup();
      await phase("exports");
      await phase("files");
      await written(2.1 * GB, 5.8 * GB, LONG_PATH);
      await press("screen.common.cancel");
    },
  },
  {
    name: "locked files",
    text: () => t("screen.backup.locked.title", { count: 4 }),
    show: async () => {
      await startBackup();
      await phase("files");
      await lock(
        [
          { name: "Google Chrome", files: ["a", "b", "c"] },
          { name: null, files: [LONG_PATH] },
        ],
        { saved: 2, failed: 1 },
      );
      await press("screen.backup.locked.show");
    },
  },
  {
    name: "backup with issues",
    text: () => t("screen.summary.leftovers"),
    show: summary({ ...NOT_SAVED, outcome: "with_issues", encrypted: true }),
  },
  {
    name: "failed backup",
    text: () => t("error.backup_drive_gone"),
    show: summary({
      outcome: "failed",
      path: null,
      has_report: false,
      error: cmdError("backup_drive_gone"),
    }),
  },
  {
    name: "backup that is not encrypted",
    text: () => t("error.backup_not_encrypted", { error: "os error 5" }),
    show: summary({
      ...NOT_SAVED,
      outcome: "not_encrypted",
      unencrypted_copy: LONG_PATH,
      error: { ...cmdError("backup_not_encrypted"), args: { error: "os error 5" } },
    }),
  },
  {
    name: "general settings",
    text: () => t("screen.settings.language.title"),
    show: tab("general"),
  },
  {
    name: "search settings",
    text: () => t("error.bad_glob"),
    answers: {
      get_settings: {
        ...settings(),
        excludes: [
          { glob: "*.iso", folder: null, valid: true },
          { glob: "[", folder: null, valid: false },
        ],
        config: { ...config(), scan: { ...config().scan, extra_roots: [LONG_PATH] } },
      },
      check_extra_roots: ["missing"],
      change_setting: refuse("bad_glob"),
    },
    show: async () => {
      await tab("search")();
      await press("screen.settings.add_pattern");
      const field = screen.getByLabelText(t("screen.settings.pattern"));
      fireEvent.change(field, { target: { value: "[" } });
      fireEvent.keyDown(field, { key: "Enter" });
      await settled();
    },
  },
  {
    name: "AI on this computer",
    text: () => t("screen.settings.ai.health.model_missing"),
    answers: { ...AI, get_settings: llm("local") },
    show: async () => {
      await tab("ai")();
      await press("screen.settings.ai.preview.local");
    },
  },
  {
    name: "cloud AI",
    text: () => t("screen.settings.ai.key.delete_question"),
    answers: { ...AI, get_settings: llm("cloud", { api_key: { kind: "stored" } }) },
    show: async () => {
      await tab("ai")();
      await press("screen.settings.ai.key.delete");
    },
  },
  {
    name: "cloud AI without a key",
    text: () => t("error.empty_value"),
    answers: { ...AI, get_settings: llm("cloud"), set_llm_api_key: refuse("empty_value") },
    show: async () => {
      await tab("ai")();
      await press("screen.settings.ai.key.save");
    },
  },
  {
    name: "games settings",
    text: () => t("error.busy"),
    answers: { update_manifest: refuse("busy") },
    show: async () => {
      await tab("games")();
      await press("screen.settings.games.update");
    },
  },
  {
    name: "data settings",
    text: () => t("screen.settings.data.place"),
    show: tab("data"),
  },
  {
    name: "settings of a newer version",
    text: () => t("screen.settings.file.newer"),
    answers: { get_settings: settings({ file: { kind: "newer" } }) },
    show: tab("general"),
  },
  {
    name: "journal",
    text: () => t("screen.journal.copy_hint"),
    answers: {
      get_journal: journal({ kind: "failed", error: cmdError("scan_environment") }, RECORDS),
    },
    show: async () => {
      await go(() => {
        openJournal();
      });
      await press("screen.journal.details");
      await press("screen.journal.section.minor", { count: 1 });
      await press("screen.journal.copy");
    },
  },
  {
    name: "empty journal",
    text: () => t("screen.journal.empty"),
    show: () =>
      go(() => {
        openJournal();
      }),
  },
  {
    name: "journal that did not load",
    text: () => t("screen.journal.load_failed"),
    answers: { get_journal: refuse("scan_environment") },
    show: () =>
      go(() => {
        openJournal();
      }),
  },
  {
    name: "about",
    text: () => t("screen.about.file_missing"),
    answers: {
      app_info: {
        info: { version: "0.1.0+g1a2b3c4d", git_hash: "1a2b3c4d", build_date: "2026-12-26" },
        links: {
          project: "https://example.com/project",
          ludusavi_license: "https://example.com/ludusavi",
          pcgw_license: "https://example.com/pcgw",
        },
      },
      open_path: refuse("file_missing"),
    },
    show: async () => {
      await go(() => {
        open("about");
      });
      await press("about.ludusavi.heading");
      await press("screen.about.open_mit");
    },
  },
  {
    name: "question about the cloud",
    text: () => t("screen.cloud_confirm.title"),
    show: async () => {
      await startScan();
      await askCloud(question({ peek_count: 7 }));
      await press("screen.cloud_confirm.show_sample");
    },
  },
  {
    name: "question about the cloud for one scan",
    text: () => t("screen.cloud_confirm.title"),
    show: async () => {
      await startScan();
      await askCloud(question({ can_remember: false }));
    },
  },
  {
    name: "question about closing",
    text: () => t("screen.close.scan_title"),
    show: async () => {
      await startScan();
      await pressCross("scan");
      await settled();
    },
  },
  ...RESTORE_SHOTS,
];
