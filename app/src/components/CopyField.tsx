import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "./Button";

interface Props {
  text: string;
  /** What the text is, for screen readers. */
  label: string;
  /** One line by default; more of them scroll. */
  rows?: number;
}

/** A command or JSON to be selected or copied. */
export function CopyField({ text, label, rows = 1 }: Props) {
  const { t } = useTranslation();
  const [result, setResult] = useState<"copied" | "copy_failed">();
  const field = useRef<HTMLTextAreaElement>(null);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text);
      setResult("copied");
    } catch {
      field.current?.focus();
      field.current?.select();
      setResult("copy_failed");
    }
  };
  return (
    <div className={rows === 1 ? "flex flex-wrap items-center gap-2" : ""}>
      <textarea
        ref={field}
        readOnly
        rows={rows}
        wrap="off"
        spellCheck={false}
        aria-label={label}
        value={text}
        className={`resize-none rounded-control border border-control bg-surface font-mono text-caption select-text ${
          rows === 1 ? "h-8 min-w-60 flex-1 overflow-hidden px-2 py-1.5" : "block w-full p-3"
        }`}
      />
      <div className={`flex items-center gap-2 ${rows === 1 ? "" : "mt-2"}`}>
        <Button
          onClick={() => {
            void copy();
          }}
        >
          {t("screen.journal.copy_action")}
        </Button>
        {/* It is always there: screen readers follow the changes inside it. */}
        <span role="status">{result && t(`screen.journal.${result}`)}</span>
      </div>
    </div>
  );
}
