import { Check, Circle, CircleSlash, LoaderCircle } from "lucide-react";
import { useId, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import type { StageStatus } from "../bindings";

const ICONS: Record<StageStatus, { Icon: typeof Check; look: string }> = {
  pending: { Icon: Circle, look: "text-control" },
  // Without motion if Windows says so: `index.css`.
  running: { Icon: LoaderCircle, look: "animate-spin text-accent" },
  done: { Icon: Check, look: "text-success" },
  skipped: { Icon: CircleSlash, look: "text-text-secondary" },
};

interface Props {
  status: StageStatus;
  label: string;
  /** At the end of the line, e.g. `3 of 5`. */
  numbers?: ReactNode;
  /** Draws a bar below the line. */
  bar?: { done: number; total: number };
  children?: ReactNode;
}

/** A step of a scan or a backup: what it is, how far it is and what it does now. */
export function Step({ status, label, numbers, bar, children }: Props) {
  const { t } = useTranslation();
  const id = useId();
  const { Icon, look } = ICONS[status];
  const running = status === "running";
  return (
    <li aria-current={running ? "step" : undefined} className="flex gap-3">
      <Icon aria-hidden className={`mt-0.5 size-4 shrink-0 ${look}`} />
      <div className="min-w-0 flex-1">
        <div className={`flex gap-4 ${status === "pending" ? "text-text-secondary" : ""}`}>
          <span id={id} className={running ? "font-semibold" : ""}>
            {label}
          </span>
          {status === "skipped" ? (
            <span className="text-text-secondary">{t("screen.scan.state.skipped")}</span>
          ) : (
            <span className="sr-only">{t(`screen.scan.state.${status}`)}</span>
          )}
          {numbers !== undefined && <span className="ml-auto tabular-nums">{numbers}</span>}
        </div>
        {bar && (
          <div
            role="progressbar"
            aria-labelledby={id}
            aria-valuemin={0}
            aria-valuenow={Math.min(bar.done, bar.total)}
            aria-valuemax={bar.total}
            className="my-1.5 h-1.5 overflow-hidden rounded-control border border-control bg-surface"
          >
            <div
              className="h-full bg-accent forced-color-adjust-none"
              style={{ width: `${String((100 * Math.min(bar.done, bar.total)) / bar.total)}%` }}
            />
          </div>
        )}
        {children}
      </div>
    </li>
  );
}
