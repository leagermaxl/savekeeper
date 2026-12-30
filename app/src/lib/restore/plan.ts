/** What the page works out of a plan by itself (SPEC-13 §4.7). */
import type {
  FindingId,
  ProgramsInstalledDto,
  RestoreFindingDto,
  RestorePlanDto,
  RestoreWifiDto,
} from "../../bindings";

/** The buttons above the tree. */
export type RestoreFilter = "nowhere" | "conflicts" | "running";
export const RESTORE_FILTERS: RestoreFilter[] = ["nowhere", "conflicts", "running"];

/** What a restore of the wanted findings would write: the sums of Rust, but at once. */
export interface RestoreSums {
  /** Findings with a mark. */
  wanted: number;
  /** Those of them with something to write. */
  findings: number;
  bytes: number;
  /** Files that get replaced. */
  replaced: number;
}

export function sums(findings: RestoreFindingDto[], excluded: ReadonlySet<FindingId>): RestoreSums {
  const all = { wanted: 0, findings: 0, bytes: 0, replaced: 0 };
  for (const { id, restorable, registry, actions } of findings) {
    if (!restorable || excluded.has(id)) {
      continue;
    }
    const written = [actions.create, actions.overwrite, actions.rename];
    all.wanted += 1;
    all.findings += Number(registry !== null || written.some(({ files }) => files > 0));
    all.bytes += written.reduce((bytes, count) => bytes + count.bytes, 0);
    all.replaced += actions.overwrite.files;
  }
  return all;
}

/**
 * Whether the finding needs a folder of the user: it has none, or the one that was picked does
 * not do. A registry key has no folder at all.
 */
export function needsFolder(
  { id, status, is_registry }: RestoreFindingDto,
  picked: ReadonlyMap<string, string>,
): boolean {
  const isLost = status.kind === "unresolved" || (status.kind === "blocked" && picked.has(id));
  return isLost && !is_registry;
}

/** The names of the running programs and their findings: «Close: Chrome». */
export function running({ warnings }: RestorePlanDto): { apps: string[]; findings: Set<FindingId> } {
  const all = warnings.filter((it) => it.kind === "running_app");
  return {
    apps: [...new Set(all.map(({ app }) => app))],
    findings: new Set(all.flatMap(({ findings }) => findings)),
  };
}

/** The programs without which some findings have no place. */
export function missingApps({ findings }: RestorePlanDto): string[] {
  const names = findings.flatMap(({ status }) =>
    status.kind === "unresolved" && status.reason.kind === "program_missing"
      ? [status.reason.app]
      : [],
  );
  return [...new Set(names)];
}

/** Findings without a place. */
export function lacking({ findings }: RestorePlanDto): Set<FindingId> {
  return new Set(findings.filter((it) => it.status.kind === "unresolved").map(({ id }) => id));
}

/** Programs that an installation has brought or found. */
export function arrived({ programs }: ProgramsInstalledDto): string[] {
  return programs
    .filter(({ result }) => result === "installed" || result === "already_installed")
    .map(({ id }) => id);
}

/** Whether a network can be added: not one that is known here or is damaged. */
export function canAddNetworks({ networks, adapter }: RestoreWifiDto): boolean {
  return adapter !== false && networks.some(({ exists, damaged }) => !exists && !damaged);
}

/**
 * Whether the plan depends on something the user may have just changed outside of the program:
 * a program was closed or installed, a drive was plugged in, there is more room.
 */
export function dependsOnOutside({ warnings, findings, programs, wifi }: RestorePlanDto): boolean {
  return (
    warnings.some(({ kind }) => kind === "running_app" || kind === "insufficient_space") ||
    findings.some(({ status }) => status.kind === "unresolved") ||
    (programs !== null && programs.winget !== null && programs.winget !== "ready") ||
    wifi?.adapter === false
  );
}
