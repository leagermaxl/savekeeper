import { useEffect, useRef, type RefObject } from "react";

/**
 * When `state` changes and the control with the focus goes away with it, `target` gets the focus.
 * A focus that the user has moved somewhere else stays there.
 */
export function useKeptFocus(target: RefObject<HTMLElement>, state: unknown): void {
  const before = useRef(state);
  useEffect(() => {
    if (before.current !== state) {
      before.current = state;
      if (document.activeElement === document.body) {
        target.current?.focus();
      }
    }
  }, [target, state]);
}
