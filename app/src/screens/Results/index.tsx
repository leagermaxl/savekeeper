import { useQuery } from "@tanstack/react-query";
import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { resultsQuery } from "../../api/results";
import { Button } from "../../components/Button";
import { DetailsPanel } from "../../components/DetailsPanel";
import { ErrorText } from "../../components/ErrorText";
import { FindingTree } from "../../components/FindingTree";
import { opensSearch } from "../../components/FindingTree/keyboard";
import { ScreenLayout } from "../../components/ScreenLayout";
import { useAppStore } from "../../store/app";
import { isFiltered, useResultsStore, type View } from "../../store/results";
import { useToastStore } from "../../store/toast";
import { AddFolderButton, AddFolderState } from "./AddFolder";
import { BottomBar } from "./BottomBar";
import { OldScan } from "./OldScan";
import { Review, Warnings } from "./Review";
import { totalsText } from "./texts";
import { Toolbar } from "./Toolbar";

/** What the scan has found and what of it will be saved (SPEC-11 §4.5, §4.13). */
export function Results() {
  const { t } = useTranslation();
  const { error, refetch } = useQuery(resultsQuery);
  const view = useResultsStore((state) => state.view);
  useEffect(
    () => () => {
      void useResultsStore.getState().saved();
    },
    [],
  );
  useGrabbedFocus(view !== undefined);
  useFailedUpdate(view !== undefined ? error : null);
  let content = <Loading />;
  if (view) {
    content = view.report.findings.length > 0 ? <Findings view={view} /> : <NoFindings />;
  } else if (error) {
    content = (
      <div className="p-6">
        <ErrorText error={error} />
        <div className="mt-4 flex gap-3">
          <Button
            onClick={() => {
              void refetch();
            }}
          >
            {t("screen.results.retry")}
          </Button>
          <ToStart label={t("screen.results.to_start")} />
        </div>
      </div>
    );
  }
  return (
    <ScreenLayout fill title={t("screen.results.title")}>
      {content}
    </ScreenLayout>
  );
}

function Findings({ view }: { view: View }) {
  const { t, i18n } = useTranslation();
  const search = useRef<HTMLInputElement>(null);
  const [said, say] = useState("");
  const filtered = useResultsStore(isFiltered);
  const details = useResultsStore((state) => state.details);
  const { totals, groups } = view.numbers;

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const typing = event.target instanceof HTMLInputElement && event.target.type !== "checkbox";
      if (!event.defaultPrevented && opensSearch(event) && (event.ctrlKey || !typing)) {
        event.preventDefault();
        search.current?.focus();
        search.current?.select();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
    };
  }, []);

  const onToggled = useCallback(
    (title: string, selected: boolean) => {
      say(
        t(`screen.results.status.${selected ? "selected" : "left_out"}`, {
          title,
          ...totalsText(t, i18n.language),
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

  const shown = view.tree.roots.reduce((sum, { index }) => sum + (groups[index]?.visible ?? 0), 0);
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <Toolbar search={search} />
      <Review totals={totals} />
      <OldScan />
      <AddFolderState />
      <div className="relative flex min-h-0 flex-1 overflow-hidden border-y border-border">
        <div className="relative min-w-0 flex-1">
          <FindingTree
            view={view}
            onToggled={onToggled}
            onDetails={onDetails}
            onFocusLost={onFocusLost}
          />
          {view.rows.length === 0 && (
            <div className="absolute inset-x-0 top-8 flex flex-col items-center gap-3 p-8">
              <p>{t("screen.results.nothing_found")}</p>
              <Button onClick={clearFilters}>{t("screen.results.filters.clear")}</Button>
            </div>
          )}
        </div>
        {details && <DetailsPanel view={view} />}
      </div>
      <BottomBar totals={totals} onShowHidden={clearFilters} say={say} />
      <p role="status" className="sr-only">
        {said}
      </p>
      <p role="status" className="sr-only">
        {filtered &&
          t("screen.results.status.found", {
            findings: t("screen.results.findings", { count: shown }),
          })}
      </p>
    </div>
  );
}

/** The button for it goes away with the filters: the list gets the focus. */
function clearFilters() {
  useResultsStore.getState().clearFilters();
  useResultsStore.setState({ grabFocus: true });
}

/** Gives the focus to the row that has asked for it. After the focus of the title of the screen. */
function useGrabbedFocus(loaded: boolean) {
  const grab = useResultsStore((state) => state.grabFocus);
  useEffect(() => {
    if (grab !== false && loaded) {
      const row = document.querySelector<HTMLElement>('[data-return-focus="results-tree"]');
      if (grab !== "polite" || !isTyping()) {
        (row ?? instead())?.focus({ preventScroll: true });
      }
      // The browser does not scroll to a row that has the focus already: the list has given it.
      row?.scrollIntoView({ block: "nearest" });
      useResultsStore.setState({ grabFocus: false });
    }
  }, [grab, loaded]);
}

/** The search or, without any findings, «Add folder…». */
function instead(): HTMLElement | null {
  return (
    document.querySelector<HTMLElement>("[data-results-search]") ??
    document.querySelector<HTMLElement>("[data-results-fallback]")
  );
}

function isTyping(): boolean {
  const { activeElement: active } = document;
  return active instanceof HTMLInputElement && active.type !== "checkbox";
}

/** The list stays as it was if the new one has not come. */
function useFailedUpdate(error: Error | null) {
  const { t } = useTranslation();
  useEffect(() => {
    if (error) {
      useToastStore.getState().showFailure(t("screen.results.not_updated"), error);
    }
  }, [error, t]);
}

function NoFindings() {
  const { t } = useTranslation();
  return (
    <div className="flex flex-col items-start gap-3 p-6">
      <h2 className="text-panel font-semibold">{t("screen.results.no_findings")}</h2>
      <p>{t("screen.results.no_findings_hint")}</p>
      <Warnings />
      <div className="flex flex-wrap gap-3">
        <AddFolderButton />
        <ToStart label={t("screen.results.change_scan")} />
        <Button
          data-return-focus="settings"
          onClick={() => {
            useAppStore.getState().openSettings("search");
          }}
        >
          {t("screen.journal.search_settings")}
        </Button>
      </div>
      <div className="-mx-6 self-stretch">
        <AddFolderState />
      </div>
    </div>
  );
}

function ToStart({ label }: { label: string }) {
  return (
    <Button
      onClick={() => {
        useAppStore.getState().go("welcome");
      }}
    >
      {label}
    </Button>
  );
}

/** Most reports are there at once: a text that only flashes says nothing. */
const LOADING_MS = 300;

function Loading() {
  const { t } = useTranslation();
  const [late, setLate] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => {
      setLate(true);
    }, LOADING_MS);
    return () => {
      clearTimeout(timer);
    };
  }, []);
  return (
    <p role="status" className="p-6 text-text-secondary">
      {late && t("screen.results.loading")}
    </p>
  );
}
