import { useTranslation } from "react-i18next";

import type { RestorePlanDto, RestoreWarningDto } from "../../bindings";
import { Warning } from "../../components/Warning";
import { findingTitle } from "../../lib/finding-title";
import { formatBytes } from "../../lib/format";
import { namesText } from "./texts";

/** What the user should know about the backup; only what fits (SPEC-13 §4.7). */
export function Facts({ plan }: { plan: RestorePlanDto }) {
  const texts = useFacts(plan);
  if (texts.length === 0) {
    return null;
  }
  return (
    <ul className="flex flex-col gap-1 px-6 pt-3 select-text">
      {texts.map(({ text, serious }, index) => (
        <li key={index}>{serious ? <Warning>{text}</Warning> : text}</li>
      ))}
    </ul>
  );
}

interface Fact {
  text: string;
  /** Not only news: something may go wrong. */
  serious: boolean;
}

function useFacts({ warnings, findings }: RestorePlanDto): Fact[] {
  const { t, i18n } = useTranslation();
  const fact = (key: string, args: Record<string, string> = {}, serious = false): Fact => ({
    text: t(`screen.restore.fact.${key}`, args),
    serious,
  });
  const toFact = (warning: RestoreWarningDto): Fact[] => {
    switch (warning.kind) {
      case "incomplete_backup":
        return [
          // Not a mistake of the backup itself: only some files were missing even then.
          warning.status === "complete_with_issues"
            ? fact("with_issues", {}, true)
            : fact("incomplete_backup", {}, true),
        ];
      case "different_machine":
        return [fact("different_machine", { machine: warning.machine })];
      case "different_user":
        return [fact("different_user", { old: warning.old, new: warning.new })];
      case "one_drive_missing":
      case "one_drive_new":
        return [fact(warning.kind)];
      case "different_drive_letter":
        return [fact("different_drive_letter", { drive: warning.drive }, true)];
      case "steam_account_changed":
        return [fact("steam_account_changed", { to: warning.to }, true)];
      case "starts_programs": {
        const ids = new Set(warning.findings);
        const titles = findings
          .filter(({ id }) => ids.has(id))
          .map(({ title }) => findingTitle(t, title));
        return [fact("starts_programs", { titles: namesText(t, titles) }, true)];
      }
      case "insufficient_space": {
        const { drive, missing } = warning;
        const size = formatBytes(missing, i18n.language);
        // A volume without a letter has a path.
        const key = drive.length === 1 ? "insufficient_space" : "insufficient_space_path";
        return [fact(key, { drive, size }, true)];
      }
      case "running_app":
        // It has a button above the tree.
        return [];
    }
  };
  return warnings.flatMap(toFact);
}
