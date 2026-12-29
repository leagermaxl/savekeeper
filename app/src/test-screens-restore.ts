/** The states of «Restore» for the checks of accessibility (SPEC-13 §4.7, steps 1 and 2). */
import { act, fireEvent, screen } from "@testing-library/react";

import i18n from "./i18n";
import {
  actions,
  AGE,
  endJob,
  finding,
  FOUND,
  homeless,
  OPENED,
  opened,
  plan,
  PROGRAMS,
  restoring,
  stage,
} from "./screens/Restore/test-helpers";
import { useAppStore } from "./store/app";
import { useRestoreView } from "./store/restore-view";
import { refuse, settled } from "./test-backend";
import type { Shot } from "./test-screens";

const t = (key: string, args: Record<string, unknown> = {}) => i18n.t(key, args);

async function press(key: string): Promise<void> {
  fireEvent.click(screen.getByRole("button", { name: t(key) }));
  await settled();
}

async function show(change: () => void): Promise<void> {
  act(change);
  await settled();
}

const toRestore = () =>
  show(() => {
    useAppStore.getState().go("restore");
  });

async function openPlan(): Promise<void> {
  await toRestore();
  await press("screen.restore.choose.open");
  await opened({ status: "verify_failed" });
}

const CONFLICTED = finding("hades", {
  title: "Hades",
  strategy: "overwrite",
  conflicts: 2,
  actions: actions({ overwrite: 2, identical: 1 }),
});

const FULL = plan(
  [
    finding("elden", { title: "ELDEN RING" }),
    CONFLICTED,
    homeless("shots"),
    finding("chrome", { category: "app_config", title: "Chrome" }),
  ],
  {
    programs: { ...PROGRAMS, manual_damaged: true },
    wifi: { networks: [{ name: "Home", exists: false, damaged: false }], adapter: true },
    drivers: { packages: 18, bytes: 1 },
    unsaved: [{ exporter_id: "wifi", reason: "failed" }],
    by_hand: [{ title: "hosts", folder: "system/hosts", problem: "incomplete" }],
    warnings: [
      { kind: "incomplete_backup", status: "verify_failed" },
      { kind: "different_user", old: "Max", new: "User" },
      { kind: "insufficient_space", drive: "C", missing: 1024 ** 3 },
      { kind: "running_app", app: "Chrome", findings: ["chrome"] },
    ],
  },
);

const CONFLICTS = [
  {
    target: `${String(CONFLICTED.target)}\\Profile1.sav`,
    kind: "target_newer",
    action: { kind: "overwrite" },
    saved_at: "2026-12-20T10:00:00",
    existing_at: "2026-12-26T10:00:00",
  },
];

export const RESTORE_SHOTS: Shot[] = [
  {
    name: "backups on the drives",
    text: () => t("screen.restore.choose.encrypted"),
    answers: { find_backups: FOUND },
    show: toRestore,
  },
  {
    name: "no backups",
    text: () => t("screen.restore.choose.none"),
    show: toRestore,
  },
  {
    name: "wrong password of a backup",
    text: () => t("error.restore_bad_passphrase"),
    answers: { ...restoring(), find_backups: FOUND.slice(1) },
    show: async () => {
      await toRestore();
      fireEvent.change(screen.getByLabelText(t("screen.restore.choose.password")), {
        target: { value: "wrong" },
      });
      await press("screen.restore.choose.open");
      await endJob("restore_open", "error", "restore_bad_passphrase");
    },
  },
  {
    name: "backup that is being decrypted",
    text: () => t("screen.restore.choose.decrypting"),
    answers: {
      get_restore_state: {
        opening: { job: "a", path: AGE },
        backup: null,
        options: null,
        installing: null,
        installed: null,
        install_started: true,
      },
    },
    show: settled,
  },
  {
    name: "plan of a restore",
    text: () => t("screen.restore.start.why_not.no_space"),
    answers: { ...restoring(FULL), restore_conflicts: CONFLICTS },
    show: async () => {
      await openPlan();
      await show(() => {
        useRestoreView.getState().toggleFilter("conflicts");
        useRestoreView.getState().openDetails("hades");
      });
      await press("screen.restore.programs.choose");
      await press(t("screen.restore.by_hand.title", { count: 1 }));
    },
  },
  {
    name: "findings without a place",
    text: () => t("screen.restore.filter.to_desktop"),
    answers: restoring(FULL),
    show: async () => {
      await openPlan();
      await show(() => {
        useRestoreView.getState().toggleFilter("nowhere");
        useRestoreView.getState().openDetails("shots");
      });
    },
  },
  {
    name: "question about installing programs",
    text: () => t("screen.restore.programs.question", { count: 2 }),
    answers: restoring(FULL),
    show: async () => {
      await openPlan();
      await press("screen.restore.programs.install");
    },
  },
  {
    name: "installation of programs",
    text: () => t("screen.restore.programs.stage.downloading"),
    answers: restoring(FULL),
    show: async () => {
      await openPlan();
      await press("screen.restore.programs.install");
      await press("screen.restore.programs.confirm");
      await stage("Valve.Steam", "downloading");
    },
  },
  {
    name: "question about replacing files",
    text: () => t("screen.restore.start.confirm"),
    answers: restoring(plan([CONFLICTED])),
    show: async () => {
      await openPlan();
      await press("screen.restore.start.button");
    },
  },
  {
    name: "restore without a plan",
    text: () => t("error.busy"),
    answers: { ...restoring(), restore_plan: refuse("busy") },
    show: openPlan,
  },
  {
    name: "reloaded page with programs that are being installed",
    text: () => t("screen.restore.programs.stage.waiting"),
    answers: {
      get_restore_state: {
        opening: null,
        backup: OPENED,
        options: null,
        installing: { job: "a", programs: [{ id: "Valve.Steam", stage: null }] },
        installed: null,
        install_started: true,
      },
    },
    show: settled,
  },
];
