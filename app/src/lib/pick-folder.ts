import { invoke } from "@tauri-apps/api/core";

/**
 * The folder dialog of Windows; `null` if the user has closed it. It is the only command the
 * page uses that is not one of the program (SPEC-11 §4.8). It starts in `from`, if there is one.
 */
export function pickFolder(title: string, from?: string): Promise<string | null> {
  const start = from === undefined ? {} : { defaultPath: from };
  const options = { directory: true, title, ...start };
  return invoke<string | null>("plugin:dialog|open", { options });
}
