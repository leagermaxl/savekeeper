import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";

import { PathText } from "../../components/PathText";
import { ScreenLayout } from "../../components/ScreenLayout";
import { Step } from "../../components/Step";
import { StopJob } from "../../components/StopJob";
import { formatBytes, formatEstimate } from "../../lib/format";
import { useBackupStore, type Backup } from "../../store/backup";
import { LockedFiles, useLockedText } from "./LockedFiles";
import { currentPhase, speedOf, stagesOf, type StageLine } from "./stages";

/** The running backup (SPEC-11 §4.14). */
export function BackupProgress() {
  const { t } = useTranslation();
  const backup = useBackupStore((state) => state.backup);
  const finishing = backup && currentPhase(backup) === "finish";
  const locked = backup?.locked;
  const footer = useRef<HTMLDivElement>(null);

  // The panel went away with the focus.
  const wasLocked = useRef(false);
  useEffect(() => {
    if (wasLocked.current && !locked && document.activeElement === document.body) {
      footer.current?.focus();
    }
    wasLocked.current = locked !== undefined;
  }, [locked]);

  return (
    <>
      <p role="status" className="sr-only">
        {useAnnouncement(backup)}
      </p>
      <ScreenLayout
        wide
        title={t("screen.backup.progress.title")}
        footer={
          <div ref={footer} tabIndex={-1} className="flex justify-end outline-none">
            <div>
              <StopJob
                label={t("screen.common.cancel")}
                question={t("screen.backup.progress.stop_question")}
                keepGoing={t("screen.backup.progress.keep_going")}
                confirm={t("screen.backup.progress.stop")}
                stopping={t("screen.backup.progress.stopping")}
                late={finishing ? t("screen.backup.progress.finishing") : undefined}
              />
            </div>
          </div>
        }
      >
        <p className="mt-2 text-text-secondary">{t("screen.backup.progress.hint")}</p>
        {backup && (
          <ol className="mt-6 flex flex-col gap-3">
            {stagesOf(backup).map((line) => (
              <Stage key={line.name} line={line} backup={backup} />
            ))}
          </ol>
        )}
        {backup && locked && <LockedFiles job={backup.job} locked={locked} />}
      </ScreenLayout>
    </>
  );
}

function Stage({ line: { name, status }, backup }: { line: StageLine; backup: Backup }) {
  const { t, i18n } = useTranslation();
  const { progress } = backup;
  const label = t(`screen.backup.progress.stage.${name}`);
  const numbers = progress?.last?.numbers;
  if (status !== "running") {
    return <Step status={status} label={label} />;
  }
  const size = (bytes: number) => formatBytes(bytes, i18n.language);
  // The system data has the numbers of the whole backup: they say nothing about it.
  const counted = name !== "system" && numbers && numbers.bytes_total > 0 ? numbers : undefined;
  const speed = counted && progress && speedOf(progress);
  return (
    <Step
      status={status}
      label={label}
      numbers={
        counted &&
        [
          t("screen.backup.progress.of", {
            done: size(counted.bytes_done),
            total: size(counted.bytes_total),
          }),
          speed && t("screen.backup.progress.speed", { size: size(speed.speed) }),
          speed &&
            speed.left > 0 &&
            t("screen.backup.progress.left", { time: formatEstimate(speed.left, i18n.language) }),
        ]
          .filter(Boolean)
          .join(" · ")
      }
      bar={counted && { done: counted.bytes_done, total: counted.bytes_total }}
    >
      {/* The line keeps its height while there is no file. */}
      <div className="h-5 text-text-secondary">
        {progress?.phase === "check_encrypted"
          ? t("screen.backup.progress.check_encrypted")
          : numbers?.current && <PathText path={numbers.current} />}
      </div>
    </Step>
  );
}

/** What a screen reader says by itself: stages and locked files, but no numbers. */
function useAnnouncement(backup: Backup | undefined): string {
  const { t } = useTranslation();
  const locked = useLockedText(backup?.locked);
  if (!backup) {
    return "";
  }
  if (currentPhase(backup) === "finish") {
    return t("screen.backup.progress.finishing");
  }
  if (locked !== "") {
    return locked;
  }
  const running = stagesOf(backup).find(({ status }) => status === "running");
  return running ? t(`screen.backup.progress.stage.${running.name}`) : "";
}
