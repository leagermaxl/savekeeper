import { act, screen } from "@testing-library/react";
import { beforeEach, expect, test } from "vitest";

import { applyLanguage } from "../../../i18n";
import { useCloudStore } from "../../../store/cloud";
import { config, health, question, settings, settled } from "../../../test-backend";
import { open } from "../test-helpers";

beforeEach(() => {
  applyLanguage("ru");
});

// Contrast needs a layout: `styles/tokens.test.ts` checks it.
async function problems(): Promise<string[]> {
  const { default: axe } = await import("axe-core");
  const { violations } = await axe.run(document.body, {
    rules: { "color-contrast": { enabled: false } },
  });
  return violations
    .filter(({ impact }) => impact === "serious" || impact === "critical")
    .map(({ id, nodes }) => `${id}: ${nodes.map((it) => it.html).join(" ")}`);
}

test.each(["local", "cloud"] as const)(
  "0 serious problems of accessibility: %s, then the question of a scan",
  async (mode) => {
    const all = config();
    await open("ai", settings({ config: { ...all, llm: { ...all.llm, mode } } }), {
      find_llm_servers: [],
      probe_llm_server: null,
      get_recommended_models: [],
      llm_health_check: { ...health, status: "model_missing", pull_command: "ollama pull m" },
    });
    expect(await problems()).toEqual([]);
    act(() => {
      useCloudStore.getState().ask(question({ peek_count: 7 }));
    });
    await settled();
    expect(screen.getByRole("dialog")).toBeTruthy();
    expect(await problems()).toEqual([]);
  },
  30_000,
);
