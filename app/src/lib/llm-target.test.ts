import { expect, test } from "vitest";

import type { Config } from "../bindings";
import { config, settings } from "../test-backend";
import { llmTarget } from "./llm-target";

test.each<[Config["llm"]["mode"], boolean, ReturnType<typeof llmTarget>]>([
  ["off", true, undefined],
  ["off", false, undefined],
  ["local", true, "this_pc"],
  ["local", false, "outside"],
  ["cloud", true, "outside"],
])("mode %s, the server is on this computer: %s", (mode, is_local, expected) => {
  const all = config();
  const of = settings({
    config: { ...all, llm: { ...all.llm, mode } },
    local_endpoint: { is_local, encrypted: false },
  });
  expect(llmTarget(of)).toBe(expected);
});
