import { beforeEach, expect, test } from "vitest";

import type { RestoreFindingDto, RestoreStatusDto } from "../../bindings";
import i18n, { applyLanguage } from "../../i18n";
import { actions, finding } from "../../screens/Restore/test-helpers";
import { rowText } from "./row-text";

beforeEach(() => {
  applyLanguage("ru");
});

const blocked = (reason: "protected_location" | "foreign_hive" | "invalid_path") => ({
  status: { kind: "blocked", reason } as const,
  restorable: false,
});
const nowhere = (reason: Extract<RestoreStatusDto, { kind: "unresolved" }>["reason"]) => ({
  status: { kind: "unresolved", reason } as const,
  restorable: false,
});

test.each<[string, Partial<RestoreFindingDto>]>([
  ["Сюда восстанавливать нельзя", blocked("protected_location")],
  ["Настройки другого пользователя, пропускаются", blocked("foreign_hive")],
  [
    "Сюда не получится восстановить: путь слишком длинный или папку нельзя проверить",
    blocked("invalid_path"),
  ],
  ["Steam — не установлена", nowhere({ kind: "program_missing", app: "Steam" })],
  ["Прежней папки нет", nowhere({ kind: "drive_missing", letter: "D" })],
  ["Прежней папки нет", nowhere({ kind: "one_drive_missing" })],
  ["Прежней папки нет", nowhere({ kind: "unknown_place" })],
  [
    "Повреждено в бэкапе: 2, остальное вернётся",
    { status: { kind: "corrupted" }, actions: actions({ failed: 2, create: 1 }) },
  ],
  ["Повреждено в бэкапе", { status: { kind: "corrupted" }, restorable: false }],
  ["Уже на месте", { actions: actions({ identical: 3 }) }],
  ["Уже есть: 3, останутся", { conflicts: 3, actions: actions({ skip: 3, create: 1 }) }],
  [
    "Заменить: 3",
    { strategy: "overwrite", conflicts: 3, actions: actions({ overwrite: 3, create: 1 }) },
  ],
  [
    "Заменить: 1",
    { strategy: "newer_wins", conflicts: 3, actions: actions({ overwrite: 1, skip: 2 }) },
  ],
  ["Уже есть: 3, останутся", { strategy: "newer_wins", conflicts: 3, actions: actions({ skip: 3 }) }],
  ["Сохранить рядом: 2", { strategy: "rename", conflicts: 2, actions: actions({ rename: 2 }) }],
  ["Создать: 4", {}],
  ["Создать: 4 · Сохранено не всё", { saved: "partial" }],
  ["В бэкапе нет файлов", { restorable: false, actions: actions({}) }],
  ["Не сохранено в бэкапе", { restorable: false, is_registry: true, actions: actions({}) }],
  [
    "Прежние значения заменятся, старые сохранятся",
    { registry: { key: "HKCU\\Software\\X", exists: true }, actions: actions({}) },
  ],
  [
    "Добавятся в реестр",
    { registry: { key: "HKCU\\Software\\X", exists: false }, actions: actions({}) },
  ],
])("%s", (text, more) => {
  expect(rowText(i18n.t, finding("a", more))).toBe(text);
});
