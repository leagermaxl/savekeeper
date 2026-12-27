import type { BackupFormat } from "../../bindings";
import type { Confirmed } from "./Notes";
import type { Target } from "./places";

/** What the user has changed in the settings of a backup. Never the password. */
export interface SetupChoice {
  target: Target | undefined;
  /** The folder in the list of places. */
  folder: string | undefined;
  format: BackupFormat | undefined;
  encrypt: boolean | undefined;
  name: string;
  confirmed: Confirmed;
}

export const DEFAULT_SETUP: SetupChoice = {
  target: undefined,
  folder: undefined,
  format: undefined,
  encrypt: undefined,
  name: "",
  confirmed: {},
};
