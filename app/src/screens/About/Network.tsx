import { useQuery } from "@tanstack/react-query";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";

import { settingsQuery } from "../../api/queries";
import type { Config, SettingsDto } from "../../bindings";
import { Button } from "../../components/Button";
import { ErrorText } from "../../components/ErrorText";
import { Warning } from "../../components/Warning";
import { llmTarget } from "../../lib/llm-target";
import { useAppStore } from "../../store/app";

/**
 * What the program does with the data of the user: everything it sends or downloads, with the
 * settings of this moment (SPEC-11 FR-11-34). The check for updates comes with T-14-10.
 */
export function Network() {
  const { t } = useTranslation();
  const { data, error } = useQuery(settingsQuery);
  return (
    <section aria-labelledby="about-data">
      <h2 id="about-data" className="text-panel font-semibold">
        {t("screen.about.data_heading")}
      </h2>
      <p className="mt-2">{t("screen.about.data_read")}</p>
      {data && <Uses settings={data} />}
      {error && (
        <div className="mt-2">
          <ErrorText error={error} text={t("screen.about.settings_failed")} />
        </div>
      )}
      <p className="mt-2 text-text-secondary">{t("screen.about.winget_note")}</p>
      <p className="mt-2">
        <Button
          variant="link"
          data-return-focus="settings"
          onClick={() => {
            useAppStore.getState().openSettings("general");
          }}
        >
          {t("screen.about.change")}
        </Button>
      </p>
    </section>
  );
}

function Uses({ settings }: { settings: SettingsDto }) {
  const { t } = useTranslation();
  const { config } = settings;
  const peek = llmTarget(settings) === "outside" && config.llm.allow_content_peek_cloud;
  const uses = [
    [t("screen.about.net.games"), gamesText(t, config)],
    [t("screen.about.net.ai"), aiText(t, settings)],
  ];
  return (
    <>
      <p className="mt-2">{t("screen.about.net_lead")}</p>
      <dl className="mt-3 flex flex-col gap-1">
        {uses.map(([name, state]) => (
          <div key={name} className="flex justify-between gap-6">
            <dt>{name}</dt>
            <dd className="text-right">{state}</dd>
          </div>
        ))}
      </dl>
      <div className="mt-3">
        {peek ? (
          <Warning>{t("screen.about.peek_sent")}</Warning>
        ) : (
          <p>{t("screen.about.never_sent")}</p>
        )}
      </div>
    </>
  );
}

function gamesText(t: TFunction, { games }: Config): string {
  const hours = games.update_interval_hours;
  if (!games.auto_update) {
    return t("screen.about.net.manual");
  }
  if (hours === 7 * 24) {
    return t("screen.about.net.weekly_download");
  }
  if (hours === 0) {
    return t("screen.about.net.scan_download");
  }
  return hours % 24 === 0
    ? t("screen.about.net.days_download", { count: hours / 24 })
    : t("screen.about.net.hours_download", { count: hours });
}

function aiText(t: TFunction, settings: SettingsDto): string {
  switch (llmTarget(settings)) {
    case undefined:
      return t("screen.about.net.ai_off");
    case "this_pc":
      return t("screen.about.net.ai_local");
    case "outside":
      return t(`screen.about.net.${settings.config.llm.confirm_cloud_each_scan ? "ai_ask" : "ai_no_ask"}`);
  }
}
