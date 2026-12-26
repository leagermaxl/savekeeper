import { invoke } from "@tauri-apps/api/core";

import type { AppInfo } from "../bindings";

// Written by hand until the types of the commands are generated into bindings.ts too (T-11-02).

export type AppLink =
  | "project"
  | "releases"
  | "ludusavi_manifest"
  | "ludusavi_license"
  | "pcgw_license";

export interface AppInfoDto {
  info: AppInfo;
  links: Partial<Record<AppLink, string>>;
}

/** What every failed command rejects with. */
export interface CmdError {
  code: string;
  message_key: string;
  args: Record<string, string>;
  journal_id: string | null;
}

export function getAppInfo(): Promise<AppInfoDto> {
  return invoke<AppInfoDto>("app_info");
}

/** Tauri itself rejects with a plain string, e.g. when a command is not allowed. */
export function isCmdError(error: unknown): error is CmdError {
  return typeof error === "object" && error !== null && "code" in error && "message_key" in error;
}
