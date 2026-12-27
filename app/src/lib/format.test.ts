import { expect, test } from "vitest";

import { age, formatBytes, formatDuration, formatEstimate, formatList } from "./format";

/** Intl puts narrow and no-break spaces in places that differ between versions. */
const plain = (text: string) => text.replace(/\s/g, " ");

test.each([
  [0, "0 с", "0 sec"],
  [999, "0 с", "0 sec"],
  [59_999, "59 с", "59 sec"],
  [134_000, "2 мин 14 с", "2 min 14 sec"],
  [3_600_000, "1 ч 0 мин 0 с", "1 hr 0 min 0 sec"],
  [-5, "0 с", "0 sec"],
])("%d ms", (ms, ru, en) => {
  expect(plain(formatDuration(ms, "ru"))).toBe(ru);
  expect(plain(formatDuration(ms, "en"))).toBe(en);
});

test.each([
  [0, "10 с", "10 sec"],
  [41_000, "50 с", "50 sec"],
  [51_000, "1 мин", "1 min"],
  [61_000, "2 мин", "2 min"],
  [3_600_000, "1 ч", "1 hr"],
  [3_900_000, "1 ч 5 мин", "1 hr 5 min"],
])("about %d ms", (ms, ru, en) => {
  expect(plain(formatEstimate(ms, "ru"))).toBe(ru);
  expect(plain(formatEstimate(ms, "en"))).toBe(en);
});

test("lists", () => {
  expect(formatList(["C:"], "ru")).toBe("C:");
  expect(formatList(["C:", "D:"], "ru")).toBe("C: и D:");
  expect(formatList(["C:", "D:", "E:"], "ru")).toBe("C:, D: и E:");
  expect(formatList(["C:", "D:"], "en")).toBe("C: and D:");
});

test("the age of a scan: 24 hours, then by the calendar", () => {
  const now = new Date(2026, 5, 10, 12, 0);
  expect(age(new Date(2026, 5, 10, 0, 0), now)).toBe("today");
  expect(age(new Date(2026, 5, 9, 12, 0), now)).toBe("yesterday");
  expect(age(new Date(2026, 5, 9, 11, 59), now)).toBe("old");
  expect(age(new Date(2026, 5, 10, 13, 0), now)).toBe("today");
  expect(age(new Date(2026, 5, 11, 1, 0), now)).toBe("old");
});

test.each([
  [0, "0 Б", "0 B"],
  [1023, "1 023 Б", "1,023 B"],
  [1024, "1 КБ", "1 KB"],
  [5.84 * 1024 ** 3, "5,8 ГБ", "5.8 GB"],
  [312.4 * 1024 ** 3, "312 ГБ", "312 GB"],
  [1023 * 1024 ** 2, "1 023 МБ", "1,023 MB"],
  [1024 ** 3 - 1, "1 ГБ", "1 GB"],
  [2048 * 1024 ** 4, "2 048 ТБ", "2,048 TB"],
])("%d bytes", (bytes, ru, en) => {
  expect(plain(formatBytes(bytes, "ru"))).toBe(ru);
  expect(plain(formatBytes(bytes, "en"))).toBe(en);
});
