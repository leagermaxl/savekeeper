import type { CmdError } from "../bindings";

/**
 * Whether a command itself failed: every command rejects with a `CmdError`. Tauri also rejects
 * on its own, with plain text, e.g. when a command is not allowed.
 */
export function isCmdError(error: unknown): error is CmdError {
  return typeof error === "object" && error !== null && "code" in error && "message_key" in error;
}
