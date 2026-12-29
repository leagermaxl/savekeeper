import { useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import type { AppInfo } from "../../bindings";
import { Button } from "../../components/Button";
import { formatDay } from "../../lib/format";

/** The name, the version and the build; `children` is why they are not known. */
export function Version({ info, children }: { info: AppInfo | undefined; children: ReactNode }) {
  const { t, i18n } = useTranslation();
  // `0.1.0+g1a2b3c4d.dirty`: the number is before `+`.
  const number = info?.version.replace(/\+.*/, "");
  return (
    <section>
      <p className="text-panel font-semibold">{["SaveKeeper", number].filter(Boolean).join(" ")}</p>
      <p className="text-text-secondary">{t("screen.about.slogan")}</p>
      {info && (
        <>
          <p className="mt-1">
            {t(info.git_hash === "unknown" ? "screen.about.build_no_hash" : "screen.about.build", {
              hash: info.git_hash,
              date: formatDay(new Date(`${info.build_date}T00:00:00`), i18n.language),
            })}
            {info.version.includes(".dirty") && t("screen.about.build_dirty")}
          </p>
          <Copy text={`SaveKeeper ${info.version} (${info.build_date})`} />
        </>
      )}
      {children}
    </section>
  );
}

/** «Copy version». If the clipboard is busy, the text appears, already selected. */
function Copy({ text }: { text: string }) {
  const { t } = useTranslation();
  const [result, setResult] = useState<"copied" | "copy_failed">();
  const shown = useRef<HTMLParagraphElement>(null);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text);
      setResult("copied");
    } catch {
      setResult("copy_failed");
      if (shown.current) {
        getSelection()?.selectAllChildren(shown.current);
      }
    }
  };
  return (
    <>
      <div className="mt-3 flex flex-wrap items-center gap-3">
        <Button
          onClick={() => {
            void copy();
          }}
        >
          {t("screen.about.copy_version")}
        </Button>
        {/* It is always there: screen readers follow the changes inside it. */}
        <p role="status">{result && t(`screen.journal.${result}`)}</p>
      </div>
      <p
        ref={shown}
        hidden={result !== "copy_failed"}
        className="mt-2 font-mono text-caption select-text"
      >
        {text}
      </p>
    </>
  );
}
