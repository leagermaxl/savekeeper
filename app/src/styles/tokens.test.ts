import { describe, expect, test } from "vitest";

import index from "./index.css?raw";
import tokens from "./tokens.css?raw";

type Roles = Record<string, string>;

/** Custom properties by selector: one entry per block without nested blocks. */
function blocks(css: string): Map<string, Roles> {
  const code = css.replace(/\/\*.*?\*\//gs, "");
  return new Map(
    [...code.matchAll(/([^{};]+)\{([^{}]*)\}/g)].map(([, selector = "", body = ""]) => [
      selector.trim().replace(/\s+/g, " "),
      Object.fromEntries(
        [...body.matchAll(/([\w*-]+):\s*([^;]+);/g)].map(([, name = "", value = ""]) => [
          name.replace(/^--/, ""),
          value.trim(),
        ]),
      ),
    ]),
  );
}

function luminance(hex: string): number {
  const channels = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(hex)?.slice(1);
  if (!channels) {
    throw new Error(`not #rrggbb: ${hex}`);
  }
  const [r = 0, g = 0, b = 0] = channels.map((channel) => {
    const value = parseInt(channel, 16) / 255;
    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/** Contrast ratio of WCAG 2.2. */
function contrast(a: string, b: string): number {
  const [low = 0, high = 0] = [luminance(a), luminance(b)].sort((x, y) => x - y);
  return (high + 0.05) / (low + 0.05);
}

const css = blocks(tokens);
const THEMES = {
  light: css.get(":root") ?? {},
  dark: css.get(':root[data-theme="dark"]') ?? {},
};

const SURFACES = ["bg", "surface", "hover", "selected"];
const STATUSES = ["danger", "warning", "success"];
const on = (role: string, backgrounds: string[]) =>
  backgrounds.map((background): [string, string] => [role, background]);

/** The table of SPEC-11 §4.11: pairs, the worst contrast of each theme, the WCAG limit. */
const TABLE = [
  { pairs: on("text", SURFACES), light: 13.8, dark: 10.1, limit: 4.5 },
  { pairs: on("text-secondary", SURFACES), light: 5.8, dark: 5.6, limit: 4.5 },
  { pairs: on("accent", SURFACES), light: 5.7, dark: 5.9, limit: 4.5 },
  { pairs: on("control", SURFACES), light: 3.2, dark: 3.4, limit: 3 },
  { pairs: on("on-accent", ["accent"]), light: 6.8, dark: 7.9, limit: 4.5 },
  {
    pairs: STATUSES.flatMap((role) => on(role, ["bg", "surface", `${role}-bg`])),
    light: 5.7,
    dark: 7,
    limit: 4.5,
  },
];

function worst(roles: Roles, pairs: [string, string][]): number {
  return Math.min(...pairs.map(([a, b]) => contrast(roles[a] ?? "", roles[b] ?? "")));
}

describe.each(["light", "dark"] as const)("the %s theme", (theme) => {
  test.each(TABLE)("contrast of $pairs.0", ({ pairs, limit, ...expected }) => {
    const measured = worst(THEMES[theme], pairs);
    expect(measured).toBeGreaterThanOrEqual(limit);
    // As in the spec: a color changes together with its table.
    expect(Math.round(measured * 10) / 10).toBe(expected[theme]);
  });

  test("sets color-scheme for scrollbars and fields", () => {
    expect(THEMES[theme]["color-scheme"]).toBe(theme);
  });
});

test("the contrast formula", () => {
  expect(contrast("#000000", "#ffffff")).toBeCloseTo(21);
  expect(contrast("#767676", "#ffffff")).toBeCloseTo(4.54, 2);
});

test("high contrast replaces every role with a system color in both themes", () => {
  // The second selector is as specific as the one of the dark theme and comes later.
  const system = css.get(":root, :root[data-theme]") ?? {};
  expect(tokens).toMatch(/@media \(forced-colors: active\) \{\s*:root,\s*:root\[data-theme\] \{/);
  const roles = Object.keys(THEMES.light);
  expect(Object.keys(THEMES.dark)).toEqual(roles);
  expect(["color-scheme", ...Object.keys(system)]).toEqual(roles);

  const known = /^(Canvas|CanvasText|ButtonBorder|Highlight|HighlightText)$/;
  expect(Object.values(system).filter((value) => !known.test(value))).toEqual([]);
  // The focus ring, the borders of fields and all texts differ from every background.
  for (const { pairs } of TABLE) {
    for (const [a, b] of pairs) {
      expect(system[a], `${a} on ${b}`).not.toBe(system[b]);
    }
  }
});

test("Tailwind has the roles and none of its own colors", () => {
  const theme = blocks(index).get("@theme inline") ?? {};
  const colors = Object.entries(theme).filter(([name]) => name.startsWith("color-"));
  const roles = Object.keys(THEMES.light).filter((name) => name !== "color-scheme");
  expect(colors).toEqual([
    ["color-*", "initial"],
    ...roles.map((role) => [`color-${role}`, `var(--${role})`]),
  ]);
});

test("reduced motion stops animations and transitions, the focus is always outlined", () => {
  expect(index).toMatch(
    /@media \(prefers-reduced-motion: reduce\) \{\s*\*,\s*::before,\s*::after \{\s*animation: none !important;\s*transition: none !important;/,
  );
  expect(index).toMatch(/:focus-visible \{\s*outline: 2px solid var\(--accent\);/);
});

test("only tokens.css has color values", () => {
  const sources = import.meta.glob<string>(["../**/*.{ts,tsx,css}", "!../**/*.test.{ts,tsx}"], {
    eager: true,
    query: "?raw",
    import: "default",
  });
  const color = /#[0-9a-f]{3,8}\b|\b(rgb|hsl|hwb|lab|lch|oklab|oklch|color)a?\(/gi;
  const found = Object.entries(sources).filter(([, code]) => code.match(color));
  expect(Object.keys(sources).length).toBeGreaterThan(10);
  expect(found.map(([path]) => path)).toEqual(["./tokens.css"]);
});
