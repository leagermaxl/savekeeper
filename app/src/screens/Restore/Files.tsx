import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { putOnDesktop, setStrategy } from "../../api/restore";
import { Button } from "../../components/Button";
import { SearchField, useSearchKey } from "../../components/SearchField";
import { formatBytes, formatNumber } from "../../lib/format";
import { needsFolder, RESTORE_FILTERS, type RestoreFilter } from "../../lib/restore/plan";
import { useRestoreStore } from "../../store/restore";
import { isFiltered, useRestoreView, type RestoreView } from "../../store/restore-view";
import { Details } from "./Details";
import { StrategySelect } from "./StrategySelect";
import { namesText } from "./texts";
import { Tree } from "./Tree";

/** «Files and settings»: like «Results», but about the way back. */
export function Files({ view }: { view: RestoreView }) {
  const { t, i18n } = useTranslation();
  const search = useRef<HTMLInputElement>(null);
  const [said, say] = useState("");
  const strategy = useRestoreStore((state) => state.choice.strategy);
  const query = useRestoreView((state) => state.query);
  const filtered = useRestoreView(isFiltered);
  const details = useRestoreView((state) => state.details);
  const { setQuery, clearFilters } = useRestoreView.getState();
  useSearchKey(search);
  useGrabbedFocus();

  const onToggled = useCallback(
    (title: string, wanted: boolean) => {
      const sums = useRestoreView.getState().view?.sums;
      say(
        t(`screen.results.status.${wanted ? "selected" : "left_out"}`, {
          title,
          findings: t("screen.results.findings", { count: sums?.wanted ?? 0 }),
          size: formatBytes(sums?.bytes ?? 0, i18n.language),
        }),
      );
    },
    [t, i18n],
  );
  const onDetails = useCallback(
    (title: string) => {
      say(t("screen.results.status.details", { title }));
    },
    [t],
  );
  const onFocusLost = useCallback(() => {
    search.current?.focus();
  }, []);

  const shown = view.tree.roots.reduce(
    (sum, { index }) => sum + (view.numbers[index]?.visible ?? 0),
    0,
  );
  return (
    <section className="flex min-h-120 flex-1 shrink-0 flex-col">
      <div className="flex flex-wrap items-center gap-x-6 gap-y-2 px-6 py-3">
        <h2 className="mr-auto font-semibold">{t("screen.restore.files.title")}</h2>
        <StrategySelect
          value={strategy}
          onChange={(next) => {
            if (next) {
              setStrategy(next);
            }
          }}
        />
      </div>
      <div className="flex flex-wrap items-center gap-3 px-6 pb-3">
        <SearchField
          ref={search}
          label={t("screen.results.search")}
          query={query}
          onFind={setQuery}
          onEmpty={() => {
            useRestoreView.setState({ grabFocus: true });
          }}
        />
        <Filters view={view} />
      </div>
      <div className="relative flex min-h-0 flex-1 overflow-hidden border-y border-border">
        <div className="relative min-w-0 flex-1">
          <Tree view={view} onToggled={onToggled} onDetails={onDetails} onFocusLost={onFocusLost} />
          {view.rows.length === 0 && (
            <div className="absolute inset-x-0 top-8 flex flex-col items-center gap-3 p-8">
              <p>{t("screen.results.nothing_found")}</p>
              <Button onClick={clearFilters}>{t("screen.results.filters.clear")}</Button>
            </div>
          )}
        </div>
        {details && <Details view={view} />}
      </div>
      <p role="status" className="sr-only">
        {said}
      </p>
      <p role="status" className="sr-only">
        {filtered &&
          t("screen.results.status.found", {
            findings: t("screen.results.findings", { count: shown }),
          })}
      </p>
    </section>
  );
}

/** What needs an answer of the user, and only if there is any. */
function Filters({ view }: { view: RestoreView }) {
  const { t, i18n } = useTranslation();
  const pressed = useRestoreView((state) => state.filter);
  const { toggleFilter } = useRestoreView.getState();
  const { counts, apps } = view;
  const present = RESTORE_FILTERS.filter((it) => counts[it] > 0);
  if (present.length === 0) {
    return null;
  }
  const text = (filter: RestoreFilter) =>
    t(`screen.restore.filter.${filter}`, {
      number: formatNumber(counts[filter], i18n.language),
      apps: namesText(t, apps),
    });
  return (
    <>
      <div
        role="group"
        aria-label={t("screen.restore.filter.title")}
        className="flex flex-wrap gap-3"
      >
        {present.map((filter) => (
          <button
            key={filter}
            type="button"
            aria-pressed={pressed === filter}
            className={`min-h-8 rounded-control border px-3 text-left forced-color-adjust-none ${
              pressed === filter
                ? "border-accent bg-selected outline outline-accent"
                : "border-control bg-surface hover:bg-hover"
            }`}
            onClick={() => {
              toggleFilter(filter);
            }}
          >
            {text(filter)}
          </button>
        ))}
      </div>
      {pressed === "nowhere" && (
        <Button
          onClick={() => {
            const { folders } = useRestoreStore.getState().choice;
            putOnDesktop(
              view.tree.items
                .filter(({ finding }) => needsFolder(finding, folders))
                .map(({ key, title }) => ({ id: key, name: title })),
            );
            // The button goes away as soon as all of them have a place.
            useRestoreView.setState({ grabFocus: true });
          }}
        >
          {t("screen.restore.filter.to_desktop")}
        </Button>
      )}
    </>
  );
}

/** Gives the focus to the row that has asked for it. */
function useGrabbedFocus() {
  const grab = useRestoreView((state) => state.grabFocus);
  useEffect(() => {
    if (grab) {
      const row = document.querySelector<HTMLElement>('[data-return-focus="restore-tree"]');
      row?.focus({ preventScroll: true });
      row?.scrollIntoView({ block: "nearest" });
      useRestoreView.setState({ grabFocus: false });
    }
  }, [grab]);
}
