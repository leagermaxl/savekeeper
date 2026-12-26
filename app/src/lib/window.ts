import { commands } from "../bindings";

/**
 * Shows the main window, which starts hidden, once the page is on the screen: the window must
 * not flash white (SPEC-11 §4.11). Call it right after the first render.
 */
export function showAfterPaint(): void {
  // The first frame draws the page, the second one starts after that.
  requestAnimationFrame(() => {
    requestAnimationFrame(() => {
      commands.showWindow().catch((error: unknown) => {
        // The program shows the window by itself a little later.
        console.error(error);
      });
    });
  });
}
