import { invoke } from "@tauri-apps/api/core";

/**
 * The folder dialog of Windows; `null` if the user has closed it. The dialogs are the only commands
 * the page uses that are not of the program (SPEC-11 §4.8). It starts in `from`, if there is one.
 */
export function pickFolder(title: string, from?: string): Promise<string | null> {
  const start = from === undefined ? {} : { defaultPath: from };
  const options = { directory: true, title, ...start };
  return invoke<string | null>("plugin:dialog|open", { options });
}

/** The file dialog of Windows for a backup; `null` if the user has closed it. */
export function pickBackupFile(title: string, filter: string): Promise<string | null> {
  const filters = [{ name: filter, extensions: ["zip", "age"] }];
  return invoke<string | null>("plugin:dialog|open", { options: { title, filters } });
}
