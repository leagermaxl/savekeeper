import { invoke } from "@tauri-apps/api/core";

/**
 * The folder dialog of Windows; `null` if the user has closed it. It is the only command the
 * page uses that is not one of the program (SPEC-11 §4.8).
 */
export function pickFolder(title: string): Promise<string | null> {
  return invoke<string | null>("plugin:dialog|open", { options: { directory: true, title } });
}
