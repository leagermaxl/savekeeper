import { useEffect, useId, useRef, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { useEscape } from "../lib/escape";
import { takeReturnFocus } from "../lib/return-focus";
import { Button } from "./Button";

interface Props {
  title: string;
  /** Below the title of a screen with «Back». */
  subtitle?: ReactNode;
  /** The large title: only Welcome and the summary of a backup (SPEC-11 §4.11). */
  hero?: boolean;
  /** For screens with «Back»; Esc does the same. */
  onBack?: () => void;
  /** Instead of «Back», where it takes away what the user has done: then Esc does nothing. */
  backLabel?: string;
  /** Why the user can not go back now. */
  backOff?: string | undefined;
  /** Above the title; read out together with it, because the title has the focus. */
  banner?: ReactNode;
  /** Bar above the content. In the markup and for Tab it is last (SPEC-11 §4.15). */
  topBar?: ReactNode;
  /** Bar below the content, always visible. */
  footer?: ReactNode;
  /** A column of 720 px instead of 640 px, for the backup screens (SPEC-11 §4.14). */
  wide?: boolean;
  /**
   * The content takes all the room and scrolls by itself. Without «Back» the title is only for
   * screen readers.
   */
  fill?: boolean;
  children?: ReactNode;
}

/** Common layout of the screens: a title, which gets the focus, and one scrolling column. */
export function ScreenLayout({
  title,
  subtitle,
  hero = false,
  onBack,
  backLabel,
  backOff,
  banner,
  topBar,
  footer,
  wide = false,
  fill = false,
  children,
}: Props) {
  const { t } = useTranslation();
  const heading = useRef<HTMLHeadingElement>(null);
  const bannerId = useId();
  // `null` and `false` draw nothing either.
  const hasBanner = Boolean(banner);

  // A screen reader starts reading from the new screen, Tab leads to its first control.
  // After «Back» the focus is where the user left the screen, if there is such a place.
  useEffect(() => {
    (takeReturnFocus() ?? heading.current)?.focus();
  }, []);

  useEscape(backLabel === undefined ? onBack : undefined, { screen: true });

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
            <Button
              aria-disabled={backOff !== undefined || undefined}
              title={backOff}
              onClick={() => {
                if (backOff === undefined) {
                  onBack();
                }
              }}
            >
              {backLabel ?? t("screen.common.back")}
            </Button>
            <div>
              {h1}
              {/* `null` and `false` draw nothing either. */}
              {Boolean(subtitle) && <p className="text-text-secondary">{subtitle}</p>}
            </div>
          </div>
        )}
        {fill && !onBack && <div className="sr-only">{h1}</div>}
        {fill ? (
          children
        ) : (
          <div className="min-h-0 flex-1 overflow-y-auto">
            <div className={`${wide ? "max-w-192" : "max-w-160"} p-6`}>
              {hasBanner && (
                <div id={bannerId} className="mb-4">
                  {banner}
                </div>
              )}
              {!onBack && h1}
              {children}
            </div>
          </div>
        )}
        {footer !== undefined && (
          <div className="border-t border-border bg-surface px-6 py-3">{footer}</div>
        )}
      </main>
      {topBar !== undefined && (
        <header className="order-first flex items-center gap-2 border-b border-border px-6 py-3">
          {topBar}
        </header>
      )}
    </div>
  );
}
