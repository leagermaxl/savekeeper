import type { ComponentType } from "react";

import type { Screen } from "../store/app";
import { About } from "./About";
import { Placeholder } from "./Placeholder";
import { ScanProgress } from "./ScanProgress";
import { Welcome } from "./Welcome";

/** What each state of `store/app.ts` shows. */
export const SCREENS: Record<Screen, ComponentType> = {
  welcome: Welcome,
  scanning: ScanProgress,
  results: () => <Placeholder titleKey="screen.results.title" />,
  "backup-setup": () => <Placeholder titleKey="screen.backup.title" />,
  "backup-progress": () => <Placeholder titleKey="screen.backup.title" />,
  summary: () => <Placeholder titleKey="screen.summary.title" />,
  settings: () => <Placeholder titleKey="screen.settings.title" back />,
  journal: () => <Placeholder titleKey="screen.journal.title" back />,
  about: About,
  restore: () => <Placeholder titleKey="screen.restore.title" />,
};
