import { useTranslation } from "react-i18next";

import type { Score } from "../bindings";
import { formatNumber } from "../lib/format";

/** `Score.components` in the order of the formula (SPEC-09 §4.5). */
const PARTS = [
  "irreplaceability",
  "user_authored",
  "recency",
  "base",
  "confidence",
  "size_penalty",
  "adjustments",
  "value",
] as const;

/** Every part of the score as a bar and a number; a penalty has a minus. */
export function ScoreBars({ score }: { score: Score }) {
  const { t, i18n } = useTranslation();
  return (
    <dl className="grid grid-cols-[1fr_5rem_2.75rem] items-center gap-x-3 gap-y-1">
      {PARTS.map((part) => {
        const raw = part === "value" ? score.value : score.components[part];
        if (raw === undefined) {
          return null;
        }
        const value = Math.round((part === "size_penalty" ? -raw : raw) * 100) / 100;
        const total = part === "value";
        // Not `-0`.
        const number = formatNumber(value === 0 ? 0 : value, i18n.language);
        const bonus = part === "adjustments" && value > 0;
        return (
          <div key={part} className={`contents ${total ? "font-semibold" : ""}`}>
            <dt>{t(`scoring.component.${part}`)}</dt>
            <dd aria-hidden className="h-1.5 rounded-control border border-control bg-surface">
              <div
                className={`h-full rounded-control forced-color-adjust-none ${total ? "bg-accent" : "bg-control"}`}
                style={{ width: `${String(100 * Math.min(Math.abs(value), 1))}%` }}
              />
            </dd>
            <dd className="text-right tabular-nums">
              {bonus && "+"}
              {number}
            </dd>
          </div>
        );
      })}
    </dl>
  );
}
