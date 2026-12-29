import { render } from "@testing-library/react";
import axe from "axe-core";
import { beforeEach, describe, expect, test, vi } from "vitest";

import { App } from "./App";
import { applyLanguage } from "./i18n";
import { applyTheme } from "./lib/theme";
import { mockLayout } from "./screens/Results/test-helpers";
import { backend, settled } from "./test-backend";
import { SHOTS } from "./test-screens";

beforeEach(() => {
  mockLayout();
  Element.prototype.scrollIntoView = vi.fn();
  vi.stubGlobal("matchMedia", () => Object.assign(new EventTarget(), { matches: false }));
  sessionStorage.clear();
});

// The contrast needs a layout: the pairs of colors are checked by `styles/tokens.test.ts`. Without
// it the themes do not differ for axe, so each language has one of them.
describe.each([
  ["ru", "light"],
  ["en", "dark"],
] as const)("no problems of accessibility: %s, %s", (language, theme) => {
  test.each(SHOTS)("$name", { timeout: 30_000 }, async ({ answers, text, show }) => {
    applyLanguage(language);
    applyTheme(theme);
    backend(answers);
    render(<App />);
    await settled();
    await show();
    await settled();
    expect(document.body.textContent).toContain(text());
    // In a low window a dialog scrolls: its last buttons can be reached (SPEC-11 NFR-11-04).
    for (const dialog of document.querySelectorAll('[role="dialog"], [role="alertdialog"]')) {
      expect(dialog.className).toMatch(/(^| )max-h-\S+ .*overflow-y-auto/);
    }
    const { violations } = await axe.run(document.body, {
      rules: { "color-contrast": { enabled: false } },
    });
    const found = violations.map(
      ({ id, impact, nodes }) =>
        `${String(impact)} ${id}: ${nodes.map((it) => it.html).join(" ")}`,
    );
    expect(found).toEqual([]);
  });
});
