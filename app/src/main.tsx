import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { flushSync } from "react-dom";

import { App } from "./App";
import "./i18n";
import { applySavedLook } from "./lib/saved-look";
import { showAfterPaint } from "./lib/window";
import "./styles/index.css";

// The browser menu (Back, Refresh, Print) has no place in a desktop app (SPEC-11 §4.8).
if (import.meta.env.PROD) {
  document.addEventListener("contextmenu", (event) => {
    event.preventDefault();
  });
}

const container = document.getElementById("root");
if (!container) {
  throw new Error("index.html has no #root");
}
const root = createRoot(container);
void applySavedLook().then(() => {
  flushSync(() => {
    root.render(
      <StrictMode>
        <App />
      </StrictMode>,
    );
  });
  showAfterPaint();
});
