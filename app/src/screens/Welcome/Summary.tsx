import { TriangleAlert } from "lucide-react";
import { useTranslation } from "react-i18next";

import { formatList } from "../../lib/format";
import { COLLECTORS, type Chosen } from "./scan-options";

/** What and where will be searched, in a few short sentences (SPEC-11 §4.15). */
export function Summary({ collectors, drives, llm, extraRoots }: Chosen) {
  const { t, i18n } = useTranslation();
  const off = COLLECTORS.filter((name) => !collectors[name]);
  const letters = drives.filter((it) => it.checked).map((it) => `${it.drive.letter}:`);
  const sentences = [
    off.length === 0
      ? t("screen.welcome.summary.all")
      : t("screen.welcome.summary.without", {
          list: off.map((name) => t(`screen.welcome.without.${name}`)).join(", "),
        }),
  ];
  // Drives and folders matter only to the search for the files of the user.
  if (collectors.heuristics) {
    if (letters.length > 0) {
      const key = letters.length === 1 ? "drive" : "drives";
      const list = formatList(letters, i18n.language);
      sentences.push(t(`screen.welcome.summary.${key}`, { drives: list }));
    }
    if (extraRoots > 0) {
      sentences.push(t("screen.welcome.summary.extra_roots", { count: extraRoots }));
    }
  }
  sentences.push(t(`screen.welcome.summary.llm.${llm}`));
  return (
    <span className={off.length === 0 ? "text-text-secondary" : "text-warning"}>
      {off.length > 0 && (
        <TriangleAlert aria-hidden className="mr-1.5 inline size-4 align-text-bottom" />
      )}
      {sentences.join(" ")}
    </span>
  );
}
