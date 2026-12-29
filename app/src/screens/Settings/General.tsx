import { useId, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import type { SettingChange, Theme, UiLanguage } from "../../bindings";
import { Choice } from "../../components/Choice";
import type { TabProps } from ".";
import { Saved, SaveError, useChoice } from "./save";

const LANGUAGES: UiLanguage[] = ["auto", "ru", "en"];
const THEMES: Theme[] = ["system", "light", "dark"];

/** Language and theme. */
export function General({ settings, readOnly }: TabProps) {
  const { t } = useTranslation();
  const { language, theme } = settings.config.ui;
  return (
    <div className="flex flex-col gap-6">
      <Radios
        title={t("screen.settings.language.title")}
        options={LANGUAGES}
        value={language}
        label={(it) => (
          <span lang={it === "auto" ? undefined : it}>{t(`screen.settings.language.${it}`)}</span>
        )}
        change={(value) => ({ field: "language", value })}
        disabled={readOnly}
      />
      <Radios
        title={t("screen.settings.theme.title")}
        options={THEMES}
        value={theme}
        label={(it) => t(`screen.settings.theme.${it}`)}
        change={(value) => ({ field: "theme", value })}
        disabled={readOnly}
      />
    </div>
  );
}

interface RadiosProps<T extends string> {
  title: string;
  options: T[];
  /** The saved one. */
  value: T;
  label: (option: T) => ReactNode;
  change: (option: T) => SettingChange;
  disabled: boolean;
}

/** One of several values, saved when it is chosen. */
export function Radios<T extends string>(props: RadiosProps<T>) {
  const { title, options, label, disabled } = props;
  const name = useId();
  const { value, choose, save } = useChoice(props.value, props.change);
  return (
    <fieldset disabled={disabled}>
      <legend className="mb-1 flex w-full gap-3 font-semibold">
        <span>{title}</span>
        <Saved save={save} />
      </legend>
      {options.map((it) => (
        <Choice
          key={it}
          type="radio"
          name={name}
          label={label(it)}
          checked={value === it}
          onChange={() => {
            choose(it);
          }}
        />
      ))}
      <SaveError error={save.error} />
    </fieldset>
  );
}
