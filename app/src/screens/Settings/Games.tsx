import { useMutation, useQuery } from "@tanstack/react-query";
import type { TFunction } from "i18next";
import { useId } from "react";
import { useTranslation } from "react-i18next";

import { manifestInfoQuery } from "../../api/queries";
import { updateManifest } from "../../api/settings";
import { commands, type ManifestInfoDto, type ManifestOutcome } from "../../bindings";
import { Button } from "../../components/Button";
import { Choice } from "../../components/Choice";
import { ErrorText } from "../../components/ErrorText";
import { Warning } from "../../components/Warning";
import { formatDay } from "../../lib/format";
import { useManifestStore } from "../../store/manifest";
import type { TabProps } from ".";
import { Saved, SaveError, useChoice } from "./save";

/** The database of game saves. */
export function Games({ settings, readOnly }: TabProps) {
  const { t, i18n } = useTranslation();
  const { data: info, error } = useQuery(manifestInfoQuery);
  const title = useId();
  const { auto_update, update_interval_hours } = settings.config.games;
  const {
    value: update,
    choose,
    save,
  } = useChoice(auto_update, (value) => ({ field: "manifest_auto_update", value }));
  return (
    <div className="flex flex-col gap-6">
      <section aria-labelledby={title}>
        <h2 id={title} className="text-panel font-semibold">
          {t("screen.settings.games.title")}
        </h2>
        {/* The line keeps its place: the button below must not move from under the mouse. */}
        <p className="mt-1 min-h-5">{info && infoText(t, info, i18n.language)}</p>
        {error && <ErrorText error={error} />}
        <Update />
      </section>
      <div>
        <div className="flex items-center gap-3">
          <Choice
            type="checkbox"
            label={t("screen.settings.games.auto_update")}
            checked={update}
            disabled={readOnly}
            onChange={() => {
              choose(!update);
            }}
          />
          <Saved save={save} />
        </div>
        <p className="mt-1 text-text-secondary">{intervalText(t, update_interval_hours)}</p>
        <SaveError error={save.error} />
      </div>
    </div>
  );
}

/** «Update», «Cancel» while it is running, and what came of it. */
function Update() {
  const { t } = useTranslation();
  const { job, outcome } = useManifestStore();
  const start = useMutation({ mutationFn: updateManifest });
  const cancel = useMutation({ mutationFn: commands.cancelJob });
  const running = job !== undefined;
  const pending = running || start.isPending;
  return (
    <div className="mt-3">
      <div className="flex flex-wrap items-center gap-3">
        {/* One button: the focus stays on it. */}
        <Button
          onClick={(event) => {
            // The second click of a double one must not cancel what the first has started.
            if (event.detail > 1) {
              return;
            }
            if (running) {
              cancel.mutate(job);
            } else if (!start.isPending) {
              start.mutate();
            }
          }}
        >
          {t(running ? "screen.common.cancel" : "screen.settings.games.update")}
        </Button>
        <div role="status">
          {pending ? (
            <p className="text-text-secondary">{t("screen.settings.games.updating")}</p>
          ) : (
            outcome && <Outcome outcome={outcome} />
          )}
        </div>
      </div>
      {start.error && (
        <div className="mt-2">
          <ErrorText error={start.error} />
        </div>
      )}
    </div>
  );
}

function Outcome({ outcome }: { outcome: ManifestOutcome }) {
  const { t } = useTranslation();
  switch (outcome.kind) {
    case "updated":
      return <p>{t("screen.settings.games.updated", { games: outcome.games })}</p>;
    case "not_modified":
      return <p>{t("screen.settings.games.not_modified")}</p>;
    case "failed": {
      const { reason } = outcome;
      const text = t(`screen.settings.games.reason.${reason}`, { defaultValue: reason });
      return (
        <Warning>
          <span className="select-text">{t("screen.settings.games.failed", { reason: text })}</span>
        </Warning>
      );
    }
    case "cancelled":
      return null;
  }
}

function infoText(t: TFunction, info: ManifestInfoDto, language: string): string {
  const { games: count, checked_at, embedded_date } = info;
  if (embedded_date !== null) {
    const date = formatDay(new Date(`${embedded_date}T00:00:00`), language);
    return t("screen.settings.games.embedded", { count, date });
  }
  return checked_at === null
    ? t("screen.settings.games.unchecked", { count })
    : t("screen.settings.games.checked", {
        count,
        date: formatDay(new Date(checked_at), language),
      });
}

/** How often the database is updated, by `games.update_interval_hours`. */
function intervalText(t: TFunction, hours: number): string {
  if (hours === 7 * 24) {
    return t("screen.settings.games.every.week");
  }
  const [unit, count] = hours % 24 === 0 ? ["days", hours / 24] : ["hours", hours];
  return count === 0
    ? t("screen.settings.games.every.scan")
    : t(`screen.settings.games.every.${unit}`, { count });
}
