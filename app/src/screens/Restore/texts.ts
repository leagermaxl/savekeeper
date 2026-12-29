import type { TFunction } from "i18next";

/** Names from the backup in a sentence: there may be any number of them. */
const NAMES = 5;

/** «Steam, OBS Studio and 3 more». */
export function namesText(t: TFunction, names: string[]): string {
  const list = names.slice(0, NAMES).join(", ");
  const count = names.length - NAMES;
  return count > 0 ? t("screen.restore.names_more", { list, count }) : list;
}
