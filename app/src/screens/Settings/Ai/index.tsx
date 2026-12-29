import { useTranslation } from "react-i18next";

import { isExternal } from "../../../api/llm";
import type { LlmMode } from "../../../bindings";
import type { TabProps } from "..";
import { Radios } from "../General";
import { Cloud } from "./Cloud";
import { Local } from "./Local";
import { Preview } from "./Preview";
import { AskFirst, Peek, useConsent } from "./Sending";

const MODES: LlmMode[] = ["off", "local", "cloud"];

/** The AI for the unknown folders (SPEC-11 §4.16). */
export function Ai({ settings, readOnly }: TabProps) {
  const { t } = useTranslation();
  const consent = useConsent(settings);
  const { mode } = settings.config.llm;
  const external = isExternal(settings);
  const props = { settings, readOnly, asks: consent.value };
  return (
    <div className="flex flex-col gap-6">
      <div>
        <h2 className="text-panel font-semibold">{t("screen.settings.ai.title")}</h2>
        <p className="mt-1 text-text-secondary">{t("screen.settings.ai.about")}</p>
      </div>
      <Radios
        title={t("screen.settings.ai.mode")}
        options={MODES}
        value={mode}
        label={(it) => t(`screen.welcome.ai.${it}`)}
        change={(value) => ({ field: "llm_mode", value })}
        disabled={readOnly}
      />
      {mode === "local" && <Local {...props} />}
      {mode === "cloud" && <Cloud {...props} />}
      {mode !== "off" && (
        <>
          {external && <AskFirst consent={consent} readOnly={readOnly} />}
          {/* Another receiver has another switch. */}
          <Peek key={String(external)} settings={settings} readOnly={readOnly} />
          <Preview key={mode} settings={settings} />
        </>
      )}
    </div>
  );
}
