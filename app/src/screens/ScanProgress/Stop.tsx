import { useTranslation } from "react-i18next";

import type { ScanProgressDto } from "../../bindings";
import { StopJob } from "../../components/StopJob";

/** «Stop» with a question (SPEC-11 FR-11-33). */
export function Stop({ progress }: { progress: ScanProgressDto | undefined }) {
  const { t } = useTranslation();
  return (
    <StopJob
      label={t("screen.scan.stop")}
      question={t("screen.scan.stop_question")}
      keepGoing={t("screen.scan.keep_going")}
      confirm={t("screen.scan.stop")}
      stopping={t("screen.scan.stopping")}
      stopped={progress?.state.kind === "stopping"}
    />
  );
}
