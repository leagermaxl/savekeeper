import { useEffect, useRef } from "react";

/** Calls `onReturn` when the user comes back to the window. */
export function useWindowReturn(onReturn: () => void): void {
  const latest = useRef(onReturn);
  useEffect(() => {
    latest.current = onReturn;
  });
  useEffect(() => {
    const listener = () => {
      latest.current();
    };
    window.addEventListener("focus", listener);
    return () => {
      window.removeEventListener("focus", listener);
    };
  }, []);
}
