import { mockIPC } from "@tauri-apps/api/mocks";
import { render, screen } from "@testing-library/react";
import { expect, test } from "vitest";

import { App } from "./App";
import type { AppInfoDto, CmdError } from "./bindings";

const answer: AppInfoDto = {
  info: {
    version: "0.1.0+g1a2b3c4d.dirty",
    git_hash: "1a2b3c4d",
    build_date: "2026-12-26",
    data_dir: "X:\\tools\\savekeeper-data",
    portable: true,
  },
  links: {},
};

test("shows the version from app_info", async () => {
  const commands: string[] = [];
  mockIPC((command) => {
    commands.push(command);
    return answer;
  });
  render(<App />);
  expect(await screen.findByRole("heading", { name: "SaveKeeper 0.1.0" })).toBeDefined();
  expect(commands).toEqual(["app_info"]);
  expect(screen.queryByRole("alert")).toBeNull();
});

test("shows the code of a failed command", async () => {
  const failure: CmdError = {
    code: "no_data_dir",
    message_key: "error.no_data_dir",
    args: {},
    journal_id: null,
  };
  mockIPC(() => {
    // The backend rejects with this object, not with an Error.
    // eslint-disable-next-line @typescript-eslint/only-throw-error
    throw failure;
  });
  render(<App />);
  expect((await screen.findByRole("alert")).textContent).toBe("no_data_dir");
});

test("shows a refusal of Tauri itself", async () => {
  mockIPC(() => {
    // eslint-disable-next-line @typescript-eslint/only-throw-error
    throw "app_info not allowed";
  });
  render(<App />);
  expect((await screen.findByRole("alert")).textContent).toBe("app_info not allowed");
});
