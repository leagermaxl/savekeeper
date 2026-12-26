import { mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import i18n, { applyLanguage } from "../i18n";
import { cmdError, config } from "../test-backend";
import { applySavedLook } from "./saved-look";

const look = () => [i18n.language, document.documentElement.dataset["theme"]];

beforeEach(() => {
  vi.stubGlobal("matchMedia", () => Object.assign(new EventTarget(), { matches: false }));
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  applyLanguage("en");
});

test("the page starts with the saved language and theme", async () => {
  mockIPC(() => ({ ...config(), ui: { language: "ru", theme: "dark" } }));
  await applySavedLook();
  expect(look()).toEqual(["ru", "dark"]);
});

test("without an answer it looks like Windows", async () => {
  const log = vi.spyOn(console, "error").mockReturnValue();
  mockIPC(() => Promise.reject(cmdError("scan_internal") as unknown as Error));
  applyLanguage("ru");
  await applySavedLook();
  expect(look()).toEqual(["en", "light"]);
  expect(log).toHaveBeenCalledOnce();
});
