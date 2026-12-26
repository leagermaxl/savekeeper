import { beforeEach, describe, expect, test } from "vitest";

import { useAppStore, type ActiveJob, type Screen } from "./app";

const store = useAppStore;
const { go, goBack, openJournal, openSettings } = store.getState();

/** The open screen and the path back from it. */
const place = () => {
  const { screen, back } = store.getState();
  return [...back, screen].join(" > ");
};

const job = (kind: ActiveJob["kind"]): ActiveJob => ({ id: "1", kind });

beforeEach(() => {
  store.setState(store.getInitialState(), true);
});

test("the program starts with Welcome, there is nothing to go back to", () => {
  expect(place()).toBe("welcome");
  goBack();
  expect(place()).toBe("welcome");
});

test.each<Screen>([
  "welcome",
  "scanning",
  "results",
  "backup-setup",
  "backup-progress",
  "summary",
  "restore",
])("%s has no way back", (screen) => {
  openJournal();
  go(screen);
  expect(place()).toBe(screen);
  goBack();
  expect(place()).toBe(screen);
});

describe("Settings, Journal and About", () => {
  test.each<Screen>(["settings", "journal", "about"])("«Back» of %s returns", (screen) => {
    go("results");
    go(screen);
    expect(place()).toBe(`results > ${screen}`);
    goBack();
    expect(place()).toBe("results");
  });

  test("the way back is a path", () => {
    go("results");
    openJournal();
    openSettings("ai");
    expect(place()).toBe("results > journal > settings");
    goBack();
    expect(place()).toBe("results > journal");
    goBack();
    expect(place()).toBe("results");
  });

  test("a screen that is already on the path cuts it", () => {
    go("results");
    openJournal();
    openSettings();
    openJournal();
    expect(place()).toBe("results > journal");

    go("welcome");
    go("about");
    openSettings();
    go("about");
    expect(place()).toBe("welcome > about");
    openSettings();
    openJournal();
    go("about");
    expect(place()).toBe("welcome > about");
  });

  test("opening the open screen changes no path", () => {
    openSettings("ai");
    openSettings("data");
    expect(place()).toBe("welcome > settings");
    expect(store.getState().settingsTab).toBe("data");
  });
});

test("a screen that is over is replaced, on the way back too", () => {
  const { replace } = store.getState();
  go("scanning");
  replace("scanning", "results");
  expect(place()).toBe("results");

  go("scanning");
  openJournal();
  replace("scanning", "results");
  expect(place()).toBe("results > journal");
  replace("scanning", "welcome");
  expect(place()).toBe("results > journal");
});

test("Settings open at the asked tab and never remember the last one", () => {
  openSettings("ai");
  expect(store.getState().settingsTab).toBe("ai");
  openJournal();
  goBack();
  expect(store.getState().settingsTab).toBe("ai");
  goBack();
  openSettings();
  expect(store.getState().settingsTab).toBe("general");
  openSettings("ai");
  go("settings");
  expect(store.getState().settingsTab).toBe("general");
});

test("the Journal opens at the asked record or at the start", () => {
  openJournal("action:17");
  expect(store.getState().journalRecord).toBe("action:17");
  go("journal");
  expect(store.getState().journalRecord).toBeUndefined();
});

describe("while a job is running", () => {
  test.each(["scan", "backup"] as const)("%s: no Settings and no About", (kind) => {
    go("scanning");
    store.setState({ activeJob: job(kind) });
    const before = store.getState();
    openSettings("ai");
    go("settings");
    go("about");
    expect(store.getState()).toEqual(before);

    openJournal();
    expect(place()).toBe("scanning > journal");
    openSettings();
    go("about");
    expect(place()).toBe("scanning > journal");

    store.setState({ activeJob: undefined });
    openSettings();
    expect(place()).toBe("scanning > journal > settings");
  });

  test.each(["add_folder", "manifest"] as const)("%s closes nothing", (kind) => {
    store.setState({ activeJob: job(kind) });
    openSettings();
    go("about");
    expect(place()).toBe("welcome > settings > about");
  });
});
