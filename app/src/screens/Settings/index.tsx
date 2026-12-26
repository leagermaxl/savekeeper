import { useQuery } from "@tanstack/react-query";
import { Tabs } from "radix-ui";
import type { ComponentType } from "react";
import { useTranslation } from "react-i18next";

import { settingsQuery } from "../../api/queries";
import type { ConfigFileState, SettingsDto, SettingsTab } from "../../bindings";
import { ErrorText } from "../../components/ErrorText";
import { ScreenLayout } from "../../components/ScreenLayout";
import { Warning } from "../../components/Warning";
import { useAppStore } from "../../store/app";
import { Data } from "./Data";
import { Games } from "./Games";
import { General } from "./General";
import { Search } from "./Search";

/** What a tab gets. */
export interface TabProps {
  settings: SettingsDto;
  /** The config file belongs to a newer version or could not be read: nothing may be changed. */
  readOnly: boolean;
}

const TABS: [SettingsTab, ComponentType<TabProps>][] = [
  ["general", General],
  ["search", Search],
  ["ai", Ai],
  ["games", Games],
  ["data", Data],
];

/** The settings (SPEC-11 §4.16). Everything is saved at once, there is no «OK». */
export function Settings() {
  const { t } = useTranslation();
  const goBack = useAppStore((state) => state.goBack);
  const tab = useAppStore((state) => state.settingsTab);
  const { data: settings, error } = useQuery(settingsQuery);
  const file = settings?.file;
  return (
    <ScreenLayout fill title={t("screen.settings.title")} onBack={goBack}>
      {/* It is always there: screen readers follow the changes inside it. */}
      <div role="status" className="border-b border-border px-6 py-3 empty:hidden">
        {file && file.kind !== "ok" && <FileState file={file} />}
      </div>
      <Tabs.Root
        orientation="vertical"
        className="flex min-h-0 flex-1"
        value={tab}
        onValueChange={(value) => {
          useAppStore.setState({ settingsTab: value as SettingsTab });
        }}
      >
        <Tabs.List
          aria-label={t("screen.settings.title")}
          className="flex w-44 shrink-0 flex-col gap-1 border-r border-border p-3"
        >
          {TABS.map(([name]) => (
            <Tabs.Trigger
              key={name}
              value={name}
              className="min-h-8 rounded-control px-3 text-left hover:bg-hover data-[state=active]:bg-selected data-[state=active]:font-semibold"
            >
              {t(`screen.settings.tab.${name}`)}
            </Tabs.Trigger>
          ))}
        </Tabs.List>
        {TABS.map(([name, Tab]) => (
          <Tabs.Content
            key={name}
            value={name}
            className="min-w-0 flex-1 overflow-y-auto focus-visible:-outline-offset-2"
          >
            <div className="max-w-160 p-6">
              {settings ? (
                <Tab
                  settings={settings}
                  readOnly={file?.kind === "newer" || file?.kind === "unreadable"}
                />
              ) : (
                error && <ErrorText error={error} />
              )}
            </div>
          </Tabs.Content>
        ))}
      </Tabs.Root>
    </ScreenLayout>
  );
}

/** What happened to the config file when the program started. */
function FileState({ file }: { file: Exclude<ConfigFileState, { kind: "ok" }> }) {
  const { t } = useTranslation();
  const args = {
    backup: file.kind === "restored" ? file.backup : undefined,
    error: file.kind === "unreadable" ? file.error : undefined,
  };
  return (
    <Warning>
      <span className="wrap-anywhere select-text">
        {t(`screen.settings.file.${file.kind}`, args)}
      </span>
    </Warning>
  );
}

/** Everything else on this tab comes with T-11-09. */
function Ai() {
  const { t } = useTranslation();
  return (
    <>
      <h2 className="text-panel font-semibold">{t("screen.settings.ai.title")}</h2>
      <p className="mt-1 text-text-secondary">{t("screen.settings.ai.about")}</p>
    </>
  );
}
