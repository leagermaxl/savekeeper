import type { TFunction } from "i18next";

import type { JournalDetailDto, JournalRecordDto } from "../../bindings";

/** Text of a message; the key if the UI has none for it. */
function messageText(t: TFunction, { message_key, args }: JournalDetailDto): string {
  return t(message_key, { ...args, defaultValue: message_key });
}

/** What has happened (SPEC-11 §4.17). */
export function recordTitle(t: TFunction, { kind, details }: JournalRecordDto): string {
  if (kind !== null && kind !== "action_failed") {
    return t(`screen.journal.kind.${kind}.title`);
  }
  const [first] = details;
  return first
    ? t(first.message_key, { ...first.args, defaultValue: t("screen.journal.unknown") })
    : t("screen.journal.unknown");
}

/** What it means for the user and what to do; only for the kinds of the program. */
export function recordHint(
  t: TFunction,
  { kind, source, count }: JournalRecordDto,
): string | undefined {
  if (kind === null || kind === "action_failed") {
    return undefined;
  }
  const key = `screen.journal.kind.${kind}`;
  if (kind !== "search_failed") {
    return t(`${key}.hint`, { count });
  }
  const what = source === null ? "" : t(`screen.journal.what.${source}`, { defaultValue: "" });
  return what === "" ? t(`${key}.hint_unknown_source`) : t(`${key}.hint`, { what });
}

export interface DetailLine {
  path: string | null;
  text: string;
  finding: string | null;
}

/** The lines of «Details»: none if the title says everything. */
export function detailLines(t: TFunction, record: JournalRecordDto): DetailLine[] {
  const title = recordTitle(t, record);
  return record.details
    .map((detail) => {
      const text = messageText(t, detail);
      const { path, finding, args } = detail;
      // The title of a failed command is its text; what the system has said is not in it.
      const known = record.kind === "action_failed" && text === title;
      return { path, finding, text: known ? (args["error"] ?? text) : text };
    })
    .filter(({ path, text }) => path !== null || text !== title);
}

/** A title in the middle of a name: «Scan again: a drive is not connected». */
export function nameWith(label: string, title: string): string {
  const [first = "", second = ""] = title;
  // Not an abbreviation: «AI», «ИИ».
  const abbreviation = second !== second.toLowerCase();
  return `${label}: ${abbreviation ? title : first.toLowerCase() + title.slice(first.length)}`;
}
