import type { TFunction } from "i18next";

import type { RestoreFindingDto } from "../../bindings";

/** What a row says: a key in `screen.restore.row` and its arguments. */
type Said = [key: string, args?: { count?: number; app?: string }];

/** What happens to a finding: the first case of the table in SPEC-13 §4.7 that fits. */
export function rowText(t: TFunction, finding: RestoreFindingDto): string {
  const [key, args = {}] = said(finding);
  const text = t(`screen.restore.row.${key}`, args);
  return finding.saved === "partial" ? `${text} · ${t("screen.restore.row.saved_partly")}` : text;
}

function said({ status, restorable, registry, is_registry, actions, conflicts, strategy }: RestoreFindingDto): Said {
  const { create, overwrite, rename, skip, identical, failed } = actions;
  switch (status.kind) {
    case "blocked":
      return [`blocked.${status.reason}`];
    case "unresolved":
      return status.reason.kind === "program_missing"
        ? ["program_missing", { app: status.reason.app }]
        : ["place_missing"];
    case "corrupted":
      return restorable ? ["damaged_partly", { count: failed.files }] : ["damaged"];
    case "ready":
      break;
  }
  if (registry) {
    return [registry.exists ? "registry_replace" : "registry_add"];
  }
  if (!restorable) {
    return [is_registry ? "registry_not_saved" : "empty"];
  }
  const written = create.files + overwrite.files + rename.files;
  if (identical.files > 0 && written + skip.files + failed.files === 0) {
    return ["in_place"];
  }
  if (conflicts > 0) {
    if ((strategy === "overwrite" || strategy === "newer_wins") && overwrite.files > 0) {
      return ["replace", { count: overwrite.files }];
    }
    if (strategy === "rename" && rename.files > 0) {
      return ["beside", { count: rename.files }];
    }
    // Also what cannot be replaced, or is newer than in the backup.
    return ["keep", { count: skip.files > 0 ? skip.files : conflicts }];
  }
  // Two files of the backup for one place: the second one gets another name.
  return ["create", { count: written }];
}
