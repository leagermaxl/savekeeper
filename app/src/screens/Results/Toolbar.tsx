import { Search } from "lucide-react";
import { useEffect, useId, useRef, useState, type RefObject } from "react";
import { useTranslation } from "react-i18next";

import type { Grouping } from "../../lib/results/tree";
import { useResultsStore } from "../../store/results";
import { AddFolderButton } from "./AddFolder";
import { FilterMenu } from "./FilterMenu";

const GROUPINGS: Grouping[] = ["category", "app"];

interface Props {
  search: RefObject<HTMLInputElement>;
}

/** Search, «Add folder…», grouping and filters. */
export function Toolbar({ search }: Props) {
  const { t } = useTranslation();
  const id = useId();
  const grouping = useResultsStore((state) => state.grouping);
  const { setGrouping } = useResultsStore.getState();
  return (
    <div className="flex flex-wrap items-center gap-3 px-6 py-3">
      <SearchField search={search} />
      <AddFolderButton />
      <div className="ml-auto flex items-center gap-3">
        <label htmlFor={id} className="text-text-secondary">
          {t("screen.results.grouping.label")}
        </label>
        <select
          id={id}
          value={grouping}
          className="h-8 rounded-control border border-control bg-surface px-2 hover:bg-hover"
          onChange={(event) => {
            setGrouping(event.target.value as Grouping);
          }}
        >
          {GROUPINGS.map((it) => (
            <option key={it} value={it}>
              {t(`screen.results.grouping.${it}`)}
            </option>
          ))}
        </select>
        <FilterMenu />
      </div>
    </div>
  );
}

/** A large report is not searched after every letter of a fast typist. */
const PAUSE_MS = 120;

function SearchField({ search }: Props) {
  const { t } = useTranslation();
  const query = useResultsStore((state) => state.query);
  /** What is typed but not searched for yet. */
  const [draft, setDraft] = useState<string>();
  const timer = useRef<ReturnType<typeof setTimeout>>();
  useEffect(
    () => () => {
      clearTimeout(timer.current);
    },
    [],
  );
  const find = (text: string) => {
    clearTimeout(timer.current);
    setDraft(undefined);
    useResultsStore.getState().setQuery(text);
  };
  return (
    <div className="relative w-80 min-w-48 shrink">
      <Search
        aria-hidden
        className="pointer-events-none absolute top-2 left-2 size-4 text-text-secondary"
      />
      <input
        ref={search}
        type="search"
        data-results-search
        aria-label={t("screen.results.search")}
        placeholder={t("screen.results.search_hint")}
        value={draft ?? query}
        spellCheck={false}
        className="h-8 w-full rounded-control border border-control bg-surface pr-2 pl-8 select-text placeholder:text-text-secondary"
        onChange={(event) => {
          const text = event.target.value;
          setDraft(text);
          clearTimeout(timer.current);
          timer.current = setTimeout(() => {
            find(text);
          }, PAUSE_MS);
        }}
        onBlur={() => {
          if (draft !== undefined) {
            find(draft);
          }
        }}
        onKeyDown={(event) => {
          if (event.key === "Enter" && draft !== undefined) {
            find(draft);
          } else if (event.key === "Escape") {
            event.preventDefault();
            if ((draft ?? query) === "") {
              useResultsStore.setState({ grabFocus: true });
            } else {
              find("");
            }
          }
        }}
      />
    </div>
  );
}
