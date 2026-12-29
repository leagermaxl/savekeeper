import { useState } from "react";
import { useTranslation } from "react-i18next";

import { setExtras } from "../../api/restore";
import type { RestorePackageDto } from "../../bindings";
import { Button } from "../../components/Button";
import { Choice } from "../../components/Choice";
import { normalize } from "../../lib/fuzzy";
import { isThere, useRestoreStore } from "../../store/restore";

interface Props {
  packages: RestorePackageDto[];
  chosen: RestorePackageDto[];
}

/** Checkboxes in the page: more of them make it slow, and nobody reads them. */
const SHOWN = 200;

/** Which programs to install. winget has no other names for them than their ids. */
export function ProgramPicker({ packages, chosen }: Props) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const words = normalize(query).split(" ").filter(Boolean);
  const found = packages.filter(({ id }) => {
    const name = normalize(id);
    return words.every((word) => name.includes(word));
  });
  const marked = new Set(chosen.map(({ id }) => id));
  const mark = (ids: RestorePackageDto[], wanted: boolean) => {
    const { programs } = useRestoreStore.getState().extras;
    const change = Object.fromEntries(ids.map(({ id }) => [id, wanted]));
    setExtras({ programs: { ...programs, ...change } });
  };
  const rest = found.length - SHOWN;
  return (
    <div className="mt-2 flex flex-col gap-2">
      <div className="flex flex-wrap items-center gap-3">
        <input
          type="search"
          aria-label={t("screen.restore.programs.search")}
          placeholder={t("screen.restore.programs.search")}
          value={query}
          spellCheck={false}
          className="h-8 w-80 rounded-control border border-control bg-surface px-2 select-text placeholder:text-text-secondary"
          onChange={(event) => {
            setQuery(event.target.value);
          }}
        />
        <Button
          onClick={() => {
            mark(found, true);
          }}
        >
          {t("screen.restore.programs.mark_all")}
        </Button>
        <Button
          onClick={() => {
            mark(found, false);
          }}
        >
          {t("screen.restore.programs.unmark_all")}
        </Button>
      </div>
      <div
        role="group"
        aria-label={t("screen.restore.programs.title")}
        className="max-h-64 overflow-y-auto rounded-panel border border-border px-3 py-1"
      >
        {found.slice(0, SHOWN).map((it) => (
          <Choice
            key={it.id}
            type="checkbox"
            label={it.id}
            hint={isThere(it) ? t("screen.restore.programs.there") : undefined}
            checked={marked.has(it.id)}
            onChange={(event) => {
              mark([it], event.target.checked);
            }}
          />
        ))}
        {rest > 0 && <p>{t("screen.restore.programs.search_more", { count: rest })}</p>}
      </div>
      <p role="status" className="empty:hidden">
        {found.length === 0 && t("screen.results.nothing_found")}
      </p>
    </div>
  );
}
