import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";

import { startInfoQuery } from "../../api/queries";
import { Button } from "../../components/Button";
import { ScreenLayout } from "../../components/ScreenLayout";
import { Warning } from "../../components/Warning";
import { useAppStore } from "../../store/app";
import { PreviousScan } from "./PreviousScan";
import { Profile } from "./Profile";
import { Start } from "./Start";

/** The start screen (SPEC-11 §4.15): one button, everything else on request. */
export function Welcome() {
  const { t } = useTranslation();
  const { go, openSettings } = useAppStore.getState();
  const warning = useQuery(startInfoQuery).data?.data_dir_warning;
  return (
    <ScreenLayout
      hero
      title={t("screen.welcome.title")}
      banner={warning && <Warning banner>{t(`screen.welcome.data_dir.${warning}`)}</Warning>}
      topBar={
        <>
          <span className="mr-auto text-panel font-semibold">SaveKeeper</span>
          <Button
            onClick={() => {
              openSettings();
            }}
          >
            {t("screen.settings.title")}
          </Button>
          <Button
            aria-label={t("screen.about.title")}
            title={t("screen.about.title")}
            onClick={() => {
              go("about");
            }}
          >
            ?
          </Button>
        </>
      }
    >
      <p className="mt-3">{t("screen.welcome.scope")}</p>
      <p>{t("screen.welcome.read_only")}</p>
      {/* The button comes first for Tab, the computer and the user are above it. */}
      <div className="flex flex-col">
        <div className="order-2 mt-6">
          <Start />
        </div>
        <div className="order-1 mt-6">
          <Profile />
        </div>
        <div className="order-3">
          <PreviousScan />
        </div>
      </div>
    </ScreenLayout>
  );
}
