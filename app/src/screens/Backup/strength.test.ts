import { expect, test } from "vitest";

import { lengthOf, strength } from "./strength";

test.each([
  ["", 1],
  ["Aa1!x", 1],
  ["12345678901234567890", 1],
  ["aaaaaaaaaaaaaaaaaaaa", 1],
  ["Password123", 1],
  ["qwertyqwerty", 1],
  ["kvmzrtpw", 1],
  ["kvm7rtpwx", 2],
  ["Kv7rTpw9xQz", 3],
  ["лось гуляет по крыше ночью", 4],
])("%s: %d", (password, level) => {
  expect(strength(password)).toBe(level);
});

test("characters are counted as in Rust", () => {
  expect(lengthOf("🔑🔑🔑🔑🔑🔑🔑")).toBe(7);
});
