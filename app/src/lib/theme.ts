import type { Theme } from "../bindings";

let stopFollowing = () => {
  // Nothing is followed yet.
};

/**
 * Applies `config.ui.theme`: sets `data-theme`, which selects the colors in `tokens.css`.
 * With `system` the page follows Windows until the next call (SPEC-11 FR-11-13).
 */
export function applyTheme(theme: Theme): void {
  stopFollowing();
  const dark = window.matchMedia("(prefers-color-scheme: dark)");
  const update = () => {
    const system = dark.matches ? "dark" : "light";
    document.documentElement.dataset["theme"] = theme === "system" ? system : theme;
  };
  update();
  dark.addEventListener("change", update);
  stopFollowing = () => {
    dark.removeEventListener("change", update);
  };
}
