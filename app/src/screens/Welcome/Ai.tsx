import { useQuery } from "@tanstack/react-query";
import { Check } from "lucide-react";
import { useId } from "react";
import { useTranslation } from "react-i18next";

import { localHealthQuery } from "../../api/queries";
import type { LlmMode } from "../../bindings";
import { Button } from "../../components/Button";
import { Choice } from "../../components/Choice";
import { ErrorText } from "../../components/ErrorText";
import { Warning } from "../../components/Warning";
import { useAppStore } from "../../store/app";
import { useScanChoice } from "../../store/scan-choice";

interface Props {
  mode: LlmMode;
  /** Without a key there is a way to the settings instead of the choice of the cloud. */
  cloudKey: boolean;
}

/** Which AI looks at the unknown folders. */
export function Ai({ mode, cloudKey }: Props) {
  const { t } = useTranslation();
  const { setLlm } = useScanChoice.getState();
  const { openSettings } = useAppStore.getState();
  const name = useId();
  const modes: LlmMode[] = cloudKey ? ["off", "local", "cloud"] : ["off", "local"];
  return (
    <fieldset>
      <legend className="mb-1 font-semibold">{t("screen.welcome.ai.title")}</legend>
      <div className="flex flex-wrap items-center gap-x-6">
        {modes.map((it) => (
          <Choice
            key={it}
            type="radio"
            name={name}
            label={t(`screen.welcome.ai.${it}`)}
            checked={mode === it}
            onChange={() => {
              setLlm(it);
            }}
          />
        ))}
        {!cloudKey && (
          <p className="text-text-secondary">
            {t("screen.welcome.ai.cloud_no_key")}{" "}
            <Button
              variant="link"
              onClick={() => {
                openSettings("ai");
              }}
            >
              {t("screen.settings.title")}
            </Button>
          </p>
        )}
      </div>
      {/* It is always there: screen readers follow the changes inside it. */}
      <div role="status">{mode === "local" && <LocalHealth />}</div>
    </fieldset>
  );
}

/** Whether the AI on this computer answers. If it does not, the scan is still possible. */
function LocalHealth() {
  const { t } = useTranslation();
  const { data: health, error, isFetching } = useQuery(localHealthQuery);
  if (isFetching) {
    return <p className="text-text-secondary">{t("screen.welcome.ai.checking")}</p>;
  }
  if (error) {
    return <ErrorText error={error} />;
  }
  if (health?.status === "ok") {
    return (
      <p className="flex gap-2 text-success">
        <Check aria-hidden className="mt-0.5 size-4 shrink-0" />
        {t("llm.health.ok")}
      </p>
    );
  }
  return (
    health && (
      <Warning>
        {t("screen.welcome.ai.unavailable", { reason: t(`llm.health.${health.status}`) })}
      </Warning>
    )
  );
}
