import { useId, type RefObject } from "react";
import { useTranslation } from "react-i18next";

import { SearchField } from "../../components/SearchField";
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
  const query = useResultsStore((state) => state.query);
  const { setGrouping, setQuery } = useResultsStore.getState();
  return (
    <div className="flex flex-wrap items-center gap-3 px-6 py-3">
      <SearchField
        ref={search}
        marker="data-results-search"
        label={t("screen.results.search")}
        query={query}
        onFind={setQuery}
        onEmpty={() => {
          useResultsStore.setState({ grabFocus: true });
        }}
      />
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
