import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";

import { previewQuery } from "../../../api/llm";
import type { SettingsDto } from "../../../bindings";
import { CopyField } from "../../../components/CopyField";
import { Disclosure } from "../../../components/Disclosure";
import { ErrorText } from "../../../components/ErrorText";
import { formatDate } from "../../../lib/format";

/** A few folders exactly as the AI gets them. */
export function Preview({ settings }: { settings: SettingsDto }) {
  const { t } = useTranslation();
  const cloud = settings.config.llm.mode === "cloud";
  const label = t(cloud ? "screen.settings.ai.preview.cloud" : "screen.settings.ai.preview.local");
  return (
    <Disclosure label={label}>
      <Items settings={settings} label={label} />
    </Disclosure>
  );
}

function Items({ settings, label }: { settings: SettingsDto; label: string }) {
  const { t, i18n } = useTranslation();
  const { data, error } = useQuery(previewQuery(settings));
  if (error) {
    return <ErrorText error={error} />;
  }
  if (!data) {
    return <p className="text-text-secondary">{t("screen.settings.ai.preview.preparing")}</p>;
  }
  const { items, scan_finished_at } = data;
  return (
    <>
      <p className="mb-2 text-text-secondary">
        {scan_finished_at === null
          ? t("screen.settings.ai.preview.example")
          : t("screen.settings.ai.preview.scan", {
              date: formatDate(new Date(scan_finished_at), i18n.language),
            })}
      </p>
      <CopyField rows={12} label={label} text={JSON.stringify(items, null, 2)} />
    </>
  );
}
