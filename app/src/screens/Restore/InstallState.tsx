import { useTranslation } from "react-i18next";

import type { InstallStage } from "../../bindings";
import { StopJob } from "../../components/StopJob";
import { useRestoreStore } from "../../store/restore";

const LAST: (InstallStage | null)[] = ["installed", "already_installed", "failed"];

/** The running installation, program by program. It needs no plan: a reloaded page has none. */
export function InstallState() {
  const { t } = useTranslation();
  const installing = useRestoreStore((state) => state.installing);
  if (!installing) {
    return null;
  }
  const { job, programs } = installing;
  const done = programs.filter(({ stage }) => LAST.includes(stage)).length;
  return (
    <div className="mt-1 flex flex-col items-start gap-3">
      <p className="tabular-nums">
        {t("screen.restore.programs.progress", { done, total: programs.length })}
      </p>
      {job !== undefined && (
        // Above the list, which may be long.
        <div>
          <StopJob
            label={t("screen.restore.programs.stop")}
            question={t("screen.restore.programs.stop_question")}
            keepGoing={t("screen.restore.programs.keep_going")}
            confirm={t("screen.restore.programs.stop")}
            stopping={t("screen.restore.programs.stopping")}
          />
        </div>
      )}
      <ul className="w-full">
        {programs.map(({ id, stage }) => (
          <li key={id} className={LAST.includes(stage) || stage === null ? "text-text-secondary" : ""}>
            {id} · {t(`screen.restore.programs.stage.${stage ?? "waiting"}`)}
          </li>
        ))}
      </ul>
    </div>
  );
}
