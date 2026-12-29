import { render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";

import { App } from "../../App";
import { applyLanguage } from "../../i18n";
import { useAppStore } from "../../store/app";
import { backend, JOB, settled, type Answers } from "../../test-backend";
import { FOUND } from "../Restore/test-helpers";

const entry = vi.hoisted(() => ({ RESTORE_ENTRY: true }));
vi.mock("../../lib/restore/entry", () => entry);

beforeEach(() => {
  applyLanguage("ru");
  entry.RESTORE_ENTRY = true;
});

const line = () => screen.queryByRole("button", { name: /^Найден бэкап/ });
async function open(answers: Answers) {
  const calls = backend(answers);
  render(<App />);
  await settled();
  return () => calls.filter(([it]) => it === "find_backups").length;
}

test("a new Windows with a backup on a drive", async () => {
  await open({ find_backups: FOUND });
  expect(line()?.textContent).toBe("Найден бэкап от 25 декабря 2026 г. Восстановить?");
  line()?.click();
  await settled();
  expect(useAppStore.getState().screen).toBe("restore");
});

test("after a scan there is only the button", async () => {
  const looks = await open({
    find_backups: FOUND,
    list_recent_scans: [{ scan_id: JOB, finished_at: "2026-12-26T10:00:00Z", findings: 1 }],
  });
  expect(line()).toBeNull();
  expect(looks()).toBe(0);
  screen.getByRole("button", { name: "Восстановить из бэкапа" }).click();
  await settled();
  expect(useAppStore.getState().screen).toBe("restore");
});

test("without a backup there is no line", async () => {
  await open({});
  expect(line()).toBeNull();
});

test("builds for users have no way there until the restore is complete", async () => {
  entry.RESTORE_ENTRY = false;
  const looks = await open({ find_backups: FOUND });
  expect(line()).toBeNull();
  expect(looks()).toBe(0);
  expect(screen.queryByRole("button", { name: "Восстановить из бэкапа" })).toBeNull();
});
