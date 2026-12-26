import type { CmdError } from "../bindings";
import i18n from "../i18n";

/**
 * Whether a command itself failed: every command rejects with a `CmdError`. Tauri also rejects
 * on its own, with plain text, e.g. when a command is not allowed.
 */
export function isCmdError(error: unknown): error is CmdError {
  return typeof error === "object" && error !== null && "code" in error && "message_key" in error;
}

/** Text of a rejected command for the user; the code if there is no text for it. */
export function errorText(error: unknown): string {
  return isCmdError(error)
    ? i18n.t(error.message_key, { ...error.args, defaultValue: error.code })
    : String(error);
}
