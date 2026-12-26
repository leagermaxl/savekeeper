import type { CollectorToggles, Config, DriveInfo, LlmMode, ScanOptionsDto } from "../../bindings";
import { driveKey, type ScanChoice } from "../../store/scan-choice";

/** What can be looked for, in the order of the screen (SPEC-11 §4.15). */
export const COLLECTORS = ["games", "rules", "system", "heuristics"] as const satisfies readonly (
  keyof CollectorToggles
)[];

/** A drive the files of the user may be on. */
export interface DriveOption {
  drive: DriveInfo;
  /** The one with Windows: always searched. */
  system: boolean;
  checked: boolean;
}

/** What the next scan will do. */
export interface Chosen {
  collectors: CollectorToggles;
  drives: DriveOption[];
  llm: LlmMode;
  /** There is a key for the cloud AI. */
  cloudKey: boolean;
  /** Number of folders from the settings that are searched too. */
  extraRoots: number;
}

/** The part of the config the start screen depends on. */
export type StartConfig = Pick<Config, "heuristics" | "llm">;

/** Drives to choose from: internal ones are searched by default (SPEC-07 §4.3.1). */
export function driveOptions(
  drives: DriveInfo[],
  systemDrive: string | null,
  config: StartConfig,
  marks: ScanChoice["drives"],
): DriveOption[] {
  const all = config.heuristics.usr.scan_all_fixed_drives;
  return drives
    .map((drive) => ({ drive, system: drive.letter === systemDrive }))
    .filter(({ drive, system }) => system || drive.kind === "fixed" || drive.kind === "removable")
    .map(({ drive, system }) => {
      const internal = drive.kind === "fixed" && drive.bus !== "usb";
      return { drive, system, checked: system || (marks[driveKey(drive)] ?? (all && internal)) };
    });
}

/** The AI mode of the scan. Without a key the cloud cannot be chosen, whatever the config says. */
export function llmMode(
  config: StartConfig,
  chosen: LlmMode | undefined,
  cloudKey: boolean,
): LlmMode {
  const mode = chosen ?? config.llm.mode;
  return mode === "cloud" && !cloudKey ? "off" : mode;
}

/** Whether there is anything to look for. */
export function searchesAnything(collectors: CollectorToggles): boolean {
  return COLLECTORS.some((name) => collectors[name]);
}

/** What «Start scan» sends. */
export function scanOptions(
  collectors: CollectorToggles,
  drives: DriveOption[],
  llm: LlmMode,
): ScanOptionsDto {
  const letters = drives.filter((it) => it.checked).map((it) => it.drive.letter);
  return { drives: letters, collectors, llm };
}
