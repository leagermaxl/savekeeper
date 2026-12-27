import { describe, expect, test } from "vitest";

import type { EvidenceSource, Finding } from "../../bindings";
import i18n from "../../i18n";
import { evidence, finding } from "../../test-findings";
import { findingReason, REASONS, type Reason } from "./reason";

const heuristic: EvidenceSource = { kind: "heuristic", heuristic_id: "h" };
const ludusavi: EvidenceSource = { kind: "ludusavi", game: "g", manifest_version: "1" };
const launcher: EvidenceSource = { kind: "launcher", launcher: "steam" };
const system: EvidenceSource = { kind: "system", exporter_id: "wifi" };
const llm: EvidenceSource = { kind: "llm", provider: "ollama", model: "m" };
const user: EvidenceSource = { kind: "user" };

const from = (source: EvidenceSource, more: Partial<Finding> = {}) => ({
  evidence: [evidence(source)],
  ...more,
});

/** Every row of the table of SPEC-11 §4.13, each one also with what the rows below it need. */
const ROWS: [Reason, Partial<Finding>][] = [
  ["user", { evidence: [evidence(), evidence(user)], tags: ["conflict"], category: "cache" }],
  ["alternative", { tags: ["conflict", "alternative"] }],
  ["conflict", { tags: ["needs_elevation", "conflict"], category: "cache" }],
  ["needs_elevation", { tags: ["too_large_default", "needs_elevation"] }],
  ["too_large", { tags: ["git-unsaved", "too_large_default"], category: "unknown" }],
  ["cache", { category: "cache", tags: ["git-unsaved"] }],
  ["reinstallable", { category: "reinstallable", tags: ["git-no-remote"] }],
  ["git_unsaved", { tags: ["git-no-remote", "git-unsaved"], category: "dev_environment" }],
  ["git_no_remote", { tags: ["git-no-remote"], category: "unknown" }],
  ["unknown", { category: "unknown" }],
  ["rule", { evidence: [evidence(launcher), evidence()] }],
  ["ludusavi", { evidence: [evidence(system), evidence(ludusavi)] }],
  ["launcher", { evidence: [evidence(heuristic), evidence(launcher)] }],
  ["system", { evidence: [evidence(heuristic), evidence(system)] }],
  ["looks_like_game", from(heuristic, { category: "game_save" })],
  ["looks_like_game", from(heuristic, { category: "game_config" })],
  ["your_files", from(heuristic, { category: "user_files" })],
  ["looks_like_app", from(heuristic, { category: "app_data" })],
  ["looks_like_app", { evidence: [evidence(llm), evidence(heuristic)] }],
  ["llm", from(llm)],
];

describe("the reason in a row", () => {
  test.each(ROWS)("%s", (reason, more) => {
    expect(findingReason(finding("a", more))).toBe(reason);
  });

  test("every reason is tested", () => {
    expect(new Set(ROWS.map(([reason]) => reason))).toEqual(new Set(REASONS));
  });

  test("of two sources with the same authority the surer one", () => {
    const both = (sure: number) => ({
      evidence: [
        evidence(ludusavi, { confidence: 0.5 }),
        evidence(launcher, { confidence: sure }),
      ],
    });
    expect(findingReason(finding("a", both(0.4)))).toBe("ludusavi");
    expect(findingReason(finding("a", both(0.6)))).toBe("launcher");
  });

  test("what came from a nested finding is not its own reason", () => {
    const via = (source: EvidenceSource) => evidence(source, { message_args: { via: "Child" } });
    const mixed = { evidence: [via(user), via({ kind: "rule", rule_id: "r" }), evidence(heuristic)] };
    expect(findingReason(finding("a", mixed))).toBe("looks_like_app");
    expect(findingReason(finding("a", { evidence: [via(user)] }))).toBe("unknown");
  });

  test.each(["ru", "en"])("fits into the column in %s", (lng) => {
    for (const reason of REASONS) {
      const key = `reason.${reason}`;
      expect(i18n.exists(key, { lngs: [lng] })).toBe(true);
      expect(i18n.t(key, { lng }).length).toBeLessThanOrEqual(40);
    }
  });
});
