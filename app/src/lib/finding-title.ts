import i18n from "../i18n";

/** Between the name of a rule and its label, `TITLE_LABEL_SEPARATOR` of `sk-rules`. */
const SEPARATOR = " — ";

/** `Finding.title` for the user: parts that are i18n keys are translated (SPEC-11 §4.7). */
export function findingTitle(title: string): string {
  return title
    .split(SEPARATOR)
    .map((part) => (i18n.exists(part) ? i18n.t(part) : part))
    .join(SEPARATOR);
}
