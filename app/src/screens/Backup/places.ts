import type { BackupEstimate, DriveInfo, EstimateBlocker, FsKind } from "../../bindings";
import { driveKey } from "../../store/scan-choice";

/** What Windows has to do with a place: a backup there may be lost with it. */
export type OnSystem = "drive" | "disk";

/** A drive the backup can go to. */
export interface Place {
  key: string;
  drive: DriveInfo;
  dir: string;
  onSystem: OnSystem | undefined;
}

/** Where the user wants the backup. */
export type Target = { kind: "drive"; key: string; letter: string } | { kind: "folder"; path: string };

/** Drives in the order of SPEC-11 §4.14: external, others, on the disk of Windows, Windows. */
export function places(drives: DriveInfo[], systemDrive: string | null): Place[] {
  const disks = drives.find(({ letter }) => letter === systemDrive)?.disk_numbers ?? [];
  const onSystem = ({ letter, disk_numbers }: DriveInfo): OnSystem | undefined => {
    if (letter === systemDrive) {
      return "drive";
    }
    return disk_numbers.some((disk) => disks.includes(disk)) ? "disk" : undefined;
  };
  const rank = ({ drive, onSystem }: Place) => {
    if (onSystem) {
      return onSystem === "disk" ? 2 : 3;
    }
    return drive.kind === "removable" || drive.bus === "usb" ? 0 : 1;
  };
  return drives
    .filter(({ kind }) => kind !== "cd_rom")
    .map((drive) => ({
      key: driveKey(drive),
      drive,
      dir: `${drive.letter}:\\`,
      onSystem: onSystem(drive),
    }))
    .sort((a, b) => rank(a) - rank(b) || a.drive.letter.localeCompare(b.drive.letter));
}

/** Free space as far as it is known: not of a network drive or an empty card reader. */
export function freeBytes({ drive }: Place): number | undefined {
  return drive.total_bytes > 0 ? drive.free_bytes : undefined;
}

/**
 * The folder does not exist or its network drive is not connected: 0 bytes say nothing. The
 * backend compares the space only on a volume it has found, so there 0 bytes are really 0.
 */
export function isGone({ blockers, free_bytes }: BackupEstimate): boolean {
  const has = (kind: EstimateBlocker["kind"]) => blockers.some((it) => it.kind === kind);
  return free_bytes === 0 && has("not_writable") && !has("insufficient_space");
}

const FS_NAMES = { ntfs: "NTFS", ex_fat: "exFAT", fat32: "FAT32", re_fs: "ReFS" };

/** The name of a file system; none for a network share or if it is not known. */
export function fsName(fs: FsKind): string | undefined {
  if (fs.kind === "network") {
    return undefined;
  }
  return fs.kind === "other" ? fs.name || undefined : FS_NAMES[fs.kind];
}

/** The root of a drive from the list is that drive, any other folder is a folder. */
export function targetOf(path: string, list: Place[]): Target {
  const place = list.find(({ dir }) => dir.toLowerCase() === path.toLowerCase());
  return place
    ? { kind: "drive", key: place.key, letter: place.drive.letter }
    : { kind: "folder", path };
}
