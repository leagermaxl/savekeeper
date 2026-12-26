import { useEffect, useId, useRef, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "./Button";

interface Props {
  title: string;
  /** The large title: only Welcome and the summary of a backup (SPEC-11 §4.11). */
  hero?: boolean;
  /** For screens with «Back»; Esc does the same. */
  onBack?: () => void;
  /** Above the title; read out together with it, because the title has the focus. */
  banner?: ReactNode;
  /** Bar above the content. In the markup and for Tab it is last (SPEC-11 §4.15). */
  topBar?: ReactNode;
  children?: ReactNode;
}

/** Common layout of the screens: a title, which gets the focus, and one scrolling column. */
export function ScreenLayout({ title, hero = false, onBack, banner, topBar, children }: Props) {
  const { t } = useTranslation();
  const heading = useRef<HTMLHeadingElement>(null);
  const bannerId = useId();
  // `null` and `false` draw nothing either.
  const hasBanner = Boolean(banner);

  // A screen reader starts reading from the new screen, Tab leads to its first control.
  useEffect(() => {
    heading.current?.focus();
  }, []);

  useEffect(() => {
    if (!onBack) {
      return;
    }
    const onKeyDown = (event: KeyboardEvent) => {
      // A field or a dialog that has used Esc prevents the default.
      if (event.key === "Escape" && !event.defaultPrevented && !event.isComposing) {
        onBack();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [onBack]);

  const size = hero ? "text-hero" : "text-title";
  const h1 = (
    <h1
      ref={heading}
      tabIndex={-1}
      aria-describedby={hasBanner ? bannerId : undefined}
      className={`${size} font-semibold outline-none`}
    >
      {title}
    </h1>
  );
  return (
    <div className="flex h-full flex-col">
      <main className="flex min-h-0 flex-1 flex-col">
        {onBack && (
          <div className="flex items-center gap-4 border-b border-border px-6 py-3">
            <Button onClick={onBack}>{t("screen.common.back")}</Button>
            {h1}
          </div>
        )}
        <div className="min-h-0 flex-1 overflow-y-auto">
          <div className="max-w-160 p-6">
            {hasBanner && (
              <div id={bannerId} className="mb-4">
                {banner}
              </div>
            )}
            {!onBack && h1}
            {children}
          </div>
        </div>
      </main>
      {topBar !== undefined && (
        <header className="order-first flex items-center gap-2 border-b border-border px-6 py-3">
          {topBar}
        </header>
      )}
    </div>
  );
}
