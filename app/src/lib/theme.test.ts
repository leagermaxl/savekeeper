import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { applyTheme } from "./theme";

/** The Windows theme behind `prefers-color-scheme`. */
class SystemTheme extends EventTarget {
  matches = false;
  listeners = 0;

  override addEventListener(...args: Parameters<EventTarget["addEventListener"]>) {
    this.listeners += 1;
    super.addEventListener(...args);
  }

  override removeEventListener(...args: Parameters<EventTarget["removeEventListener"]>) {
    this.listeners -= 1;
    super.removeEventListener(...args);
  }

  switchTo(theme: "light" | "dark") {
    this.matches = theme === "dark";
    this.dispatchEvent(new Event("change"));
  }
}

let system: SystemTheme;
const shown = () => document.documentElement.dataset["theme"];

beforeEach(() => {
  system = new SystemTheme();
  const matchMedia = vi.fn(() => system);
  vi.stubGlobal("matchMedia", matchMedia);
  applyTheme("system");
  expect(matchMedia).toHaveBeenCalledWith("(prefers-color-scheme: dark)");
});

afterEach(() => {
  applyTheme("light");
  vi.unstubAllGlobals();
});

test("the system theme is followed while the program runs", () => {
  expect(shown()).toBe("light");
  system.switchTo("dark");
  expect(shown()).toBe("dark");
  system.switchTo("light");
  expect(shown()).toBe("light");
});

test("a chosen theme does not change with the system", () => {
  applyTheme("dark");
  expect(shown()).toBe("dark");
  system.switchTo("light");
  expect(shown()).toBe("dark");

  applyTheme("light");
  system.switchTo("dark");
  expect(shown()).toBe("light");
});

test("back to the system theme: its current value at once", () => {
  applyTheme("light");
  system.switchTo("dark");
  applyTheme("system");
  expect(shown()).toBe("dark");
  system.switchTo("light");
  expect(shown()).toBe("light");
});

test("repeated calls leave no more than one listener", () => {
  for (const theme of ["dark", "system", "system", "light", "system"] as const) {
    applyTheme(theme);
  }
  expect(system.listeners).toBeLessThanOrEqual(1);
});
