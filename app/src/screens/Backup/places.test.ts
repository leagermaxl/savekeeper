import { expect, test } from "vitest";

import { drive } from "../../test-backend";
import { places, targetOf } from "./places";

test("external, others, the disk of Windows, Windows; no CD", () => {
  const list = places(
    [
      drive("C", { disk_numbers: [0] }),
      drive("D", { disk_numbers: [0] }),
      drive("F", { disk_numbers: [2] }),
      drive("G", { kind: "cd_rom" }),
      drive("H", { kind: "removable" }),
      drive("E", { bus: "usb", disk_numbers: [1] }),
      drive("Z", { kind: "network" }),
    ],
    "C",
  );
  expect(list.map((it) => it.drive.letter).join("")).toBe("EHFZDC");
  expect(list.map((it) => it.onSystem).filter(Boolean)).toEqual(["disk", "drive"]);
});

test("drives whose disks are not known are not on the one of Windows", () => {
  expect(places([drive("C"), drive("D")], "C")[0]?.onSystem).toBeUndefined();
  expect(places([drive("C")], null)[0]?.onSystem).toBeUndefined();
});

test("a picked root is the drive", () => {
  const list = places([drive("E")], "C");
  expect(targetOf("e:\\", list)).toMatchObject({ kind: "drive", letter: "E" });
  expect(targetOf("E:\\x", list)).toEqual({ kind: "folder", path: "E:\\x" });
});
