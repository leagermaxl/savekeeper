import { X } from "lucide-react";
import { useEffect, useId, useRef, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { useEscape } from "../../lib/escape";

interface Props {
  title: string;
  /** Below the title. */
  kind?: ReactNode;
  /** Key of the row it is about: another one starts at the top. */
  shown: string | undefined;
  onClose: () => void;
  children: ReactNode;
}

/**
 * The panel beside a tree. In a narrow window it covers a part of the list, but the list still
 * works.
 */
export function PanelFrame({ title, kind, shown, onClose, children }: Props) {
  const { t } = useTranslation();
  const id = useId();
  const scroller = useRef<HTMLElement>(null);

  // Also from the list, and after a click on a text; a question inside closes first.
  useEscape(onClose);

  useEffect(() => {
    if (scroller.current) {
      scroller.current.scrollTop = 0;
    }
  }, [shown]);

  return (
    <aside
      ref={scroller}
      aria-labelledby={id}
      className="absolute inset-y-0 right-0 z-10 w-85 overflow-y-auto border-l border-border bg-surface transition-[translate,opacity] duration-150 min-[1200px]:static min-[1200px]:shrink-0 starting:translate-x-4 starting:opacity-0"
    >
      <div className="sticky top-0 z-10 flex items-start gap-2 border-b border-border bg-surface py-2 pr-2 pl-4">
        <div className="min-w-0 flex-1 py-0.5">
          <h2 id={id} className="text-panel font-semibold wrap-anywhere select-text">
            {title}
          </h2>
          {kind}
        </div>
        <button
          type="button"
          aria-label={t("screen.results.details.close")}
          className="grid size-7 shrink-0 place-items-center rounded-control hover:bg-hover"
          onClick={onClose}
        >
          <X aria-hidden className="size-4" />
        </button>
      </div>
      {children}
    </aside>
  );
}

/** A part of the panel. */
export function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="flex flex-col items-stretch gap-3 px-4 py-3">
      <h3 className="font-semibold">{title}</h3>
      {children}
    </section>
  );
}
