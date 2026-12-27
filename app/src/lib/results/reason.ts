import type { Evidence, EvidenceSource, Finding } from "../../bindings";
import { ownEvidence } from "./finding";

/** Keys of `reason.*`, in the order of the table (SPEC-11 §4.13). */
export const REASONS = [
  "user",
  "alternative",
  "conflict",
  "needs_elevation",
  "too_large",
  "cache",
  "reinstallable",
  "git_unsaved",
  "git_no_remote",
  "unknown",
  "rule",
  "ludusavi",
  "launcher",
  "system",
  "looks_like_game",
  "your_files",
  "looks_like_app",
  "llm",
] as const;

export type Reason = (typeof REASONS)[number];

/** How much a source is trusted (SPEC-09 §4.2). */
const PRIORITY: Record<EvidenceSource["kind"], number> = {
  user: 6,
  rule: 5,
  ludusavi: 4,
  launcher: 4,
  system: 3,
  heuristic: 2,
  llm: 1,
};

function mostTrusted(evidence: Evidence[]): Evidence | undefined {
  return evidence.reduce<Evidence | undefined>((best, it) => {
    const difference = best
      ? PRIORITY[it.source.kind] - PRIORITY[best.source.kind] || it.confidence - best.confidence
      : 1;
    return difference > 0 ? it : best;
  }, undefined);
}

/** The short reason in the row of a finding: the first one that applies. */
export function findingReason(finding: Finding): Reason {
  const { tags, category } = finding;
  const has = (tag: string) => tags.includes(tag);
  const source = mostTrusted(ownEvidence(finding))?.source.kind;
  const looksLikeGame = category === "game_save" || category === "game_config";
  const checks: [boolean, Reason][] = [
    [source === "user", "user"],
    [has("alternative"), "alternative"],
    [has("conflict"), "conflict"],
    [has("needs_elevation"), "needs_elevation"],
    [has("too_large_default"), "too_large"],
    [category === "cache", "cache"],
    [category === "reinstallable", "reinstallable"],
    [has("git-unsaved"), "git_unsaved"],
    [has("git-no-remote"), "git_no_remote"],
    [category === "unknown", "unknown"],
    [source === "rule", "rule"],
    [source === "ludusavi", "ludusavi"],
    [source === "launcher", "launcher"],
    [source === "system", "system"],
    [source === "heuristic" && looksLikeGame, "looks_like_game"],
    [source === "heuristic" && category === "user_files", "your_files"],
    [source === "heuristic", "looks_like_app"],
    [source === "llm", "llm"],
  ];
  // Every finding has evidence of its own (SPEC-00 P3); without it nothing is known.
  return checks.find(([applies]) => applies)?.[1] ?? "unknown";
}
