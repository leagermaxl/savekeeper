import { commands } from "../bindings";
import { applyLanguage } from "../i18n";
import { applyTheme } from "./theme";

/**
 * The language and the theme of the settings (SPEC-11 §4.11). To be awaited before the first
 * render: the window is still hidden. Without an answer the page looks like Windows.
 */
export async function applySavedLook(): Promise<void> {
  try {
    const { ui } = await commands.getConfig();
    applyLanguage(ui.language);
    applyTheme(ui.theme);
  } catch (error) {
    console.error(error);
    applyLanguage("auto");
    applyTheme("system");
  }
}
