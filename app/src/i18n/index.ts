import i18n from "i18next";
import { initReactI18next } from "react-i18next";

import type { UiLanguage } from "../bindings";
import { formatBytes } from "../lib/format";

export type Language = "ru" | "en";

/** Texts of a file: nested objects with strings. */
export interface Texts {
  [key: string]: string | Texts;
}

/** `./<language>/<file>.json`; a new file needs no change here. */
const files = import.meta.glob<Texts>("./{ru,en}/*.json", { eager: true, import: "default" });

/** Texts of `language`. The file name is the first segment of a key (SPEC-11 §4.7). */
export function texts(language: Language): Texts {
  const prefix = `./${language}/`;
  return Object.fromEntries(
    Object.entries(files)
      .filter(([path]) => path.startsWith(prefix))
      .map(([path, content]) => [path.slice(prefix.length, -".json".length), content]),
  );
}

/**
 * The language for a BCP 47 tag, e.g. `ru-RU`. Everything but Russian is English, like in the
 * reports that Rust writes.
 */
export function detectLanguage(tag: string): Language {
  return /^ru(-|$)/i.test(tag) ? "ru" : "en";
}

/** Applies `config.ui.language` at once, without a restart (SPEC-11 FR-11-12). */
export function applyLanguage(language: UiLanguage): void {
  void i18n.changeLanguage(language === "auto" ? detectLanguage(navigator.language) : language);
}

i18n.on("languageChanged", (language) => {
  document.documentElement.lang = language;
});

void i18n.use(initReactI18next).init({
  resources: { ru: { translation: texts("ru") }, en: { translation: texts("en") } },
  lng: detectLanguage(navigator.language),
  fallbackLng: "en",
  // The resources are here already, so the first render has texts.
  initAsync: false,
  // Keys contain no `:`, but `Finding.title` may be looked up as a key.
  nsSeparator: false,
  // React escapes texts itself.
  interpolation: { escapeValue: false },
});

// `{{required, bytes}}`: Rust sends sizes as numbers in texts.
i18n.services.formatter?.add("bytes", (value, language) =>
  formatBytes(Number(value), language ?? "en"),
);

export default i18n;
