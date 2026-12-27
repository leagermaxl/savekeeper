import type { ComponentType } from "react";

import type { Screen } from "../store/app";
import { About } from "./About";
import { BackupSetup } from "./Backup";
import { BackupProgress } from "./BackupProgress";
import { Journal } from "./Journal";
import { Placeholder } from "./Placeholder";
import { ScanProgress } from "./ScanProgress";
import { Settings } from "./Settings";
import { Summary } from "./Summary";
import { Welcome } from "./Welcome";

/** What each state of `store/app.ts` shows. */
export const SCREENS: Record<Screen, ComponentType> = {
  welcome: Welcome,
  scanning: ScanProgress,
  results: () => <Placeholder titleKey="screen.results.title" />,
  "backup-setup": BackupSetup,
  "backup-progress": BackupProgress,
  summary: Summary,
  settings: Settings,
  journal: Journal,
  about: About,
  restore: () => <Placeholder titleKey="screen.restore.title" />,
};
