import { isExternal } from "../api/llm";
import type { SettingsDto } from "../bindings";

/** Where the data for the AI go with these settings; `undefined` if it is off. */
export function llmTarget(settings: SettingsDto): "this_pc" | "outside" | undefined {
  if (settings.config.llm.mode === "off") {
    return undefined;
  }
  return isExternal(settings) ? "outside" : "this_pc";
}
