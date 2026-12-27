import type { TFunction } from "i18next";

/** Between the parts of `Finding.title` (SPEC-04 §4.2, `TITLE_LABEL_SEPARATOR`). */
const TITLE_SEPARATOR = " — ";

/** Looks like an i18n key: most titles do not, and a lookup of 100,000 of them takes long. */
const KEY = /^[a-z][\w-]*(\.[\w-]+)+$/;

/** The title for the user: every part that is an i18n key is translated (SPEC-11 §4.7). */
export function findingTitle(t: TFunction, title: string): string {
  return title
    .split(TITLE_SEPARATOR)
    .map((part) => (KEY.test(part) ? t(part, { defaultValue: part }) : part))
    .join(TITLE_SEPARATOR);
}
