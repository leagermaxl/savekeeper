import { Check, Circle, CircleSlash, LoaderCircle } from "lucide-react";
import { useId } from "react";
import { useTranslation } from "react-i18next";

import type { ScanProgressDto, ScanStageDto, StageStatus } from "../../bindings";
import { PathText } from "../../components/PathText";
import { stageLabel } from "./stage-label";

const ICONS: Record<StageStatus, { Icon: typeof Check; look: string }> = {
  pending: { Icon: Circle, look: "text-control" },
  // Without motion if Windows says so: `index.css`.
  running: { Icon: LoaderCircle, look: "animate-spin text-accent" },
  done: { Icon: Check, look: "text-success" },
  skipped: { Icon: CircleSlash, look: "text-text-secondary" },
};

interface Props {
  stage: ScanStageDto;
  progress: ScanProgressDto;
}

/** A step of the scan; the running one has its numbers and its folder below. */
export function Stage({ stage, progress }: Props) {
  const { t } = useTranslation();
  const label = useId();
  const { status, done, total } = stage;
  const { Icon, look } = ICONS[status];
  const running = status === "running";
  const counted = running && stage.stage !== "folders" && total !== null && total > 0;
  return (
    <li aria-current={running ? "step" : undefined} className="flex gap-3">
      <Icon aria-hidden className={`mt-0.5 size-4 shrink-0 ${look}`} />
      <div className="min-w-0 flex-1">
        <div className={`flex gap-4 ${status === "pending" ? "text-text-secondary" : ""}`}>
          <span id={label} className={running ? "font-semibold" : ""}>
            {t(stageLabel(stage.stage, progress.known))}
          </span>
          {status === "skipped" ? (
            <span className="text-text-secondary">{t("screen.scan.state.skipped")}</span>
          ) : (
            <span className="sr-only">{t(`screen.scan.state.${status}`)}</span>
          )}
          {counted && (
            <span className="ml-auto tabular-nums">
              {t("screen.scan.of", { done: done ?? 0, total })}
            </span>
          )}
        </div>
        {counted && (
          <div
            role="progressbar"
            aria-labelledby={label}
            aria-valuemin={0}
            aria-valuenow={done ?? 0}
            aria-valuemax={total}
            className="my-1.5 h-1.5 overflow-hidden rounded-control border border-control bg-surface"
          >
            <div
              className="h-full bg-accent forced-color-adjust-none"
              style={{ width: `${String((100 * Math.min(done ?? 0, total)) / total)}%` }}
            />
          </div>
        )}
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
      </div>
    </li>
  );
}
