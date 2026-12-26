import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { flushSync } from "react-dom";

import { App } from "./App";
import { applyLanguage } from "./i18n";
import { applyTheme } from "./lib/theme";
import { showAfterPaint } from "./lib/window";
import "./styles/index.css";

// The browser menu (Back, Refresh, Print) has no place in a desktop app (SPEC-11 §4.8).
if (import.meta.env.PROD) {
  document.addEventListener("contextmenu", (event) => {
    event.preventDefault();
  });
}

// The defaults of `config.ui`: nothing reads the saved values yet (T-11-14 does, before the
// first render: the window is still hidden here).
applyLanguage("auto");
applyTheme("system");

const container = document.getElementById("root");
if (!container) {
  throw new Error("index.html has no #root");
}
const root = createRoot(container);
flushSync(() => {
  root.render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
});
showAfterPaint();
