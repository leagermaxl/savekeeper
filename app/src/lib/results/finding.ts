import type { TFunction } from "i18next";

import type { Evidence, EvidenceSource, Finding } from "../../bindings";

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

/** What `target` is, for the search: its path as a template, a registry key or an export. */
export function targetText({ target }: Finding): string {
  switch (target.kind) {
    case "file_set":
      return target.root;
    case "file":
      return target.path;
    case "registry":
      return `${target.hive.toUpperCase()}\\${target.key}`;
    case "system_export":
      return target.exporter_id;
  }
}

/** Assumed size of what is exported only during the backup (SPEC-10 §4.6). */
const EXPORT_BYTES = 1024 * 1024;

/** The size as `SelectionTotals` counts it; `undefined` if the scan does not know it. */
export function findingBytes({ stats, target }: Finding): number | undefined {
  if (stats) {
    return stats.total_bytes;
  }
  return target.kind === "registry" || target.kind === "system_export" ? EXPORT_BYTES : undefined;
}

/** Whether it has passwords, keys and the like; the same rule as in `SelectionTotals`. */
export function isSensitive({ sensitivity, category }: Finding): boolean {
  return sensitivity === "high" || category === "credentials";
}

/**
 * The evidence of the finding itself: `via` marks what came from a nested one, a reason that is
 * not its own (SPEC-09 §4.4).
 */
export function ownEvidence({ evidence }: Finding): Evidence[] {
  return evidence.filter(({ message_args }) => !("via" in message_args));
}

/** The kinds of sources for the filter (SPEC-11 FR-11-04). */
export type EvidenceKind = "rule" | "games" | "system" | "heuristic" | "llm" | "user";

export const EVIDENCE_KINDS: EvidenceKind[] = [
  "rule",
  "games",
  "system",
  "heuristic",
  "llm",
  "user",
];

export function evidenceKind({ kind }: EvidenceSource): EvidenceKind {
  return kind === "ludusavi" || kind === "launcher" ? "games" : kind;
}

/** The buttons of «Worth checking» (SPEC-11 §4.13). */
export type ReviewKind = "unknown" | "too_large" | "needs_elevation" | "conflict";

export const REVIEW_KINDS: ReviewKind[] = ["unknown", "too_large", "needs_elevation", "conflict"];

const NO_KINDS: ReviewKind[] = [];

/** Under which buttons a finding is; one may be under several. */
export function reviewKinds(finding: Finding): ReviewKind[] {
  const { tags, category } = finding;
  if (tags.length === 0 && category !== "unknown") {
    // Most findings of a large report.
    return NO_KINDS;
  }
  const has = (tag: string) => tags.includes(tag);
  if (
    has("nested") ||
    has("alternative") ||
    ownEvidence(finding).some(({ source }) => source.kind === "user")
  ) {
    return [];
  }
  const is: Record<ReviewKind, boolean> = {
    unknown: category === "unknown",
    too_large: has("too_large_default"),
    needs_elevation: has("needs_elevation"),
    conflict: has("conflict"),
  };
  return REVIEW_KINDS.filter((kind) => is[kind]);
}
