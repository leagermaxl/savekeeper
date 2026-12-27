/** Numbers, lists and times in the language of the UI. */

const SECOND = 1000;
const DAY = 24 * 60 * 60 * SECOND;

/** `2 min 14 sec`; hours and minutes only if there are any. */
export function formatDuration(ms: number, language: string): string {
  const total = Math.max(0, Math.floor(ms / SECOND));
  const minutes = Math.floor(total / 60);
  const parts: [value: number, unit: string][] = [
    [Math.floor(minutes / 60), "hour"],
    [minutes % 60, "minute"],
    [total % 60, "second"],
  ];
  const first = parts.findIndex(([value, unit]) => value > 0 || unit === "second");
  return parts
    .slice(first)
    .map(([value, unit]) => unitText(value, unit, language))
    .join(" ");
}

/**
 * How long something will take, roughly: `20 sec`, `2 min`, `1 hr 5 min`. Rounded up: earlier is
 * better than later.
 */
export function formatEstimate(ms: number, language: string): string {
  const seconds = Math.max(1, Math.ceil(ms / SECOND / 10)) * 10;
  if (seconds < 60) {
    return unitText(seconds, "second", language);
  }
  const minutes = Math.ceil(ms / SECOND / 60);
  const parts: [value: number, unit: string][] = [
    [Math.floor(minutes / 60), "hour"],
    [minutes % 60, "minute"],
  ];
  return parts
    .filter(([value]) => value > 0)
    .map(([value, unit]) => unitText(value, unit, language))
    .join(" ");
}

function unitText(value: number, unit: string, language: string): string {
  return new Intl.NumberFormat(language, { style: "unit", unit, unitDisplay: "short" }).format(
    value,
  );
}

/** `C:, D: and E:`. */
export function formatList(items: string[], language: string): string {
  return new Intl.ListFormat(language, { type: "conjunction" }).format(items);
}

/** `12:04`. */
export function formatTime(date: Date, language: string): string {
  return new Intl.DateTimeFormat(language, { timeStyle: "short" }).format(date);
}

/** Date and time in full. */
export function formatDate(date: Date, language: string): string {
  return new Intl.DateTimeFormat(language, { dateStyle: "long", timeStyle: "short" }).format(date);
}

/** The date alone. */
export function formatDay(date: Date, language: string): string {
  return new Intl.DateTimeFormat(language, { dateStyle: "long" }).format(date);
}

/** How long ago `date` was: by the calendar for the last 24 hours, `old` for everything else. */
export function age(date: Date, now: Date): "today" | "yesterday" | "old" {
  const passed = now.getTime() - date.getTime();
  if (passed > DAY) {
    return "old";
  }
  // A date in the future (the clock was changed) is shown in full too.
  if (date.toDateString() === now.toDateString()) {
    return "today";
  }
  return passed > 0 ? "yesterday" : "old";
}

const UNITS = { ru: ["Б", "КБ", "МБ", "ГБ", "ТБ"], en: ["B", "KB", "MB", "GB", "TB"] };

/** `5.8 GB`: binary units, one decimal below 100 (SPEC-11 §4.7). */
export function formatBytes(bytes: number, language: string): string {
  const units = language === "ru" ? UNITS.ru : UNITS.en;
  const round = (value: number) => (value < 100 ? Math.round(value * 10) / 10 : Math.round(value));
  let value = bytes;
  let unit = 0;
  while (round(value) >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${new Intl.NumberFormat(language).format(round(value))}\u00a0${units[unit] ?? ""}`;
}
