import { useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "../../components/Button";
import { ConfirmInline } from "../../components/ConfirmInline";
import { formatBytes } from "../../lib/format";
import type { Totals } from "../../lib/results/numbers";
import { useAppStore } from "../../store/app";
import { useResultsStore } from "../../store/results";
import { totalsText } from "./texts";

interface Props {
  totals: Totals;
  /** Shows the selected findings that a filter hides. */
  onShowHidden: () => void;
  /** Tells screen readers. */
  say: (text: string) => void;
}

/** The whole selection, whatever the filters are, and the way on (SPEC-11 §4.6). */
export function BottomBar({ totals, onShowHidden, say }: Props) {
  const { t, i18n } = useTranslation();
  const reason = useId();
  // `undefined`: the user has not been asked yet.
  const [asking, setAsking] = useState<boolean>();
  const { count, bytes, sensitive, hidden, changed } = totals;
  const nothing = count === 0;

  const reset = () => {
    useResultsStore.getState().reset();
    say(t("screen.results.status.reset", totalsText(t, i18n.language)));
  };
  const parts = [
    t("screen.results.total", { findings: t("screen.results.findings", { count }) }),
    formatBytes(bytes, i18n.language),
    ...(sensitive > 0 ? [t("screen.results.sensitive", { count: sensitive })] : []),
  ];
  return (
    <div className="flex min-h-14 flex-wrap items-center gap-3 px-6 py-3">
      <div className="flex min-w-0 flex-1 flex-wrap items-baseline gap-x-3">
        <p className="tabular-nums">{parts.join(" · ")}</p>
        {hidden > 0 && (
          <p>
            {t("screen.results.hidden", { count: hidden })}{" "}
            <Button variant="link" onClick={onShowHidden}>
              {t("screen.results.show_hidden")}
            </Button>
          </p>
        )}
        {nothing && (
          <p id={reason} className="text-text-secondary">
            {t("screen.results.nothing_selected")}
          </p>
        )}
      </div>
      {asking ? (
        <ConfirmInline
          question={t("screen.results.reset_question")}
          cancel={t("screen.common.cancel")}
          confirm={t("screen.results.reset_confirm")}
          onCancel={() => {
            setAsking(false);
          }}
          onConfirm={() => {
            setAsking(false);
            reset();
          }}
        />
      ) : (
        <Button
          // The focus comes back from the question.
          autoFocus={asking === false}
          onClick={() => {
            if (changed > 0) {
              setAsking(true);
            } else {
              reset();
            }
          }}
        >
          {t("screen.results.reset")}
        </Button>
      )}
      <Button
        variant="primary"
        aria-disabled={nothing || undefined}
        aria-describedby={nothing ? reason : undefined}
        onClick={() => {
          if (!nothing) {
            void toBackup();
          }
        }}
      >
        {t("screen.results.to_backup")}
      </Button>
    </div>
  );
}

/** The backup reads the selection of the backend: it must have the last clicks. */
async function toBackup(): Promise<void> {
  const saved = await useResultsStore.getState().saved();
  const { screen, go } = useAppStore.getState();
  // Otherwise the user sees why, and what is selected now.
  if (saved && screen === "results") {
    go("backup-setup");
  }
}
