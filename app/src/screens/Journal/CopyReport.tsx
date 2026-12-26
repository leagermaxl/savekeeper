import { useMutation } from "@tanstack/react-query";
import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { JournalDto } from "../../bindings";
import { Button } from "../../components/Button";
import { useEscape } from "../../lib/escape";
import { reportText } from "./report-text";

/** «Copy for a bug report»: first shows the text, copies it only on request (SPEC-11 FR-11-31). */
export function CopyReport({ journal }: { journal: JournalDto }) {
  const { t } = useTranslation();
  // `null`: it was closed. The text stays as it was shown, whatever comes into the Journal.
  const [text, setText] = useState<string | null>();
  const prepare = useMutation({ mutationFn: reportText, onSuccess: setText });
  if (typeof text === "string") {
    return (
      <Report
        text={text}
        onClose={() => {
          setText(null);
        }}
      />
    );
  }
  return (
    <Button
      // The focus comes back from the text.
      autoFocus={text === null}
      onClick={() => {
        if (!prepare.isPending) {
          prepare.mutate(journal);
        }
      }}
    >
      {t("screen.journal.copy")}
    </Button>
  );
}

function Report({ text, onClose }: { text: string; onClose: () => void }) {
  const { t } = useTranslation();
  const [result, setResult] = useState<"copied" | "copy_failed">();
  const field = useRef<HTMLTextAreaElement>(null);
  const hint = useId();
  useEscape(onClose);
  useEffect(() => {
    field.current?.focus();
  }, []);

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
    <div role="group" aria-label={t("screen.journal.copy_field")}>
      <textarea
        ref={field}
        readOnly
        rows={12}
        wrap="off"
        spellCheck={false}
        aria-label={t("screen.journal.copy_field")}
        aria-describedby={hint}
        value={text}
        className="block w-full resize-none rounded-control border border-control bg-surface p-3 font-mono text-caption select-text"
      />
      <p id={hint} className="mt-2">
        {t("screen.journal.copy_hint")}
      </p>
      <div className="mt-3 flex flex-wrap items-center gap-2">
        <Button
          onClick={() => {
            void copy();
          }}
        >
          {t("screen.journal.copy_action")}
        </Button>
        <Button onClick={onClose}>{t("screen.common.close")}</Button>
        {/* It is always there: screen readers follow the changes inside it. */}
        <p role="status">{result && t(`screen.journal.${result}`)}</p>
      </div>
    </div>
  );
}
