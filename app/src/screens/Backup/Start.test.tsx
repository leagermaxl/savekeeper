/** «Start backup» when nothing is in the way. */
import { describe, expect, test } from "vitest";

import { useAppStore } from "../../store/app";
import { cmdError, refuse, settled } from "../../test-backend";
import { BACKUP, finish, phase } from "../BackupProgress/test-helpers";
import {
  about,
  alerts,
  button,
  choose,
  estimate,
  GB,
  isDisabled,
  open,
  press,
  radio,
  START,
} from "./test-helpers";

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

  describe("while the Journal is open", () => {
    /** A backup that is being started, with the Journal over its settings. */
    const leave = async () => {
      let answer: (job: string) => void = () => undefined;
      let refusal: (error: unknown) => void = () => undefined;
      const { calls } = await open({
        get_running_apps: refuse("scan_internal", "action:1"),
        start_backup: () =>
          new Promise((resolve, reject) => {
            answer = resolve;
            refusal = reject;
          }),
      });
      await choose(/^E:/);
      await press(START);
      await press("Подробнее");
      expect(useAppStore.getState().screen).toBe("journal");
      return {
        calls,
        begin: async () => {
          answer(BACKUP);
          await settled();
        },
        fail: async (error: unknown) => {
          refusal(error);
          await settled();
        },
      };
    };

    test("it begins: after a failure «Try again» has its settings", async () => {
      const { begin } = await leave();
      await begin();
      expect(useAppStore.getState().screen).toBe("backup-progress");
      await finish({ outcome: "failed", path: null, error: cmdError("backup_drive_gone") });
      await settled();
      await press("Повторить");
      expect(useAppStore.getState().screen).toBe("backup-setup");
      expect(radio(/^E:/).checked).toBe(true);
    });

    test("back at the settings, it can not be started twice", async () => {
      const { calls, fail } = await leave();
      const started = () => calls.filter(([name]) => name === "start_backup").length;
      await press("Назад");
      expect(isDisabled()).toBe(true);
      await press(START);
      expect(started()).toBe(1);
      await fail(cmdError("backup_drive_gone"));
      expect(isDisabled()).toBe(false);
    });

    test("it is refused: the message is over the Journal, the settings stay", async () => {
      const { fail } = await leave();
      await fail(cmdError("backup_blocked"));
      expect(useAppStore.getState().screen).toBe("journal");
      expect(alerts().join()).toContain("Не удалось начать бэкапВ выбранное место сохранить нельзя");
      await press("Назад");
      expect(radio(/^E:/).checked).toBe(true);
    });
  });
});
