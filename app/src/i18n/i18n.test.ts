import { afterEach, describe, expect, test, vi } from "vitest";

import { errorText } from "../api/errors";
import i18n, { applyLanguage, detectLanguage, texts, type Language, type Texts } from ".";

afterEach(() => {
  vi.restoreAllMocks();
  applyLanguage("en");
});

const LANGUAGES: Language[] = ["ru", "en"];

/** Full keys and their texts. */
function flatten(texts: Texts, prefix = ""): [string, string][] {
  return Object.entries(texts).flatMap(([key, value]) =>
    typeof value === "string"
      ? [[prefix + key, value] as [string, string]]
      : flatten(value, `${prefix}${key}.`),
  );
}

/** Differences between two languages and mistakes inside each one (SPEC-11 §4.7). */
function problems(languages: Record<Language, Texts>): string[] {
  const found: string[] = [];
  const args: Record<string, Map<string, string>> = {};
  for (const language of LANGUAGES) {
    const all = new Map(flatten(languages[language]));
    const forms = new Map<string, Set<string>>();
    const byKey = new Map<string, Set<string>>();
    for (const [key, text] of all) {
      const [, base = key, form] = /^(.+)_(zero|one|two|few|many|other)$/.exec(key) ?? [];
      const plural = form !== undefined && all.has(`${base}_other`);
      const name = plural ? base : key;
      if (plural) {
        forms.set(base, (forms.get(base) ?? new Set()).add(form));
      }
      const names = byKey.get(name) ?? new Set();
      for (const [, arg = ""] of text.matchAll(/\{\{\s*([^},\s]+)[^}]*\}\}/g)) {
        names.add(arg);
      }
      byKey.set(name, names);
      if (text.trim() === "") {
        found.push(`${language}: ${key} is empty`);
      }
      if (/[.:]/.test(key.split(".").pop() ?? "") || /:/.test(key)) {
        found.push(`${language}: ${key} is not a valid key`);
      }
      // `$t(key)` or `$t(key.{{arg}})`: then there must be texts under `key`.
      for (const [, reference = ""] of text.matchAll(/\$t\(([^)]*)\)/g)) {
        const [target = ""] = reference.split("{{");
        const known = reference.includes("{{")
          ? [...all.keys()].some((other) => other.startsWith(target))
          : all.has(target);
        if (!known) {
          found.push(`${language}: ${key} refers to ${reference}`);
        }
      }
    }
    const needed = new Intl.PluralRules(language).resolvedOptions().pluralCategories;
    for (const [base, present] of forms) {
      for (const form of needed.filter((it) => !present.has(it))) {
        found.push(`${language}: ${base} has no form ${form}`);
      }
    }
    args[language] = new Map([...byKey].map(([key, names]) => [key, [...names].sort().join()]));
  }
  const [ru, en] = [args["ru"], args["en"]];
  for (const key of new Set([...(ru?.keys() ?? []), ...(en?.keys() ?? [])])) {
    const [inRu, inEn] = [ru?.get(key), en?.get(key)];
    if (inRu === undefined || inEn === undefined) {
      found.push(`${key} is only in ${inRu === undefined ? "en" : "ru"}`);
    } else if (inRu !== inEn) {
      found.push(`${key}: arguments ${inRu} in ru, ${inEn} in en`);
    }
  }
  return found;
}

describe("resources", () => {
  test("ru and en have the same keys and arguments, references resolve", () => {
    const languages = { ru: texts("ru"), en: texts("en") };
    expect(Object.keys(languages.ru)).toContain("rules");
    expect(flatten(languages.ru).length).toBeGreaterThan(300);
    expect(problems(languages)).toEqual([]);
  });

  test("every kind of mistake is found", () => {
    const ru: Texts = {
      only_ru: "а",
      args: "{{a}}",
      empty: " ",
      count_one: "{{count}} файл",
      count_other: "{{count}} файла",
      nested: "$t(x.none) $t(gone.{{a}}) $t(args)",
    };
    const en: Texts = {
      args: "{{b}}",
      empty: "x",
      count_one: "{{count}} file",
      count_other: "{{count}} files",
      nested: "$t(args) {{a}}",
      only_en: "a",
    };
    expect(problems({ ru, en })).toEqual([
      "ru: empty is empty",
      "ru: nested refers to x.none",
      "ru: nested refers to gone.{{a}}",
      "ru: count has no form few",
      "ru: count has no form many",
      "only_ru is only in ru",
      "args: arguments a in ru, b in en",
      "only_en is only in en",
    ]);
  });

  test("every error code of the backend has a text", () => {
    const sources = import.meta.glob<string>(
      ["../../src-tauri/src/**/*.rs", "!../../src-tauri/src/**/*_tests.rs"],
      { eager: true, query: "?raw", import: "default" },
    );
    const codes = Object.values(sources).flatMap((code) =>
      [...code.matchAll(/CmdError::new\(\s*"(\w+)"/g)].map(([, name = ""]) => name),
    );
    expect(codes).toContain("no_data_dir");
    for (const language of LANGUAGES) {
      const missing = codes.filter((code) => !i18n.exists(`error.${code}`, { lngs: [language] }));
      expect(missing).toEqual([]);
    }
  });
});

describe("language", () => {
  test.each([
    ["ru", "ru"],
    ["ru-RU", "ru"],
    ["RU-by", "ru"],
    ["en-US", "en"],
    ["uk-UA", "en"],
    ["de", "en"],
    ["rue", "en"],
    ["", "en"],
  ])("%s is %s", (tag, language) => {
    expect(detectLanguage(tag)).toBe(language);
  });

  test("auto is the language of the system, a chosen one replaces it at once", () => {
    vi.spyOn(navigator, "language", "get").mockReturnValue("ru-RU");
    applyLanguage("auto");
    expect(document.documentElement.lang).toBe("ru");
    expect(i18n.t("screen.common.back")).toBe("Назад");

    applyLanguage("en");
    expect(document.documentElement.lang).toBe("en");
    expect(i18n.t("screen.common.back")).toBe("Back");

    applyLanguage("ru");
    expect(document.documentElement.lang).toBe("ru");
  });
});

describe("messages of the backend", () => {
  test("arguments and references", () => {
    expect(
      i18n.t("issue.games.steam_library_unavailable", { reason: "locked", path: "D:\\Games" }),
    ).toContain("(the file is in use by another program)");
  });

  test("a value is not a template and is not escaped by i18next", () => {
    i18n.addResource("en", "translation", "test.value", "a {{value}} b {{missing}}");
    expect(i18n.t("test.value", { value: "$t(screen.common.back) <{{x}}> & D:\\a/b" })).toBe(
      "a $t(screen.common.back) <{{x}}> & D:\\a/b b {{missing}}",
    );
  });

  test("the text of an error", () => {
    const error = { code: "no_data_dir", message_key: "error.no_data_dir", args: {}, journal_id: null };
    expect(errorText(error)).toMatch(/^There is no folder/);
    expect(errorText({ ...error, code: "new", message_key: "error.new" })).toBe("new");
    expect(errorText("app_info not allowed")).toBe("app_info not allowed");
  });
});
