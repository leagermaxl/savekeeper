import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";

import { appInfoQuery } from "../../api/queries";
import { Button } from "../../components/Button";
import { ErrorText } from "../../components/ErrorText";
import { ScreenLayout } from "../../components/ScreenLayout";
import { useAppStore } from "../../store/app";
import { Licenses } from "./Licenses";
import { Link } from "./Link";
import { Network } from "./Network";
import { Version } from "./Version";

/** «About» (SPEC-11 §4.19). */
export function About() {
  const { t } = useTranslation();
  const { goBack, openJournal } = useAppStore.getState();
  const { data, error } = useQuery(appInfoQuery);
  const links = data?.links ?? {};
  return (
    <ScreenLayout title={t("screen.about.title")} onBack={goBack}>
      <div className="flex flex-col gap-8">
        <Version info={data?.info}>{error && <ErrorText error={error} />}</Version>
        <Network />
        <Licenses links={links} />
        <div className="flex flex-wrap items-start gap-x-6 gap-y-2">
          <Link name="project" url={links.project} label={t("screen.about.project")} />
          <Button
            variant="link"
            data-return-focus="journal"
            onClick={() => {
              openJournal();
            }}
          >
            {t("screen.about.bug")}
          </Button>
        </div>
      </div>
    </ScreenLayout>
  );
}
