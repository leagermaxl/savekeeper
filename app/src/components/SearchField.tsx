import { Search } from "lucide-react";
import { forwardRef, useEffect, useRef, useState, type RefObject } from "react";
import { useTranslation } from "react-i18next";

import { opensSearch } from "./TreeGrid/keyboard";

/** A large list is not searched after every letter of a fast typist. */
const PAUSE_MS = 120;

interface Props {
  label: string;
  query: string;
  /** An attribute to find the field by. */
  marker?: string;
  onFind: (query: string) => void;
  /** Esc in the empty field. */
  onEmpty: () => void;
}

/** The search above a tree. */
export const SearchField = forwardRef<HTMLInputElement, Props>(function SearchField(
  { label, query, marker, onFind, onEmpty },
  ref,
) {
  const { t } = useTranslation();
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
    onFind(text);
  };
  return (
    <div className="relative w-80 min-w-48 shrink">
      <Search
        aria-hidden
        className="pointer-events-none absolute top-2 left-2 size-4 text-text-secondary"
      />
      <input
        ref={ref}
        type="search"
        {...(marker !== undefined && { [marker]: true })}
        aria-label={label}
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
              onEmpty();
            } else {
              find("");
            }
          }
        }}
      />
    </div>
  );
});

/** «/» and Ctrl+F lead to the search. */
export function useSearchKey(search: RefObject<HTMLInputElement>): void {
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
  }, [search]);
}
