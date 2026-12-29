import { useState } from "react";
import { useTranslation } from "react-i18next";

import { isExternal } from "../../../api/llm";
import type { SettingsDto } from "../../../bindings";
import { Choice } from "../../../components/Choice";
import { Warning } from "../../../components/Warning";
import type { TabProps } from "..";
import { Saved, SaveError, useChoice } from "../save";

/** «Ask before sending», and whether another change has switched it on again (SPEC-08 §4.8). */
export function useConsent(settings: SettingsDto) {
  const saved = settings.config.llm.confirm_cloud_each_scan;
  const { value, choose, save } = useChoice(saved, (on) => ({ field: "confirm_cloud", value: on }));
  const [seen, setSeen] = useState(saved);
  /** The user has switched it on, so there is nothing to tell. */
  const [own, setOwn] = useState(false);
  const [reset, setReset] = useState(false);
  if (seen !== saved) {
    setSeen(saved);
    setReset(saved && !own);
    setOwn(false);
  }
  return {
    value,
    save,
    reset,
    choose: (on: boolean) => {
      setOwn(on);
      setReset(false);
      choose(on);
    },
  };
}

/** Where the data go (SPEC-11 FR-11-28). `asks`: the choice of the user, saved or not yet. */
export function Destination({ settings, asks }: { settings: SettingsDto; asks: boolean }) {
  const { t } = useTranslation();
  if (!isExternal(settings)) {
    return <p className="text-text-secondary">{t("screen.settings.stays_local")}</p>;
  }
  const { mode } = settings.config.llm;
  return (
    <div className="flex flex-col gap-1">
      <Warning>{t(asks ? "screen.settings.external" : "screen.settings.external_no_ask")}</Warning>
      {mode === "local" && !settings.local_endpoint.encrypted && (
        <Warning>{t("screen.settings.ai.not_encrypted")}</Warning>
      )}
    </div>
  );
}

interface AskFirstProps {
  consent: ReturnType<typeof useConsent>;
  readOnly: boolean;
}

/** The switch for the question before every scan. */
export function AskFirst({ consent, readOnly }: AskFirstProps) {
  const { t } = useTranslation();
  const { value, choose, save, reset } = consent;
  return (
    <div>
      <div className="flex items-center gap-3">
        <Choice
          type="checkbox"
          label={t("screen.settings.ai.ask_first")}
          checked={value}
          disabled={readOnly}
          onChange={() => {
            choose(!value);
          }}
        />
        <Saved save={save} />
      </div>
      <p role="status" className="mt-1 empty:hidden">
        {reset && t("screen.settings.ai.asks_again")}
      </p>
      <SaveError error={save.error} />
    </div>
  );
}

/** The beginning of text files for the AI: one switch for this computer, one for all others. */
export function Peek({ settings, readOnly }: TabProps) {
  const { t } = useTranslation();
  const external = isExternal(settings);
  const { allow_content_peek, allow_content_peek_cloud } = settings.config.llm;
  const { value, choose, save } = useChoice(
    external ? allow_content_peek_cloud : allow_content_peek,
    (on) => ({ field: external ? "content_peek_cloud" : "content_peek", value: on }),
  );
  return (
    <div>
      <div className="flex items-center gap-3">
        <Choice
          type="checkbox"
          label={t(external ? "screen.settings.ai.peek_cloud" : "screen.settings.ai.peek")}
          checked={value}
          disabled={readOnly}
          onChange={() => {
            choose(!value);
          }}
        />
        <Saved save={save} />
      </div>
      <p className="mt-1 text-text-secondary">{t("screen.settings.ai.peek_hint")}</p>
      <SaveError error={save.error} />
    </div>
  );
}
