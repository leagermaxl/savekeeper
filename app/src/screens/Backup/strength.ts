/** Shortest password of a backup, `MIN_PASSPHRASE_CHARS` of `sk-backup`. */
export const MIN_PASSWORD = 8;

/** From weak to very strong. */
export type Strength = 1 | 2 | 3 | 4;

/** Bits from which a password gets the next level. */
const LEVELS = [40, 60, 80];

/** What people begin with, in both layouts. */
const COMMON = /passw(or|0r)d|qwerty|asdfgh|zxcvbn|letmein|admin|savekeeper|пароль|йцукен/g;

/** Characters as Rust counts them. */
export function lengthOf(password: string): number {
  return Array.from(password).length;
}

/**
 * A rough guess of how hard a password is to find: its length and the kinds of characters.
 * Repeats, rows like `1234` and common words hardly count.
 */
export function strength(password: string): Strength {
  if (lengthOf(password) < MIN_PASSWORD) {
    return 1;
  }
  const kinds: [RegExp, number][] = [
    [/[a-z]/, 26],
    [/[A-Z]/, 26],
    [/[0-9]/, 10],
    [/[ -/:-@[-`{-~]/, 33],
    [/[^ -~]/, 33],
  ];
  const pool = kinds.reduce((sum, [kind, size]) => sum + (kind.test(password) ? size : 0), 0);
  const codes = Array.from(
    password.toLowerCase().replace(COMMON, "*"),
    (it) => it.codePointAt(0) ?? 0,
  );
  const steps = codes.map((code, index) => code - (codes[index - 1] ?? Infinity));
  const counted = steps.filter(
    // The step is small and the same as before: `aaa`, `123`, `cba`.
    (step, index) => Math.abs(step) > 1 || step !== steps[index - 1],
  ).length;
  // Three words over and over are not longer than three words.
  const bits = Math.min(counted, new Set(codes).size * 2) * Math.log2(pool);
  return (1 + LEVELS.filter((level) => bits >= level).length) as Strength;
}
