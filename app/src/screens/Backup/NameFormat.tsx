import { ChevronDown, ChevronRight } from "lucide-react";
import { useId, useState } from "react";
import { useTranslation } from "react-i18next";

import type { BackupFormat } from "../../bindings";
import { Choice } from "../../components/Choice";

const FORMATS: BackupFormat[] = ["zip", "dir"];

/** Rust would replace them silently (SPEC-10 FR-10-14). */
// eslint-disable-next-line no-control-regex
const INVALID = /[<>:"/\\|?*\u0000-\u001f]/g;

interface Props {
  name: string;
  format: BackupFormat;
  /** An empty name stands for the default one. */
  onName: (name: string) => void;
  onFormat: (format: BackupFormat) => void;
}

/** «Name and format» in one line, or as fields after a click. */
export function NameFormat({ name, format, onName, onFormat }: Props) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  // While it is empty the user is typing another one.
  const [empty, setEmpty] = useState(false);
  const ids = { fields: useId(), name: useId(), group: useId() };
  const Chevron = open ? ChevronDown : ChevronRight;
  return (
    <div>
      <button
        type="button"
        aria-expanded={open}
        aria-controls={open ? ids.fields : undefined}
        className="flex min-h-8 max-w-full items-center gap-2 rounded-control text-left"
        onClick={() => {
          setOpen(!open);
        }}
      >
        <Chevron aria-hidden className="size-4 shrink-0" />
        <span className="wrap-anywhere">
          {t("screen.backup.name_format", { name, format: t(`screen.backup.format.${format}`) })}
        </span>
      </button>
      {open && (
        <div id={ids.fields} className="mt-2 ml-6 flex flex-col gap-3">
          <div className="flex items-center gap-2">
            <label htmlFor={ids.name}>{t("screen.backup.name")}</label>
            <input
              id={ids.name}
              type="text"
              autoComplete="off"
              spellCheck={false}
              className="h-8 min-w-0 flex-1 rounded-control border border-control bg-surface px-2 select-text"
              value={empty ? "" : name}
              onChange={(event) => {
                const value = event.target.value.replace(INVALID, "_");
                setEmpty(value === "");
                onName(value);
              }}
              onBlur={(event) => {
                setEmpty(false);
                onName(event.target.value.trim());
              }}
            />
          </div>
          <div role="radiogroup" aria-label={t("screen.backup.format.title")} className="flex gap-6">
            {FORMATS.map((it) => (
              <Choice
                key={it}
                type="radio"
                name={ids.group}
                label={t(`screen.backup.format.${it}`)}
                checked={format === it}
                onChange={() => {
                  onFormat(it);
                }}
              />
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
