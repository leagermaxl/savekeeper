/** «Start backup» when nothing is in the way. */
import { describe, expect, test } from "vitest";

import { useAppStore } from "../../store/app";
import { refuse, settled } from "../../test-backend";
import { BACKUP, phase } from "../BackupProgress/test-helpers";
import { about, alerts, button, choose, estimate, GB, isDisabled, open, press, START } from "./test-helpers";

describe("start", () => {
  test("the backup gets what is on the screen", async () => {
    const { calls } = await open({ start_backup: BACKUP });
    await choose(/^E:/);
    await press(START);
    expect(calls.find(([name]) => name === "start_backup")?.[1]).toEqual({
      target: { parent_dir: "E:\\", name: "SaveKeeper-DESKTOP-01-20260928-1430" },
      options: { format: "zip", encrypt: false, huge_file_confirmed: false },
      passphrase: null,
    });
    expect(useAppStore.getState()).toMatchObject({
      screen: "backup-progress",
      activeJob: { id: BACKUP, kind: "backup" },
    });
  });

  test("only one, while the place is checked again", async () => {
    let answer: (job: string) => void = () => undefined;
    const { calls } = await open({
      start_backup: () =>
        new Promise((resolve) => {
          answer = resolve;
        }),
    });
    await choose(/^E:/);
    await press(START);
    expect(isDisabled()).toBe(true);
    expect(about(button(START))).toBe("Проверяем место и начинаем…");
    await press(START);
    expect(calls.filter(([name]) => name === "start_backup")).toHaveLength(1);
    // Its events come before the answer: the settings of the backup are still to be told.
    await phase("files");
    expect(useAppStore.getState().screen).toBe("backup-setup");
    answer(BACKUP);
    await settled();
    expect(useAppStore.getState().screen).toBe("backup-progress");
  });

  test("a refusal is shown, and the place is checked again", async () => {
    let space = estimate();
    const { asked } = await open({
      estimate_backup: () => space,
      start_backup: refuse("backup_blocked"),
    });
    await choose(/^E:/);
    const before = asked().length;
    await press(START);
    expect(alerts().join()).toContain("с прошлой проверки там что-то изменилось");
    expect(isDisabled()).toBe(false);
    expect(asked()).toHaveLength(before + 1);
    // Now it is known what is in the way: that is said at the place.
    space = estimate([{ kind: "insufficient_space", required_bytes: 9 * GB }]);
    await press(START);
    expect(alerts().join()).toContain("Не хватает места");
    expect(alerts().join()).not.toContain("с прошлой проверки");
    expect(isDisabled()).toBe(true);
  });
});
