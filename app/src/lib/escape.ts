import { useEffect, useRef } from "react";

interface Layer {
  close: () => void;
}

/** What Esc may close, the innermost one last. */
const layers: Layer[] = [];

// On the window: a click on the text takes the focus away from the buttons.
function onKeyDown(event: KeyboardEvent) {
  // A field or a dialog that has used Esc prevents the default.
  if (event.key === "Escape" && !event.defaultPrevented && !event.isComposing) {
    const inner = layers.at(-1);
    if (inner) {
      event.preventDefault();
      inner.close();
    }
  }
}

/**
 * Esc means `onEscape`, but only for the innermost part that is open: a question on a screen
 * with «Back» closes without the screen (SPEC-11 §4.17). `screen` is for the screen itself.
 */
export function useEscape(
  onEscape: (() => void) | undefined,
  { screen = false }: { screen?: boolean } = {},
): void {
  const latest = useRef(onEscape);
  useEffect(() => {
    latest.current = onEscape;
  });
  const active = onEscape !== undefined;
  useEffect(() => {
    if (!active) {
      return;
    }
    const layer: Layer = {
      close: () => {
        latest.current?.();
      },
    };
    if (screen) {
      // Parts of the screen that open together with it come before it.
      layers.unshift(layer);
    } else {
      layers.push(layer);
    }
    if (layers.length === 1) {
      window.addEventListener("keydown", onKeyDown);
    }
    return () => {
      layers.splice(layers.indexOf(layer), 1);
      if (layers.length === 0) {
        window.removeEventListener("keydown", onKeyDown);
      }
    };
  }, [active, screen]);
}
