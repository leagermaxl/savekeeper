import { ArrowDown, ArrowUp } from "lucide-react";
import { useTranslation } from "react-i18next";

import type { Column } from "../../lib/results/rows";
import { useResultsStore } from "../../store/results";
import { HEADER_HEIGHT } from "../TreeGrid/sizes";
import { GRID, WIDE_ONLY } from "./columns";

/** The names of the columns; each one sorts by it. */
export function Header() {
  const { t } = useTranslation();
  return (
    <div
      role="row"
      aria-rowindex={1}
      style={{ height: HEADER_HEIGHT }}
      className={`${GRID} sticky top-0 z-10 border-b border-border bg-surface pr-3`}
    >
      <span role="columnheader">
        <span className="sr-only">{t("screen.results.column.selected")}</span>
      </span>
      <SortBy column="title" className="pl-5" />
      <SortBy column="reason" />
      <SortBy column="size" className="justify-self-end" />
      <SortBy column="date" className={`${WIDE_ONLY} justify-self-end`} />
      <SortBy column="score" className="pl-5" />
      <span role="columnheader">
        <span className="sr-only">{t("screen.results.column.marks")}</span>
      </span>
    </div>
  );
}

function SortBy({ column, className = "" }: { column: Column; className?: string }) {
  const { t } = useTranslation();
  const { column: current, descending } = useResultsStore((state) => state.sort);
  const setSort = useResultsStore((state) => state.setSort);
  const active = current === column;
  const Arrow = descending ? ArrowDown : ArrowUp;
  return (
    <span
      role="columnheader"
      aria-sort={active ? (descending ? "descending" : "ascending") : undefined}
      className={className}
    >
      <button
        type="button"
        className="flex min-h-6 min-w-6 items-center gap-1 rounded-control text-caption text-text-secondary hover:text-text"
        onClick={() => {
          setSort(column);
        }}
      >
        {t(`screen.results.column.${column}`)}
        {active && <Arrow aria-hidden className="size-3" />}
      </button>
    </span>
  );
}
