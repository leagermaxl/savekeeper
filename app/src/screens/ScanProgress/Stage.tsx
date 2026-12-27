import { useTranslation } from "react-i18next";

import type { ScanProgressDto, ScanStageDto } from "../../bindings";
import { PathText } from "../../components/PathText";
import { Step } from "../../components/Step";
import { stageLabel } from "./stage-label";

interface Props {
  stage: ScanStageDto;
  progress: ScanProgressDto;
}

/** A step of the scan; the running one has its numbers and its folder below. */
export function Stage({ stage, progress }: Props) {
  const { t } = useTranslation();
  const { status, done, total } = stage;
  const running = status === "running";
  const bar =
    running && stage.stage !== "folders" && total !== null && total > 0
      ? { done: done ?? 0, total }
      : undefined;
  return (
    <Step
      status={status}
      label={t(stageLabel(stage.stage, progress.known))}
      numbers={bar && t("screen.scan.of", bar)}
      bar={bar}
    >
      {running && stage.stage !== "known" && (
        // The line keeps its height while there is no folder.
        <div className="h-5 text-text-secondary">
          {stage.current !== null && <PathText path={stage.current} />}
        </div>
      )}
      {stage.stage === "folders" && (running || done !== null) && (
        <p className="min-h-5 text-text-secondary tabular-nums">
          {done !== null && t("screen.scan.checked", { count: done })}
        </p>
      )}
      {running && progress.state.kind === "waiting_cloud" && (
        <p>{t("screen.scan.waiting_cloud")}</p>
      )}
      {running && progress.slow && <p>{t("screen.scan.slow")}</p>}
    </Step>
  );
}
