import { expect, test } from "vitest";

import { isThisComputer } from "./llm-target";

test.each([
  ["http://127.0.0.1:11434", true],
  ["http://127.8.0.1/ollama", true],
  ["  HTTP://LocalHost:1234 ", true],
  ["https://[::1]:1234", true],
  ["http://127.1", true],
  ["http://192.168.0.5:11434", false],
  ["http://127.0.0.1.example.com", false],
  ["http://localhost.example.com", false],
  ["http://127.0.0.1@example.com", false],
  ["http://[::2]", false],
  ["ftp://127.0.0.1", false],
  ["127.0.0.1:11434", false],
  ["", false],
])("%s is this computer: %s", (endpoint, expected) => {
  expect(isThisComputer(endpoint)).toBe(expected);
});
