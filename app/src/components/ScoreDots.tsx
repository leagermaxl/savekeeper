import { useTranslation } from "react-i18next";

import { formatNumber } from "../lib/format";

const DOTS = [1, 2, 3, 4, 5];

/** The score as five figures (SPEC-11 §4.11); the number is in the hint. */
export function ScoreDots({ value }: { value: number }) {
  const { t, i18n } = useTranslation();
  const score = Math.round(value * 100) / 100;
  const name = t("screen.results.score", { value: formatNumber(score, i18n.language) });
  const filled = Math.round(value * DOTS.length);
  return (
    <svg role="img" aria-label={name} viewBox="0 0 60 12" className="h-3 w-15 text-text-secondary">
      <title>{name}</title>
      {DOTS.map((dot) => (
        <circle
          key={dot}
          cx={dot * 12 - 6}
          cy={6}
          r={3.5}
          stroke="currentColor"
          fill={dot <= filled ? "currentColor" : "none"}
        />
      ))}
    </svg>
  );
}
