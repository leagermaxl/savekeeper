import { useEffect } from "react";

import { commands } from "../bindings";

/**
 * For a screen with the error of a scan or a backup (`shown`): when the user leaves it, the
 * taskbar icon forgets the error too (SPEC-11 §4.18).
 */
export function useTaskbarError(shown: boolean): void {
  useEffect(() => {
    if (!shown) {
      return;
    }
    return () => {
      commands.clearTaskbarError().catch((error: unknown) => {
        // The next scan or backup replaces it.
        console.error(error);
      });
    };
  }, [shown]);
}
