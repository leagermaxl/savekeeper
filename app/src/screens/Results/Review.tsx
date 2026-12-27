import { useId } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "../../components/Button";
import { formatNumber } from "../../lib/format";
import { REVIEW_KINDS } from "../../lib/results/finding";
import { nothingToReview, type Totals } from "../../lib/results/numbers";
import { useAppStore } from "../../store/app";
import { useJournalStore } from "../../store/journal";
import { useResultsStore } from "../../store/results";

/** «Worth checking»: what the program could not decide for sure (SPEC-11 §4.13). */
export function Review({ totals }: { totals: Totals }) {
  const { t, i18n } = useTranslation();
  const id = useId();
  const pressed = useResultsStore((state) => state.filters.review);
  const { toggleReview } = useResultsStore.getState();
  const nothing = nothingToReview(totals);
  return (
    <section className="border-t border-border px-6 py-3">
      <div className="flex items-baseline gap-4">
        {nothing ? (
          <p className="text-text-secondary">{t("screen.results.review.none")}</p>
        ) : (
          <h2 id={id} className="font-semibold">
            {t("screen.results.review.title")}
          </h2>
        )}
        <span className="ml-auto">
          <Warnings />
        </span>
      </div>
      {!nothing && (
        <div role="group" aria-labelledby={id} className="mt-2 flex gap-3">
          {REVIEW_KINDS.filter((kind) => totals.review[kind].all > 0).map((kind) => {
            const { all, selected } = totals.review[kind];
            return (
              <button
                key={kind}
                type="button"
                aria-pressed={pressed === kind}
                className={`min-w-0 max-w-56 flex-1 rounded-control border px-3 py-1.5 text-left forced-color-adjust-none ${
                  pressed === kind
                    ? "border-accent bg-selected outline outline-accent"
                    : "border-control bg-surface hover:bg-hover"
                }`}
                onClick={() => {
                  toggleReview(kind);
                }}
              >
                <span className="flex justify-between gap-2">
                  <span className="truncate">{t(`screen.results.review.${kind}`)}</span>
                  <span className="font-semibold tabular-nums">
                    {formatNumber(all, i18n.language)}
                  </span>
                </span>{" "}
                <span className="block text-caption text-text-secondary tabular-nums">
                  {t("screen.results.review.selected", { count: selected })}
                </span>
              </button>
            );
          })}
        </div>
      )}
    </section>
  );
}

/** «Scan warnings: N», a link to the Journal; nothing without warnings. */
export function Warnings() {
  const { t } = useTranslation();
  const count = useJournalStore((state) => state.scanAttention);
  if (count === 0) {
    return null;
  }
  return (
    <Button
      variant="link"
      data-return-focus="results-warnings"
      onClick={() => {
        useAppStore.getState().openJournal();
      }}
    >
      {t("screen.results.warnings", { count })}
    </Button>
  );
}
