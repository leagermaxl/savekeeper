import type { CollectorToggles, ScanStage } from "../../bindings";

/** Key of the label of `stage`. The one of `known` names only what is looked for. */
export function stageLabel(stage: ScanStage, known: CollectorToggles): string {
  if (stage !== "known") {
    return `screen.scan.stage.${stage}`;
  }
  const names = [known.rules && "apps", known.games && "games", known.system && "windows"].filter(
    Boolean,
  );
  return `screen.scan.stage.known.${names.length === 3 ? "all" : names.join("_")}`;
}
