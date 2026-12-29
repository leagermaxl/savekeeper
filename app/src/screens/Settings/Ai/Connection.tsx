import { useQuery } from "@tanstack/react-query";
import { Check } from "lucide-react";
import { useTranslation } from "react-i18next";

import { connectionQuery, isExternal } from "../../../api/llm";
import type { LlmHealth, SettingsDto } from "../../../bindings";
import { Button } from "../../../components/Button";
import { CopyField } from "../../../components/CopyField";
import { ErrorText } from "../../../components/ErrorText";
import { Warning } from "../../../components/Warning";
import { formatSeconds } from "../../../lib/format";

interface Props {
  settings: SettingsDto;
  /** The last answer is shown as «checking» while this is true too. */
  busy?: boolean;
  onCheck: () => void;
}

/**
 * Whether the AI answers. One on this computer is asked at once, another one only when the user
 * wants that (SPEC-11 §4.16).
 */
export function Connection({ settings, busy = false, onCheck }: Props) {
  const { t } = useTranslation();
  const external = isExternal(settings);
  const query = useQuery({ ...connectionQuery(settings), enabled: !external });
  const { data: health, error } = query;
  const checking = busy || query.isFetching;
  return (
    <div>
      <div className="flex flex-wrap items-start gap-3">
        {/* It is always there: screen readers follow the changes inside it. */}
        <div role="status" className="min-h-8 min-w-60 flex-1 pt-1.5">
          {checking ? (
            <p className="text-text-secondary">{t("screen.welcome.ai.checking")}</p>
          ) : (
            <Result health={health} settings={settings} failed={error !== null} />
          )}
        </div>
        <Button onClick={onCheck}>
          {t(external ? "screen.settings.ai.check" : "screen.settings.ai.check_again")}
        </Button>
      </div>
      {!checking && error && <ErrorText error={error} />}
      {!checking && health?.status === "model_missing" && health.pull_command !== null && (
        <div className="mt-2">
          <CopyField label={t("screen.settings.ai.pull_command")} text={health.pull_command} />
        </div>
      )}
    </div>
  );
}

interface ResultProps {
  health: LlmHealth | undefined;
  settings: SettingsDto;
  /** The error is shown elsewhere. */
  failed: boolean;
}

function Result({ health, settings, failed }: ResultProps) {
  const { t, i18n } = useTranslation();
  if (!health) {
    return failed ? null : (
      <p className="text-text-secondary">{t("screen.settings.ai.health.not_checked")}</p>
    );
  }
  if (health.status === "ok") {
    const time = formatSeconds(health.latency_ms ?? 0, i18n.language);
    return (
      <p className="flex gap-2 text-success">
        <Check aria-hidden className="mt-0.5 size-4 shrink-0" />
        {t("screen.settings.ai.health.ok", { time })}
      </p>
    );
  }
  const { mode, local } = settings.config.llm;
  const text = t(`screen.settings.ai.health.${health.status}`, {
    address: mode === "cloud" ? "api.anthropic.com" : local.endpoint,
    error: health.error ?? "",
  });
  return (
    <Warning>
      <span className="wrap-anywhere select-text">{text}</span>
    </Warning>
  );
}
