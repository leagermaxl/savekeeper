import { useId } from "react";
import { useTranslation } from "react-i18next";

import type { RestoreStrategyDto } from "../../bindings";

const STRATEGIES: RestoreStrategyDto[] = ["skip", "overwrite", "newer_wins", "rename"];

interface Props {
  value: RestoreStrategyDto | undefined;
  /** For one finding: the strategy of all the others, which `undefined` stands for. */
  common?: RestoreStrategyDto;
  onChange: (strategy: RestoreStrategyDto | undefined) => void;
}

/** «If the file already exists». */
export function StrategySelect({ value, common, onChange }: Props) {
  const { t } = useTranslation();
  const id = useId();
  const name = (strategy: RestoreStrategyDto) => t(`screen.restore.strategy.${strategy}`);
  return (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
      <label htmlFor={id} className="text-text-secondary">
        {t("screen.restore.strategy.label")}
      </label>
      <select
        id={id}
        value={value ?? ""}
        className="h-8 max-w-full rounded-control border border-control bg-surface px-2 hover:bg-hover"
        onChange={(event) => {
          onChange(STRATEGIES.find((it) => it === event.target.value));
        }}
      >
        {common && (
          <option value="">
            {t("screen.restore.strategy.as_all", { strategy: name(common) })}
          </option>
        )}
        {STRATEGIES.map((it) => (
          <option key={it} value={it}>
            {name(it)}
          </option>
        ))}
      </select>
    </div>
  );
}
