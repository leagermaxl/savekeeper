import type { Row } from "./FolderList";

/**
 * A folder in one spelling: case, the kind and number of separators, the last one and the prefix
 * `\\?\` do not matter, as in `sk_core::path::eq_ci`.
 */
function folderKey(path: string): string {
  const plain = path.replace(/^\\\\\?\\(UNC\\)?/i, (_, network?: string) => (network ? "\\\\" : ""));
  const parts = plain.split(/[\\/]+/).filter((part) => part !== "" && part !== ".");
  return ((/^[\\/]{2}/.test(plain) ? "\\\\" : "") + parts.join("\\")).toLowerCase();
}

/**
 * The folder a pattern names if it names just one, as `sk_scan::folder_of_exclude_glob`: `[[]`
 * is the character `[`, everything else with a meaning of its own makes it a pattern.
 */
function folderOfPattern(pattern: string): string | null {
  const literal = /\[([^!^\\/])\]/g;
  if (!/[\\/]/.test(pattern) || /[*?{}[]/.test(pattern.replace(literal, ""))) {
    return null;
  }
  return pattern.replace(literal, "$1");
}

/**
 * Whether Rust takes the new line for this one and does not add it again. In patterns `/` and `\`
 * are the same only if they name a folder.
 */
export function isListed(row: Row, line: string, isPattern: boolean): boolean {
  const text = line.trim();
  if (isPattern && row.value.trim().toLowerCase() === text.toLowerCase()) {
    return true;
  }
  const folder = isPattern ? folderOfPattern(text) : line;
  return folder !== null && row.folder !== null && folderKey(row.folder) === folderKey(folder);
}
