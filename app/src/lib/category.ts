import {
  AppWindow,
  CircleHelp,
  CodeXml,
  Database,
  Download,
  Files,
  Gamepad2,
  KeyRound,
  MonitorCog,
  Save,
  Trash2,
  type LucideIcon,
} from "lucide-react";

import type { Category } from "../bindings";

/** The categories in the order they are shown in, also in the report of a backup (SPEC-02 §2.3). */
export const CATEGORIES: Category[] = [
  "game_save",
  "game_config",
  "app_config",
  "app_data",
  "user_files",
  "dev_environment",
  "credentials",
  "system_settings",
  "reinstallable",
  "cache",
  "unknown",
];

/** Categories differ by the icon and the name, they have no colors (SPEC-11 §4.11). */
export const CATEGORY_ICONS: Record<Category, LucideIcon> = {
  game_save: Save,
  game_config: Gamepad2,
  app_config: AppWindow,
  app_data: Database,
  user_files: Files,
  dev_environment: CodeXml,
  credentials: KeyRound,
  system_settings: MonitorCog,
  reinstallable: Download,
  cache: Trash2,
  unknown: CircleHelp,
};

/** Data that comes back without a backup: its rows are muted. */
export function isRestorable(category: Category): boolean {
  return category === "reinstallable" || category === "cache";
}
