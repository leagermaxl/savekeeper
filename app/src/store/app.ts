import { create } from "zustand";

import type { JobKind, SettingsTab } from "../bindings";

export type Screen =
  | "welcome"
  | "scanning"
  | "results"
  | "backup-setup"
  | "backup-progress"
  | "summary"
  | "settings"
  | "journal"
  | "about"
  | "restore";

export interface ActiveJob {
  id: string;
  kind: JobKind;
}

/** Which screen is open and how to leave it (SPEC-11 §4.6). */
export interface AppStore {
  screen: Screen;
  /** Path of «Back» for the screens that have it: Settings, Journal and About. */
  back: Screen[];
  /** Tab of the open Settings. */
  settingsTab: SettingsTab;
  /** Record the Journal is to show, until it does; `backup` is the first one of a backup. */
  journalRecord: string | undefined;
  activeJob: ActiveJob | undefined;

  go: (screen: Screen) => void;
  openSettings: (tab?: SettingsTab) => void;
  openJournal: (recordId?: string) => void;
  goBack: () => void;
  /** `from` is over and `to` comes instead of it, on the way back too. */
  replace: (from: Screen, to: Screen) => void;
}

type Place = Pick<AppStore, "screen" | "back">;

export const useAppStore = create<AppStore>()((set) => ({
  screen: "welcome",
  back: [],
  settingsTab: "general",
  journalRecord: undefined,
  activeJob: undefined,

  go: (screen) => {
    if (screen === "settings") {
      set((state) => openSettings(state, "general"));
    } else if (screen === "journal") {
      set((state) => openJournal(state, undefined));
    } else if (screen === "about") {
      set((state) => (isBusy(state) ? {} : openOver(state, "about")));
    } else {
      set({ screen, back: [] });
    }
  },
  openSettings: (tab = "general") => {
    set((state) => openSettings(state, tab));
  },
  openJournal: (recordId) => {
    set((state) => openJournal(state, recordId));
  },
  goBack: () => {
    set(({ back }) => {
      const screen = back.at(-1);
      return screen === undefined ? {} : { screen, back: back.slice(0, -1) };
    });
  },
  replace: (from, to) => {
    set(({ screen, back }) => ({
      screen: screen === from ? to : screen,
      back: back.map((it) => (it === from ? to : it)),
    }));
  },
}));

function openSettings(state: AppStore, settingsTab: SettingsTab): Partial<AppStore> {
  return isBusy(state) ? {} : { ...openOver(state, "settings"), settingsTab };
}

function openJournal(state: AppStore, journalRecord: string | undefined): Partial<AppStore> {
  return { ...openOver(state, "journal"), journalRecord };
}

const BUSY: JobKind[] = ["scan", "backup", "restore_open", "restore_programs"];

/**
 * Settings and About cannot be opened during a scan or a backup (SPEC-11 §4.16, §4.19), and not
 * during the jobs of a restore either (SPEC-13 §4.7).
 */
export function isBusy({ activeJob }: Pick<AppStore, "activeJob">): boolean {
  return activeJob !== undefined && BUSY.includes(activeJob.kind);
}

/** Opens `screen` so that «Back» returns here; a screen is never on the path twice. */
function openOver({ screen: from, back }: AppStore, screen: Screen): Place {
  if (from === screen) {
    return { screen, back };
  }
  const known = back.indexOf(screen);
  return { screen, back: known === -1 ? [...back, from] : back.slice(0, known) };
}
