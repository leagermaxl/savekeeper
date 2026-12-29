import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { planSoon, startRestore } from "../../api/restore";
import { Button } from "../../components/Button";
import { ConfirmInline } from "../../components/ConfirmInline";
import { ErrorText } from "../../components/ErrorText";
import { formatBytes, formatList } from "../../lib/format";
import { useKeptFocus } from "../../lib/keep-focus";
import { canAddNetworks } from "../../lib/restore/plan";
import { useRestoreStore, type RestoreStore } from "../../store/restore";
import { useRestoreView, type RestoreView } from "../../store/restore-view";

/** What comes back, and «Restore». */
export function Footer() {
  const { t, i18n } = useTranslation();
  const reasonId = useId();
  const button = useRef<HTMLButtonElement>(null);
  const state = useRestoreStore();
  const view = useRestoreView((it) => it.view);
  const { plan, planError, asking, outdated } = state;
  useKeptFocus(button, asking);
  const late = useLate(outdated);
  if (!plan || !view) {
    return null;
  }
  const { wifi, drivers } = extrasOf(state);
  const { findings, bytes } = view.sums;
  const parts = [
    // «0 findings» only if there is nothing else.
    ...(findings > 0 || !(wifi || drivers)
      ? [t("screen.results.findings", { count: findings }), formatBytes(bytes, i18n.language)]
      : []),
    ...(wifi ? ["Wi-Fi"] : []),
    ...(drivers ? [t("screen.restore.drivers.short")] : []),
  ];
  const reason = whyNot(state, view);
  // Every change needs a new plan, and most come at once: a text that only flashes says nothing.
  const said = reason === "planning" && !late ? undefined : reason;
  const { replaced, old_files } = plan.totals;
  if (asking && reason === undefined) {
    return (
      <ConfirmInline
        question={t("screen.restore.start.question", {
          count: replaced,
          path: formatList(old_files, i18n.language),
        })}
        cancel={t("screen.common.cancel")}
        confirm={t("screen.restore.start.confirm")}
        onCancel={() => {
          useRestoreStore.setState({ asking: false });
        }}
        onConfirm={startRestore}
      />
    );
  }
  return (
    <div className="flex min-h-8 flex-wrap items-center gap-3">
      <p className="tabular-nums">
        {t("screen.restore.start.total", { list: parts.join(" · ") })}
      </p>
      {said !== undefined && (
        <p id={reasonId} className="text-text-secondary">
          {t(`screen.restore.start.why_not.${said}`)}
        </p>
      )}
      {planError !== undefined && (
        <>
          <ErrorText error={planError} />
          <Button
            onClick={() => {
              planSoon(0);
              button.current?.focus();
            }}
          >
            {t("screen.restore.what.retry")}
          </Button>
        </>
      )}
      <span className="ml-auto" />
      <Button
        ref={button}
        variant="primary"
        aria-disabled={reason !== undefined || undefined}
        aria-describedby={said === undefined ? undefined : reasonId}
        onClick={() => {
          if (reason !== undefined) {
            return;
          }
          if (replaced > 0) {
            useRestoreStore.setState({ asking: true });
          } else {
            startRestore();
          }
        }}
      >
        {t("screen.restore.start.button")}
      </Button>
    </div>
  );
}

/** What is restored besides the findings. */
function extrasOf({ plan, extras }: RestoreStore) {
  return {
    wifi: extras.wifi && plan?.wifi != null && canAddNetworks(plan.wifi),
    drivers: extras.drivers && plan?.drivers != null,
  };
}

/** Why nothing can be restored now: the first that fits. */
function whyNot(state: RestoreStore, { sums }: RestoreView) {
  const { plan, planError, outdated, installing } = state;
  const { wifi, drivers } = extrasOf(state);
  if (installing) {
    return "installing";
  }
  if (sums.wanted === 0 && !wifi && !drivers) {
    return "nothing";
  }
  if (planError !== undefined) {
    return "no_plan";
  }
  if (outdated) {
    return "planning";
  }
  if (plan?.warnings.some(({ kind }) => kind === "insufficient_space")) {
    return "no_space";
  }
  return sums.findings === 0 && !wifi && !drivers ? "in_place" : undefined;
}

const LATE_MS = 1000;

/** Whether `state` has been true for a while. */
function useLate(state: boolean): boolean {
  const [late, setLate] = useState(false);
  useEffect(() => {
    if (!state) {
      return undefined;
    }
    const timer = setTimeout(() => {
      setLate(true);
    }, LATE_MS);
    return () => {
      clearTimeout(timer);
      setLate(false);
    };
  }, [state]);
  return late;
}
