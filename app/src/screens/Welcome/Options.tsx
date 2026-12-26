import { useId } from "react";
import { useTranslation } from "react-i18next";

import type { DriveInfo } from "../../bindings";
import { Choice } from "../../components/Choice";
import { useScanChoice } from "../../store/scan-choice";
import { Ai } from "./Ai";
import { COLLECTORS, type Chosen } from "./scan-options";

/** The settings of the next scan, instead of [`Summary`] (SPEC-11 §4.15). */
export function Options({ collectors, drives, llm, cloudKey }: Chosen) {
  const { t } = useTranslation();
  const { setCollector, setDrive } = useScanChoice.getState();
  const where = useId();

  /** `D: Data, USB`. */
  const name = ({ letter, label, kind, bus }: DriveInfo) => {
    const external =
      bus === "usb" ? "USB" : kind === "removable" ? t("screen.welcome.where.removable") : null;
    return [`${letter}:${label ? ` ${label}` : ""}`, external].filter(Boolean).join(", ");
  };
  return (
    <div className="flex flex-col gap-4">
      <fieldset>
        <legend className="mb-1 font-semibold">{t("screen.welcome.what.title")}</legend>
        {COLLECTORS.map((collector, index) => (
          <Choice
            key={collector}
            type="checkbox"
            // The settings have just been opened.
            autoFocus={index === 0}
            label={t(`screen.welcome.what.${collector}`)}
            checked={collectors[collector]}
            onChange={(event) => {
              setCollector(collector, event.target.checked);
            }}
          />
        ))}
        <fieldset
          disabled={!collectors.heuristics}
          aria-describedby={where}
          className="mt-1 ml-6 border-l border-border pl-4"
        >
          <legend className="contents">{t("screen.welcome.where.title")}</legend>
          <div className="flex flex-wrap gap-x-6">
            {drives.map(({ drive, system, checked }) => (
              <Choice
                key={drive.letter}
                type="checkbox"
                label={name(drive)}
                hint={system ? t("screen.welcome.where.system") : undefined}
                checked={checked}
                disabled={system}
                onChange={(event) => {
                  setDrive(drive, event.target.checked);
                }}
              />
            ))}
          </div>
          <p id={where} className="text-caption text-text-secondary">
            {t("screen.welcome.where.hint")}
          </p>
        </fieldset>
      </fieldset>
      <Ai mode={llm} cloudKey={cloudKey} />
    </div>
  );
}
