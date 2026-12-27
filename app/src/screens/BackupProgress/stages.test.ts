import { expect, test } from "vitest";

import type { Backup, Numbers, PhaseProgress } from "../../store/backup";
import { speedOf, stagesOf } from "./stages";

const MB = 1024 ** 2;

function backup(more: Partial<Backup>): Backup {
  return {
    job: "1",
    plan: { verify: true, encrypt: true },
    seen: [],
    progress: undefined,
    locked: undefined,
    result: undefined,
    ...more,
  };
}
const lines = (more: Partial<Backup>) =>
  stagesOf(backup(more))
    .map(({ name, status }) => `${name} ${status}`)
    .join(", ");

test("what has not been needed is skipped", () => {
  expect(lines({})).toBe("system pending, files pending, verify pending, encrypt pending");
  expect(lines({ seen: ["registry"] })).toMatch(/^system running, files pending/);
  expect(lines({ seen: ["files"] })).toMatch(/^system skipped, files running/);
  expect(lines({ seen: ["exports", "files", "verify", "encrypt", "check_encrypted"] })).toBe(
    "system done, files done, verify done, encrypt running",
  );
  // Nothing was encrypted: the copy stays (SPEC-11 FR-11-19).
  expect(lines({ seen: ["files", "verify", "finish"] })).toMatch(/verify done, encrypt skipped$/);
});

test("without verification and encryption there are no such lines", () => {
  const plan = { verify: false, encrypt: false };
  expect(lines({ plan, seen: ["files", "finish"] })).toBe("system skipped, files done");
});

test("nothing runs while the user is asked", () => {
  const locked = { apps: [], retried: null, answered: false };
  expect(lines({ seen: ["files"], locked })).toContain("files pending");
  const answered = { ...locked, answered: true };
  expect(lines({ seen: ["files"], locked: answered })).toContain("files running");
});

const at = (time: number, done: number, total = 1000) => ({
  at: time,
  numbers: { bytes_done: done * MB, bytes_total: total * MB } as Numbers,
});
const progress = (more: Partial<PhaseProgress>): PhaseProgress => ({
  phase: "files",
  startedAt: 10_000,
  first: at(10_000, 400),
  last: at(14_000, 600),
  ...more,
});

test("the speed counts only what the phase itself has written", () => {
  expect(speedOf(progress({}))).toEqual({ speed: 50 * MB, left: 8000 });
});

test("the first seconds have no speed, nor has a phase without numbers", () => {
  expect(speedOf(progress({ last: at(12_999, 600) }))).toBeUndefined();
  expect(speedOf(progress({ first: undefined, last: undefined }))).toBeUndefined();
  expect(speedOf(progress({ first: at(14_000, 600) }))).toBeUndefined();
  expect(speedOf(progress({ last: at(14_000, 400) }))).toBeUndefined();
});
