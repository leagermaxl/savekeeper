import { useId, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "../../components/Button";
import { OpenPath } from "../../components/OpenPath";
import { PathText } from "../../components/PathText";
import { Warning } from "../../components/Warning";
import { useAppStore } from "../../store/app";
import type { TabProps } from ".";

/** Files of the program. Everything here works with a config that may not be changed too. */
export function Data({ settings }: TabProps) {
  const { t } = useTranslation();
  const { config_path, data_dir, portable, data_dir_warning } = settings;
  return (
    <div className="flex flex-col gap-6">
      <Part title={t("screen.settings.data.place")}>
        <PathText path={data_dir} />
        <p className="mt-1 text-text-secondary">
          {t(`screen.settings.data.${portable ? "portable" : "profile"}`)}
        </p>
        {data_dir_warning && (
          <div className="mt-2">
            <Warning>{t(`screen.welcome.data_dir.${data_dir_warning}`)}</Warning>
          </div>
        )}
        <Buttons>
          <OpenPath target={{ kind: "data_dir" }} label={t("screen.common.open_folder")} />
        </Buttons>
      </Part>
      <Part title={t("screen.settings.data.journal")}>
        <Buttons>
          <Button
            data-return-focus="journal"
            onClick={() => {
              useAppStore.getState().openJournal();
            }}
          >
            {t("screen.scan.open_journal")}
          </Button>
          <OpenPath target={{ kind: "log_file" }} label={t("screen.common.open_logs")} />
        </Buttons>
      </Part>
      <Part title={t("screen.settings.data.config")}>
        <PathText path={config_path} />
        <p className="mt-1 text-text-secondary">{t("screen.settings.config_file_hint")}</p>
        <Buttons>
          <OpenPath target={{ kind: "config_file" }} label={t("screen.settings.data.show_config")} />
        </Buttons>
      </Part>
    </div>
  );
}

function Part({ title, children }: { title: string; children: ReactNode }) {
  const id = useId();
  return (
    <section aria-labelledby={id}>
      <h2 id={id} className="mb-1 font-semibold">
        {title}
      </h2>
      {children}
    </section>
  );
}

function Buttons({ children }: { children: ReactNode }) {
  return <div className="mt-2 flex flex-wrap gap-2">{children}</div>;
}
