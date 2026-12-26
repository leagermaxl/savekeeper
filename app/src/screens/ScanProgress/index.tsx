import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { errorText } from "../../api/errors";
import type { ScanProgressDto } from "../../bindings";
import { Button } from "../../components/Button";
import { ScreenLayout } from "../../components/ScreenLayout";
import { formatDuration } from "../../lib/format";
import { useAppStore } from "../../store/app";
import { useJobStore, type ScanSnapshot } from "../../store/job";
import { useJournalStore } from "../../store/journal";
import { Failed } from "./Failed";
import { Stage } from "./Stage";
import { stageLabel } from "./stage-label";
import { Stop } from "./Stop";

/** The running scan (SPEC-11 §4.18), or why the last one has failed. */
export function ScanProgress() {
  const { t } = useTranslation();
  const scan = useJobStore((state) => state.scan);
  const progress = scan?.progress;
  const error = progress?.state.kind === "failed" ? progress.state.error : undefined;
  return (
    <>
      <p role="status" className="sr-only">
        {useAnnouncement(progress)}
      </p>
      {/* After a failure the title is another one: it takes the focus of the buttons. */}
      <ScreenLayout
        key={error ? "failed" : "running"}
        title={t(error ? "screen.scan.failed" : "screen.scan.title")}
      >
        {error ? (
          <p className="mt-2 select-text">{errorText(error)}</p>
        ) : (
          <p className="mt-2 text-text-secondary">{t("screen.scan.hint")}</p>
        )}
        <Stages progress={progress} />
        {error ? (
          <Failed />
        ) : (
          <>
            {scan && <Numbers scan={scan} />}
            <div className="mt-6">
              <Stop progress={progress} />
            </div>
          </>
        )}
      </ScreenLayout>
    </>
  );
}

function Stages({ progress }: { progress: ScanProgressDto | undefined }) {
  const failed = progress?.state.kind === "failed";
  const stages = progress?.stages.filter(
    ({ status }) => !failed || status === "done" || status === "skipped",
  );
  return (
    progress &&
    stages &&
    stages.length > 0 && (
      <ol className="mt-6 flex flex-col gap-3">
        {stages.map((stage) => (
          <Stage key={stage.stage} stage={stage} progress={progress} />
        ))}
      </ol>
    )
  );
}

/** What was found and how long it takes. The time goes on between two snapshots. */
function Numbers({ scan: { progress, receivedAt } }: { scan: ScanSnapshot }) {
  const { t, i18n } = useTranslation();
  // Not `receivedAt`: after a visit to the Journal the snapshot may be old.
  const [now, setNow] = useState(() => performance.now());
  const waiting = progress.state.kind === "waiting_cloud";
  useEffect(() => {
    if (waiting) {
      return;
    }
    const timer = setInterval(() => {
      setNow(performance.now());
    }, 500);
    return () => {
      clearInterval(timer);
    };
  }, [waiting]);

  const warnings = useJournalStore((state) => state.scanAttention);
  const elapsed = progress.elapsed_ms + (waiting ? 0 : Math.max(0, now - receivedAt));
  return (
    <div className="mt-6 tabular-nums">
      <p>
        {progress.found !== null && `${t("screen.scan.found", { count: progress.found })} · `}
        {t("screen.scan.elapsed", { time: formatDuration(elapsed, i18n.language) })}
      </p>
      {/* The lines are always there, so that the button below does not jump. */}
      <p className="mt-1 min-h-6">
        {warnings > 0 && (
          <Button
            variant="link"
            data-return-focus="warnings"
            onClick={() => {
              useAppStore.getState().openJournal();
            }}
          >
            {t("screen.scan.warnings", { count: warnings })}
          </Button>
        )}
      </p>
      <p className="mt-1 min-h-5">
        {progress.state.kind === "finishing" && t("screen.scan.finishing")}
      </p>
    </div>
  );
}

/** What a screen reader says by itself: steps and the end, but neither numbers nor folders. */
function useAnnouncement(progress: ScanProgressDto | undefined): string {
  const { t } = useTranslation();
  if (!progress) {
    return "";
  }
  const { state, stages, slow } = progress;
  switch (state.kind) {
    case "failed":
      return `${t("screen.scan.failed")}. ${errorText(state.error)}`;
    case "stopping":
    case "finishing":
    case "waiting_cloud":
      return t(`screen.scan.${state.kind}`);
    case "running": {
      const running = stages.find(({ status }) => status === "running");
      const step = running && t(stageLabel(running.stage, progress.known));
      return [step, slow && t("screen.scan.slow")].filter(Boolean).join(". ");
    }
  }
}
