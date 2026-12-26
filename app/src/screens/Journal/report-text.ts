import {
  commands,
  type AppInfo,
  type JournalDetailDto,
  type JournalDto,
  type JournalRecordDto,
  type JournalScan,
  type OsInfo,
} from "../../bindings";

/** Lines of a record in the text. */
const MAX_LINES = 20;
/** Size of the whole text in UTF-8. */
const MAX_BYTES = 60 * 1024;
const TRUNCATED = "truncated";

/**
 * The text for a bug report (SPEC-11 §4.17): always English, with keys and arguments, because a
 * developer reads it. The messages have been cleaned by Rust.
 */
export async function reportText(journal: JournalDto): Promise<string> {
  const [app, environment] = await Promise.allSettled([
    commands.appInfo(),
    commands.getEnvironment(),
  ]);
  return formatReport(
    journal,
    // Without them the messages are still worth sending.
    app.status === "fulfilled" ? app.value.info : undefined,
    environment.status === "fulfilled" ? environment.value.os : undefined,
  );
}

export function formatReport(
  { scan, records }: JournalDto,
  app: AppInfo | undefined,
  os: OsInfo | undefined,
): string {
  const lines = [
    app ? appLine(app) : "SaveKeeper, unknown version",
    os ? `${os.product} ${os.build}` : "Unknown version of Windows",
    `Scan: ${scanLine(scan)}`,
    ...(records.length > 0 ? ["", ...records.flatMap(recordLines)] : []),
  ];
  return limited(lines);
}

function appLine({ version, build_date, portable }: AppInfo): string {
  // `0.3.0+ga1b2c3d.dirty`.
  const [number = "", build = ""] = version.split("+");
  const place = portable ? "portable" : "not portable";
  return `SaveKeeper ${number} (${build.replace(/^g/, "")}, ${build_date}), ${place}`;
}

function scanLine(scan: JournalScan): string {
  switch (scan.kind) {
    case "none":
      return "none";
    case "running":
      return "running";
    case "failed":
      return ["failed", scan.error.code, ...args(scan.error.args)].join(" | ");
    case "report":
      return `${date(scan.finished_at)} ${time(scan.finished_at)}, ${String(scan.findings)} findings`;
  }
}

function recordLines(record: JournalRecordDto): string[] {
  const { section, origin, count, details, details_total, at } = record;
  // `scan:<key>` for a message the program does not know.
  const kind = record.kind ?? record.id.slice(origin.length + 1);
  const head = [kind, origin, count, ...(at === null ? [] : [time(at)])].join(", ");
  const shown = details.slice(0, MAX_LINES).map(detailLine);
  const more = details_total - shown.length;
  return [`[${section}] ${head}`, ...shown, ...(more > 0 ? [`  +${String(more)} more`] : [])];
}

function detailLine({ message_key, path, args: values }: JournalDetailDto): string {
  const key = message_key.replace(/^error\./, "");
  return `  ${[key, ...(path === null ? [] : [oneLine(path)]), ...args(values)].join(" | ")}`;
}

function args(values: Record<string, string>): string[] {
  return Object.entries(values).map(([name, value]) => `${name}=${oneLine(value)}`);
}

/** A line of the text is one message, whatever the system has put into it. */
function oneLine(text: string): string {
  return text.replace(/\s*[\r\n]+\s*/g, " ").trim();
}

const two = (value: number) => String(value).padStart(2, "0");

/** `2026-12-25` in local time. */
function date(at: string): string {
  const day = new Date(at);
  return `${String(day.getFullYear())}-${two(day.getMonth() + 1)}-${two(day.getDate())}`;
}

/** `14:20` in local time. */
function time(at: string): string {
  const moment = new Date(at);
  return `${two(moment.getHours())}:${two(moment.getMinutes())}`;
}

/** Whole lines up to the limit. */
function limited(lines: string[]): string {
  const size = (line: string) => new TextEncoder().encode(line).length + 1;
  const total = lines.reduce((sum, line) => sum + size(line), 0);
  if (total <= MAX_BYTES) {
    return lines.join("\n");
  }
  let left = MAX_BYTES - size(TRUNCATED);
  const end = lines.findIndex((line) => (left -= size(line)) < 0);
  return [...lines.slice(0, end), TRUNCATED].join("\n");
}
