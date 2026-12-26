import { mockIPC } from "@tauri-apps/api/mocks";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test } from "vitest";

import { App } from "./App";
import type { AppInfoDto, CmdError } from "./bindings";
import { applyLanguage } from "./i18n";
import { SCREENS } from "./screens";
import { useAppStore, type Screen } from "./store/app";

const answer: AppInfoDto = {
  info: {
    version: "0.1.0+g1a2b3c4d.dirty",
    git_hash: "1a2b3c4d",
    build_date: "2026-12-26",
    data_dir: "X:\\tools\\savekeeper-data",
    portable: true,
  },
  links: {},
};

const heading = () => screen.getByRole("heading", { level: 1 });
const press = (name: string) => {
  fireEvent.click(screen.getByRole("button", { name }));
};

beforeEach(() => {
  applyLanguage("en");
  useAppStore.setState(useAppStore.getInitialState(), true);
  mockIPC(() => answer);
});

test("every screen takes the focus to its title", () => {
  render(<App />);
  for (const name of Object.keys(SCREENS) as Screen[]) {
    act(() => {
      useAppStore.getState().go(name);
    });
    expect(document.activeElement, name).toBe(heading());
    expect(heading().tabIndex).toBe(-1);
    expect(heading().textContent).not.toMatch(/^$|^screen\./);
    expect(screen.queryByRole("button", { name: "Back" }) !== null, name).toBe(
      ["settings", "journal", "about"].includes(name),
    );
  }
});

test("«Back» and Esc return from Settings, the focus goes along", () => {
  render(<App />);
  expect(document.activeElement).toBe(heading());
  press("Settings");
  expect(heading().textContent).toBe("Settings");
  press("Back");
  expect(heading().textContent).toBe("Find what matters before reinstalling Windows");
  expect(document.activeElement).toBe(heading());

  press("Settings");
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
  expect(useAppStore.getState().screen).toBe("welcome");
  // Esc does nothing on a screen without «Back».
  fireEvent.keyDown(document.body, { key: "Escape" });
  expect(useAppStore.getState().screen).toBe("welcome");
});

test("Esc that a field or a dialog has used does not close the screen", () => {
  render(<App />);
  press("Settings");
  const title = heading();
  title.addEventListener("keydown", (event) => {
    event.preventDefault();
  });
  fireEvent.keyDown(title, { key: "Escape" });
  fireEvent.keyDown(document.body, { key: "Escape", isComposing: true });
  expect(useAppStore.getState().screen).toBe("settings");
});

test("the top bar is the last in the Tab order", () => {
  render(<App />);
  const main = screen.getByRole("main");
  const bar = screen.getByRole("banner");
  expect(main.compareDocumentPosition(bar)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
  expect(bar.className).toContain("order-first");
});

test("the language changes at once, without a restart", () => {
  render(<App />);
  act(() => {
    applyLanguage("ru");
  });
  expect(heading().textContent).toBe("Найдём важное перед переустановкой Windows");
  expect(screen.getByRole("button", { name: "О программе" }).textContent).toBe("?");
});

test("About shows the version from app_info", async () => {
  render(<App />);
  press("About");
  expect(await screen.findByText("SaveKeeper 0.1.0")).toBeDefined();
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a failed command is shown as text", async () => {
  const failure: CmdError = {
    code: "no_data_dir",
    message_key: "error.no_data_dir",
    args: {},
    journal_id: null,
  };
  mockIPC(() => {
    // The backend rejects with this object, not with an Error.
    // eslint-disable-next-line @typescript-eslint/only-throw-error
    throw failure;
  });
  render(<App />);
  press("About");
  expect((await screen.findByRole("alert")).textContent).toMatch(/^There is no folder/);
});
