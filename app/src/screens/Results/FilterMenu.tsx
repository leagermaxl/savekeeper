import { ChevronDown } from "lucide-react";
import { Popover } from "radix-ui";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "../../components/Button";
import { Choice } from "../../components/Choice";
import { CATEGORIES } from "../../lib/category";
import { countFilters } from "../../lib/results/filters";
import { EVIDENCE_KINDS } from "../../lib/results/finding";
import { useResultsStore } from "../../store/results";

/** The filters of FR-11-04; the search and «Worth checking» are on the screen itself. */
export function FilterMenu() {
  const { t } = useTranslation();
  const count = useResultsStore((state) => countFilters(state.filters));
  return (
    <Popover.Root>
      <Popover.Trigger asChild>
        <Button>
          {count > 0
            ? t("screen.results.filters.title_active", { count })
            : t("screen.results.filters.title")}
          <ChevronDown aria-hidden className="ml-1 inline size-4 align-[-3px]" />
        </Button>
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content
          align="end"
          sideOffset={4}
          collisionPadding={8}
          aria-label={t("screen.results.filters.title")}
          className="z-20 max-h-(--radix-popover-content-available-height) overflow-y-auto rounded-panel border border-border bg-surface p-4 shadow-lg"
        >
          <Fields />
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}

function Fields() {
  const { t } = useTranslation();
  const filters = useResultsStore((state) => state.filters);
  const { setFilters, clearFilters } = useResultsStore.getState();
  const { categories, sources, onlySelected, onlySensitive, minBytes, maxBytes } = filters;
  return (
    <div className="grid grid-cols-2 gap-x-8 gap-y-4">
      <fieldset className="row-span-3">
        <legend className="mb-1 font-semibold">{t("screen.results.filters.categories")}</legend>
        {CATEGORIES.map((it) => (
          <Choice
            key={it}
            type="checkbox"
            label={t(`category.${it}`)}
            checked={categories.includes(it)}
            onChange={() => {
              setFilters({ categories: toggled(categories, it) });
            }}
          />
        ))}
      </fieldset>
      <fieldset>
        <legend className="mb-1 font-semibold">{t("screen.results.filters.sources")}</legend>
        {EVIDENCE_KINDS.map((it) => (
          <Choice
            key={it}
            type="checkbox"
            label={t(`screen.results.filters.source.${it}`)}
            checked={sources.includes(it)}
            onChange={() => {
              setFilters({ sources: toggled(sources, it) });
            }}
          />
        ))}
      </fieldset>
      <fieldset>
        <legend className="mb-1 font-semibold">{t("screen.results.filters.other")}</legend>
        <Choice
          type="checkbox"
          label={t("screen.results.filters.only_selected")}
          checked={onlySelected}
          onChange={() => {
            setFilters({ onlySelected: !onlySelected });
          }}
        />
        <Choice
          type="checkbox"
          label={t("screen.results.filters.only_sensitive")}
          checked={onlySensitive}
          onChange={() => {
            setFilters({ onlySensitive: !onlySensitive });
          }}
        />
      </fieldset>
      <fieldset>
        <legend className="mb-1 font-semibold">{t("screen.results.filters.size")}</legend>
        <div className="flex items-center gap-2">
          <Size
            label={t("screen.results.filters.size_from")}
            name={t("screen.results.filters.size_min")}
            bytes={minBytes}
            onChange={(bytes) => {
              setFilters({ minBytes: bytes });
            }}
          />
          <Size
            label={t("screen.results.filters.size_to")}
            name={t("screen.results.filters.size_max")}
            bytes={maxBytes}
            onChange={(bytes) => {
              setFilters({ maxBytes: bytes });
            }}
          />
        </div>
      </fieldset>
      <div className="col-span-2">
        <Button onClick={clearFilters}>{t("screen.results.filters.clear")}</Button>
      </div>
    </div>
  );
}

function toggled<T>(list: T[], item: T): T[] {
  return list.includes(item) ? list.filter((it) => it !== item) : [...list, item];
}

const MIB = 1024 * 1024;

/** `1,5` megabytes in bytes; `undefined` for an empty field or anything else. */
function parseSize(text: string): number | undefined {
  const value = Number(text.trim().replace(",", "."));
  return text.trim() !== "" && value >= 0 ? value * MIB : undefined;
}

interface SizeProps {
  /** The visible label; `name` is for screen readers. */
  label: string;
  name: string;
  bytes: number | undefined;
  onChange: (bytes: number | undefined) => void;
}

function Size({ label, name, bytes, onChange }: SizeProps) {
  const [draft, setDraft] = useState("");
  // The filter may have been cleared elsewhere.
  const text = parseSize(draft) === bytes ? draft : bytes === undefined ? "" : String(bytes / MIB);
  const invalid = text.trim() !== "" && parseSize(text) === undefined;
  return (
    <label className="flex items-center gap-2">
      <span aria-hidden>{label}</span>
      <input
        type="text"
        inputMode="decimal"
        aria-label={name}
        aria-invalid={invalid || undefined}
        value={text}
        className={`h-8 w-20 rounded-control border bg-surface px-2 text-right tabular-nums select-text ${invalid ? "border-danger" : "border-control"}`}
        onChange={(event) => {
          setDraft(event.target.value);
          onChange(parseSize(event.target.value));
        }}
      />
    </label>
  );
}
