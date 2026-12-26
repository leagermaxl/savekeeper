import { useTranslation } from "react-i18next";

import { Button } from "../../components/Button";
import { ScreenLayout } from "../../components/ScreenLayout";
import { useAppStore } from "../../store/app";

/** The start screen (SPEC-11 §4.15): so far the title and the top bar, the rest is T-11-06. */
export function Welcome() {
  const { t } = useTranslation();
  const { go, openSettings } = useAppStore.getState();
  return (
    <ScreenLayout
      hero
      title={t("screen.welcome.title")}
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
    />
  );
}
