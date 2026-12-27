import type { BackupPhase, StageStatus } from "../../bindings";
import type { Backup, PhaseProgress } from "../../store/backup";

/** Lines of the screen (SPEC-11 §4.14). `Finish` has none. */
export type StageName = "system" | "files" | "verify" | "encrypt";

const PHASES: Record<StageName, BackupPhase[]> = {
  system: ["exports", "registry"],
  files: ["files"],
  verify: ["verify"],
  encrypt: ["encrypt", "check_encrypted"],
};
const ORDER: StageName[] = ["system", "files", "verify", "encrypt"];

export interface StageLine {
  name: StageName;
  status: StageStatus;
}

/** The phase that is running, or that ran before the page was reloaded. */
export function currentPhase({ progress, seen }: Backup): BackupPhase | undefined {
  return progress?.phase ?? seen.at(-1);
}

/** The lines and how far each of them is; a stage that had nothing to do is skipped. */
export function stagesOf(backup: Backup): StageLine[] {
  const { plan, seen, locked } = backup;
  const phase = currentPhase(backup);
  const began = (name: StageName) => PHASES[name].some((it) => seen.includes(it));
  const current =
    phase === undefined
      ? -1
      : phase === "finish"
        ? ORDER.length
        : ORDER.findIndex((name) => PHASES[name].includes(phase));
  const isShown = (name: StageName) => {
    // Until the settings are known, only what is always there or has already begun.
    if (name === "verify" || name === "encrypt") {
      return plan?.[name] === true || began(name);
    }
    return true;
  };
  return ORDER.map((name, index): StageLine => {
    if (index < current) {
      return { name, status: began(name) ? "done" : "skipped" };
    }
    // While the user is asked nothing runs.
    const running = index === current && !(locked && !locked.answered);
    return { name, status: running ? "running" : "pending" };
  }).filter(({ name }) => isShown(name));
}

/** The speed and the rest are not shown before: the first seconds say nothing. */
const WARM_UP = 3000;

/** Bytes per second in the running phase and the time to its end, if they can be known. */
export function speedOf({
  startedAt,
  first,
  last,
}: PhaseProgress): { speed: number; left: number } | undefined {
  if (!first || !last || last.at - startedAt < WARM_UP || last.at <= first.at) {
    return undefined;
  }
  // The numbers of `Files` go on from the ones of the system data.
  const done = last.numbers.bytes_done - first.numbers.bytes_done;
  const speed = (done / (last.at - first.at)) * 1000;
  if (speed <= 0) {
    return undefined;
  }
  const rest = Math.max(0, last.numbers.bytes_total - last.numbers.bytes_done);
  return { speed, left: (rest / speed) * 1000 };
}
