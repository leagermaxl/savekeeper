/** Numbers, lists and times in the language of the UI. */

const SECOND = 1000;
const DAY = 24 * 60 * 60 * SECOND;

const UNITS: Record<string, string[]> = {
  ru: ["Б", "КБ", "МБ", "ГБ", "ТБ"],
  en: ["B", "KB", "MB", "GB", "TB"],
};

/** `3.1 GB`, `412 MB`: binary units like in Explorer, one decimal below 10. */
export function formatBytes(bytes: number, language: string): string {
  const units = UNITS[language] ?? UNITS["en"] ?? [];
  const rounded = (value: number, unit: number) =>
    unit > 0 && value < 9.95 ? Math.round(value * 10) / 10 : Math.round(value);
  let value = bytes;
  let unit = 0;
  while (rounded(value, unit) >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${formatNumber(rounded(value, unit), language)}\u00a0${units[unit] ?? ""}`;
}

/** `12,290`, `3.1`. */
export function formatNumber(value: number, language: string): string {
  return new Intl.NumberFormat(language).format(value);
}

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

/** `0.4 sec`: a short time with one decimal, never zero. */
export function formatSeconds(ms: number, language: string): string {
  return unitText(Math.max(1, Math.round(ms / 100)) / 10, "second", language);
}

/** `$0.04`: always two decimals. */
export function formatDollars(value: number, language: string): string {
  const digits = { minimumFractionDigits: 2, maximumFractionDigits: 2 };
  return `$${new Intl.NumberFormat(language, digits).format(value)}`;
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

/** The date alone, for a column: `26.12.2026`. */
export function formatShortDay(date: Date, language: string): string {
  return new Intl.DateTimeFormat(language, {
    day: "2-digit",
    month: "2-digit",
    year: "numeric",
  }).format(date);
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
