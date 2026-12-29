# SPEC-01: Архитектура

| Поле | Значение |
|---|---|
| ID | SPEC-01 |
| Статус | in-progress |
| Фаза | P0 |
| Крейт(ы) | все, в первую очередь `sk-core`, `sk-engine`, `sk-cli` |
| Зависит от | SPEC-00, SPEC-02 |
| Используется в | все спеки |
| Последнее изменение | 2026-12-29 (§4.9: `restore --verify` с повреждёнными файлами, которые не восстанавливает ни один шаг, — код `3`); 2026-12-29 (§4.2: ребро `sk-engine → sk-restore`; §4.4: `RestoreJob`; §4.5: `Event::RestorePhaseStarted`; §4.9: команда `restore`; §4.10 — SPEC-13 T-13-08); 2026-12-29 (§4.5: `Event::ProgramInstall`, `InstallStage` — SPEC-13 T-13-07); 2026-12-29 (§4.8.1: `window-state.json` — SPEC-11 T-11-12); 2026-12-27 (§4.4: `save_changed_scan` — SPEC-11 T-11-08); 2026-12-27 (§4.2: `win::window_icon` — SPEC-14 T-14-14); 2026-12-27 (§4.8.3: `log_panics` — SPEC-14 T-14-15); 2026-12-27 (§4.2: `sk-restore` без `winreg` — SPEC-13 T-13-06; dev `sk-testkit`, `sk-scan` — T-13-05; `uuid` — T-13-04); 2026-12-26 (§4.2: `specta` в `sk-llm` — SPEC-11 T-11-06); 2026-12-26 (§4.2: `win::dialog`; §4.8.3: лог окна — SPEC-14 T-14-03); 2026-12-26 (§4.2: `tauri-winres` и `time` в build-скрипте `sk-cli` — SPEC-14 T-14-02); 2026-12-26 (§4.8.1: папка `webview/` — SPEC-14 T-14-01); 2026-12-26 (FR-01-05, §4.8.1, §4.8.2: `DataDir::locate` получает `temp_dir`, `DataDir::is_inside_zip` — SPEC-14 T-14-06); 2026-12-26 (§4.2: `blake3`, dev `time` `macros` в sk-restore — SPEC-13 T-13-03); 2026-12-26 (§4.2: `time` в sk-restore — обычная зависимость — SPEC-13 T-13-11); 2026-12-26 (§4.4: `read_scan`, `read_selection`, `save_selection` — SPEC-11 T-11-04); 2026-12-26 (§4.4: уточнения запрета сна на время скана — T-01-11); 2026-12-26 (§4.2: зависимости `sk-restore` — T-13-01); 2026-12-26 (§4.9: `--roots` дополняет `scan.extra_roots`, пути абсолютные — SPEC-07 T-07-15); 2026-12-25 (§4.8.2: сообщение о битом файле без `.bak` — T-01-09); 2026-12-25 (§4.2: `thiserror` в sk-scan — SPEC-03 T-03-11); 2026-12-25 (§4.2: dev `wiremock` в sk-engine — SPEC-08 T-08-17); 2026-12-25 (§4.4: запрет сна на время скана, новая T-01-11 — SPEC-11 §4.18); 2026-12-25 (§4.4: `sk_engine::journal`, новая T-01-10 — SPEC-11 §4.17); 2026-12-25 (§4.4, §4.8.1: `issues` в сохранённом отчёте, отчёты «из будущего», недописанный `.tmp`); 2026-12-25 (§4.4, §4.8.1: очистка — 10 отчётов на владельца, что не удаляется — SPEC-02 T-02-14); 2026-12-25 (§4.8.2: битый файл, который не удалось переименовать, не перезаписывается, новая T-01-09; `change_setting` вместо `set_config` — SPEC-11 §4.16); 2026-12-25 (§4.4: детали `evaluate_single`; `insert_user_finding` — метод `ScanPipeline` — SPEC-09 T-09-11); 2026-12-25 (§4.4: паника `CloudConfirmation` — отказ, `count` в `llm.cloud_declined`, `with_preview` — SPEC-08 T-08-16); 2026-12-25 (§4.5: `BackupPhaseStarted` сбрасывает интервал `BackupProgress`; §4.9: Ctrl+C после `Finish` — SPEC-10 T-10-15); 2026-12-25 (§4.3: `CollectContext.scope`, `ScanScope`; §4.4: `ScanOptions.drives` — SPEC-07 T-07-15; §4.4, §4.8.1: `ScanSummary`, `list_scans`, очистка отчётов — SPEC-02 T-02-14); 2026-12-25 (§4.5: `BackupPhaseStarted`, `BackupPhase`; §4.2: `win::power` в sk-core — SPEC-10 T-10-15, SPEC-02 T-02-13); 2026-12-25 (§4.4: `evaluate_single` возвращает всю папку, новая `insert_user_finding` — SPEC-09 T-09-11, SPEC-11 §4.13); 2026-12-25 (§4.2: зависимости sk-engine и sk-cli, `win::hidden_input` в sk-core; §4.4: `BackupJob::new`; §4.9: правила команды `backup` — SPEC-10 T-10-14); 2026-12-25 (§4.4: `CloudConfirmation`, `with_cloud_confirmation`, `evaluate_single` без вопроса — SPEC-08 T-08-16); 2026-12-25 (§4.2: `askama`, dev `html5ever`, `markup5ever_rcdom` в sk-backup — SPEC-10 T-10-13); 2026-12-25 (§4.2: `age` без фич по умолчанию в sk-backup — SPEC-10 T-10-12); 2026-12-24 (§4.2: `uuid` `v4` в sk-backup; §4.8.3: `logging::LineRedactor` — SPEC-10 T-10-10); 2026-12-24 (§4.2: `win::elevation` и фичи `tokio` в sk-core — SPEC-14 T-14-05); 2026-12-24 (§4.2: `async-trait`, dev `sk-testkit`, `tokio` `macros`/`rt` в sk-backup — SPEC-10 T-10-08); 2026-12-24 (§4.2: `globset`, dev `tokio` в sk-backup — SPEC-10 T-10-07); 2026-12-24 (§4.2: `win::restart_manager` в sk-core — SPEC-10 T-10-06; §4.9: скрытый режим `--elevated-helper` — SPEC-14 T-14-05); 2026-11-21 (§4.2: фичи `zip`, `time` `local-offset` в sk-backup — SPEC-10 T-10-04); 2026-11-21 (§4.2: `thiserror`, dev `tempfile` в sk-backup — SPEC-10 T-10-03); 2026-11-21 (§4.2: зависимости sk-backup — SPEC-10 T-10-01); 2026-10-31 (§4.2: зависимости sk-score — SPEC-09 T-09-04, T-09-05, T-09-09); 2026-10-31 (§4.4 `Done`: порядок находок и `totals` — из фазы `Score`, SPEC-09 T-09-08); 2026-10-18 (§4.4: фаза `Classify`, `with_classifier`; §4.2: sk-engine → sk-llm — SPEC-08 T-08-12); 2026-10-18 (§4.2: зависимости sk-llm — SPEC-08 T-08-01, T-08-03..06, T-08-09, T-08-10, T-08-13); 2026-10-17 (§4.2: dev `criterion` в sk-heuristics — SPEC-07 T-07-12); 2026-10-17 (§4.2: `serde_json` в sk-heuristics — SPEC-07 T-07-10); 2026-10-17 (§4.2: sk-heuristics — фичи `gix` `sha1`/`status`, dev `tempfile` — SPEC-07 T-07-09); 2026-10-10 (§4.3: `CollectOutput.unknown_summaries`; §4.4: перенос в `ScanReport::unknown_summaries`; §4.2: `sk-scan` — обычная зависимость sk-heuristics, dev `sk-testkit` — SPEC-07 T-07-05); 2026-10-10 (§4.2: `time` в sk-heuristics — обычная зависимость вместо dev, SPEC-07 T-07-04); 2026-10-10 (§4.2: dev `time` в sk-heuristics — SPEC-07 T-07-03); 2026-10-10 (§4.2: `serde`, `serde-saphyr`, `thiserror` в sk-heuristics — SPEC-07 T-07-02); 2026-10-10 (§4.4: встроенный post-коллектор `heuristics` и его замена через `with_post_collector`; §4.2: зависимости sk-heuristics — SPEC-07 T-07-01); 2026-10-10 (§4.2: `serde`, `serde-saphyr`, dev `insta` в sk-system — SPEC-06 T-06-11); 2026-10-10 (§4.2: dev `sk-testkit` в sk-system — SPEC-06 T-06-10); 2026-10-10 (§4.2: `wmi` в sk-system — SPEC-06 T-06-09); 2026-10-10 (§4.2: `winreg` удалён из sk-system — SPEC-02 T-02-11); 2026-10-10 (§4.4: `sk_system::enrich_with_registry` в фазе Environment, встроенный коллектор `system`, `with_system_registry` — SPEC-06 T-06-14; §4.2: `winreg` у sk-system удаляется в SPEC-02 T-02-11); 2026-10-10 (§4.2: `blake3`, dev `tempfile` в sk-system — SPEC-06 T-06-05); 2026-10-09 (§4.2: feature `rt` у `tokio` в sk-system — SPEC-06 T-06-04); 2026-10-04 (§4.2: `sk-core::win::process`, зависимости `Cmd` в sk-system — SPEC-06 T-06-02; §4.2: зависимости sk-system — SPEC-06 T-06-01; §4.4: предзагрузка манифеста в фазе Environment — SPEC-05 T-05-15); 2026-10-03 (§4.4: `with_data_dir`, `with_network`, встроенный коллектор games, §4.2: dev `sk-testkit` у sk-engine — SPEC-05 T-05-12; §4.2: `time`, dev `wiremock` в sk-cli; §4.9: `manifest update [--force]`, коды выхода, поле `manifest` в `env` — T-05-10; §4.2: sk-games — `async-trait`, `globset`, dev `insta`, `sk-testkit` — T-05-09; §4.2: dev `globset` в sk-games — T-05-06; §4.4: `with_games_registry`, `enrich` в фазе Environment — T-05-05; §4.2: `serde_json` в sk-games — T-05-04; §4.2: зависимости sk-games для ManifestStore — T-05-02; §4.2: dev `criterion` у sk-rules; T-02-10: общий RegistryReader и PathTemplate::specialize в sk-core; §4.2: `winreg` в sk-rules и sk-games удаляется в T-02-10; §4.4: `with_rules_registry` после T-02-10 принимает `RegistryReader`; T-05-03: detect_with_issues, SteamDetector, RegistryReader, детали Steam §4.4, ключи issue §5; T-05-01: API разбора манифеста, конкретные типы, параллельный разбор, бенч; §4.2: `time`, dev `criterion`, бюджет парсера в зависимостях `sk-games`; T-04-13: `with_rules_registry`, замена коллектора rules, загрузка правил в `Collect`; T-04-06: зависимости sk-rules, with_rules_dir; T-04-12: from_json issues/args, нормализация, claims конфига; §4.2: `regex`, `winreg` в зависимостях `sk-rules`; 2026-10-02: §4.4, §4.8.2: `scan.exclude_globs` не проверяются при загрузке; §4.9: `debug summarize`; §4.4: `max_depth` для Measure из `ScanOptions` с откатом на конфиг, `measure.panicked`; §4.4: подключение фазы `Measure`; §4.2: `sk-scan` без `jwalk`; §8: ручная проверка Ctrl+C перенесена в SPEC-04 T-04-07; §4.2: `windows` в зависимостях `sk-scan`; §4.2: `xtask` может подключать `sk-testkit` как обычную зависимость; статус done; §8: Ctrl+C принят по тесту, ручная проверка перенесена в SPEC-03 T-03-04; §4.10: API `sk-core::win::single_instance` и кто берёт блокировку; §4.4: внедрение зависимостей `ScanPipeline`, поведение `run` по фазам, сохранение отчётов, заглушка сканера; §4.7: варианты `EngineError`; §4.8.3: API `sk-core::logging`, обезличивание в писателе, имя файла лога; §4.8.2: API `Config`/`LoadedConfig`/`ConfigWarning`/`DataDir`, правила загрузки, типы значений; §4.5: `ScanPhase`, `LogLevel`, API и правила `ThrottledSink`; T-01-03: `PathSet` вынесен в T-02-02; MSRV 1.93; YAML: `serde-saphyr`; `FsScanner` и секции конфига в `sk-core`; правила графа для `sk-testkit`/`xtask` и транзитивных рёбер; зависимости T-01-03/T-01-04; уточнение T-01-01) |

## 1. Цель

Задать структуру репозитория, границы крейтов, конвейер скана (pipeline), модель
выполнения (async, прогресс, отмена), конфигурацию и расположение данных. Это «скелет»,
в который встраиваются все фичевые спеки.

## 2. Область

### 2.1 Входит
- Структура репозитория и Cargo workspace.
- Ответственность и зависимости каждого крейта.
- Трейт `Collector` и конвейер `ScanPipeline`.
- События прогресса и отмена.
- Конфиг `savekeeper.config.json` и data-dir.
- Логирование.
- CLI `sk-cli` (для разработки и отладки).

### 2.2 Не входит
- Доменные типы: SPEC-02.
- Логика конкретных коллекторов: SPEC-04..07.
- GUI: SPEC-11.

## 3. Требования

### 3.1 Функциональные
- **FR-01-01** — Ядро (всё, кроме `app/`) не зависит от Tauri и может работать из CLI.
- **FR-01-02** — Коллекторы выполняются параллельно и независимо. Падение одного не ломает скан, а превращается в `ScanIssue`.
- **FR-01-03** — Каждая фаза конвейера отправляет события прогресса через единый канал.
- **FR-01-04** — Любую операцию можно отменить через `CancellationToken`. Коллекторы проверяют токен не реже чем раз в 100 мс работы.
- **FR-01-05** — Конфиг ищется рядом с exe (портативный режим). Если папка exe недоступна для записи или программа запущена из zip (SPEC-14 §5), используется `%LOCALAPPDATA%\SaveKeeper\` с предупреждением.
- **FR-01-06** — CLI поддерживает команды `scan`, `backup`, `rules validate`, `manifest update`, `config show`.

### 3.2 Нефункциональные
- **NFR-01-01** — Холодный старт GUI до интерактивного окна ≤ 2 с.
- **NFR-01-02** — Потребление памяти при скане 1 млн файлов ≤ 500 МБ (находки и сводки, а не все файлы в памяти).
- **NFR-01-03** — Сетевые запросы делают только `sk-llm`, `sk-games` (загрузка манифеста) и `app/` (опциональная проверка обновлений, SPEC-14 FR-14-07, выключена по умолчанию).

## 4. Дизайн

### 4.1 Структура репозитория

```
savekeeper/
├── Cargo.toml                 # [workspace]
├── rust-toolchain.toml        # stable, MSRV 1.93
├── deny.toml                  # cargo-deny: лицензии, advisories
├── crates/
│   ├── sk-core/               # SPEC-02: доменные типы, PathTemplate, KnownFolders, конфиг, события, ошибки, трейт FsScanner
│   ├── sk-scan/               # SPEC-03: обход ФС, замер, FolderSummary, исключения
│   ├── sk-rules/              # SPEC-04: движок правил + встроенные правила
│   ├── sk-games/              # SPEC-05: Ludusavi-манифест, лаунчеры
│   ├── sk-system/             # SPEC-06: системные экспорты
│   ├── sk-heuristics/         # SPEC-07: эвристики
│   ├── sk-llm/                # SPEC-08: классификатор
│   ├── sk-score/              # SPEC-09: оценка, слияние, выбор по умолчанию
│   ├── sk-backup/             # SPEC-10: запись бэкапа
│   ├── sk-restore/            # SPEC-13 (P4)
│   ├── sk-engine/             # этот документ §4.4: оркестрация конвейера
│   ├── sk-cli/                # бинарник для разработки
│   └── sk-testkit/            # SPEC-12: FakeProfile, фикстуры, хелперы контекста и событий (только dev-dependency)
├── xtask/                     # SPEC-12: генерация фикстур, проверка графа крейтов, экспорт bindings.ts
├── rules/                     # SPEC-04: YAML-правила (встраиваются в бинарник через include_dir!)
├── app/                       # SPEC-11: Tauri 2
│   ├── src-tauri/             # Rust-часть: команды, зависит от sk-engine
│   └── src/                   # React + TS
├── fixtures/                  # SPEC-12: тестовые деревья ФС, манифесты
├── specs/                     # спецификации
└── .github/workflows/         # SPEC-12, SPEC-14
```

### 4.2 Крейты и зависимости

```mermaid
graph BT
  core[sk-core]
  scan[sk-scan] --> core
  rules[sk-rules] --> core
  rules --> scan
  games[sk-games] --> core
  games --> scan
  system[sk-system] --> core
  heur[sk-heuristics] --> core
  heur --> scan
  llm[sk-llm] --> core
  score[sk-score] --> core
  backup[sk-backup] --> core
  backup --> system
  restore[sk-restore] --> core
  restore --> system
  restore --> backup
  engine[sk-engine] --> scan & rules & games & system & heur & llm & score & backup & restore
  cli[sk-cli] --> engine
  tauri[app/src-tauri] --> engine
```

Правила (проверяются в CI скриптом `xtask check-deps`, SPEC-12):
- **Крейты уровня фич не зависят друг от друга**, кроме явно указанных: `sk-scan` как утилита, `sk-backup → sk-system` для выполнения экспортов. Всё связывает `sk-engine`.
- `sk-restore` (P4) зависит от `sk-core`, `sk-system`, `sk-backup` (формат манифеста).
- `sk-testkit` зависит от `sk-core` и `sk-scan` и подключается **только** как `[dev-dependencies]` (исключение — `xtask`).
- `xtask` не входит в релиз: может зависеть от любых крейтов workspace, но от него не зависит никто.
- Допустимо ребро `A → B`, если `B` достижим из `A` по графу выше (транзитивное замыкание). Например, `sk-cli → sk-core` разрешено, а `sk-rules → sk-games` — нет.
- Интерфейсы и типы, которые нужны в `sk-core` (`CollectContext`, `Config`), определяются в `sk-core`, реализации — в фичевых крейтах. Так `FsScanner` (SPEC-03 §4.1) объявлен в `sk-core::fs`, а реализован в `sk-scan`; секции конфига — в `sk-core::config` (§4.8.2).
- Механизм повышения прав (`ElevationBroker`, `ElevatedTask`) живёт в `sk-core::win::elevation` (SPEC-14 §4), чтобы `sk-backup`/`sk-restore` не зависели от `app/`.

| Крейт | Ответственность | Ключевые внешние зависимости |
|---|---|---|
| `sk-core` | Типы SPEC-02, `PathTemplate`, `KnownFolders`, `Config` со всеми секциями, `Event`, `CancellationToken` (реэкспорт `tokio_util::sync`), трейт `FsScanner` и его типы (SPEC-03 §4.1), общие ошибки; `win::process` — Job Object и системная OEM-кодировка для `sk-system::Cmd` (SPEC-06 §4.6); `win::restart_manager` — процессы, которые держат файлы (SPEC-02 §3.8); `win::hidden_input` — ввод строки в консоли без эха (SPEC-01 §4.9); `win::power` — запрет сна на время бэкапа (SPEC-02 §3.9); `win::dialog` — системные диалоги и открытие веб-страницы, пока нет окна (SPEC-14 §4.3); `win::window_icon` — значки окна (SPEC-14 §4.11); `win::elevation` — хелпер с правами администратора (SPEC-14 §4.5; `tokio`: `sync`, `io-util`, на Windows также `macros`, `net`, `process`, `rt`, `time`) | `serde`, `thiserror`, `windows`, `uuid`, `time`, `blake3`, `globset`, `zeroize` (`win::hidden_input`) |
| `sk-scan` | Параллельный обход, `measure()`, `summarize()`, глобальные исключения | `rayon`, `globset`, `thiserror`, `windows` (FFI в `sk-scan::win`) |
| `sk-rules` | Загрузка, валидация и матчинг YAML-правил | `serde-saphyr`, `serde_json` (`from_json`, SPEC-04 §4.2.1), `globset`, `include_dir`, `regex`, `winreg` (только Windows, без `unsafe`; `registry_exists`; удаляется в T-02-10 — реестр через `sk-core::registry`, SPEC-02 §3.4), `rayon` (параллельный прогон правил), `tokio` (feature `rt`: `spawn_blocking`), `async-trait` (`Collector`); dev: `criterion` (ручной бенч NFR-04-01) |
| `sk-games` | Парсинг манифеста Ludusavi, детект лаунчеров, резолв путей игр | `serde-saphyr` (большой манифест: feature `huge_documents` или увеличенный бюджет парсера, масштабируемый по размеру входа), `reqwest` (blocking=false; `rustls-no-provider`, `gzip`, `system-proxy`), `rustls` (провайдер `ring`), `tokio`, `postcard` (индекс манифеста), `zstd` (встроенный снапшот, также в `build.rs`), `tracing`, `serde_json` (Epic `.item`, EA `InstallData`), `async-trait` (`Collector`), `globset` (проверка include-глобов), `keyvalues-parser` (VDF/ACF), `winreg` (только Windows, без `unsafe`, KEY_READ; удаляется в T-02-10 — реестр через `sk-core::registry`, SPEC-02 §3.4), `time` (`OffsetDateTime` в `ManifestMeta`); dev: `criterion` (ручной бенч), `wiremock`, `tempfile`, `insta`, `sk-testkit` |
| `sk-system` | Обнаружение и выполнение системных экспортов | реестр только через `sk-core::registry` (SPEC-02 §3.4, без `winreg`), `tokio` (`process`, `time`, `io-util`, `macros` — `Cmd`; `rt` — `spawn_blocking` в `SystemCollector`), `encoding_rs` (OEM-декодирование, SPEC-06 §4.6), `tracing` (лог команд), `async-trait` (`SystemExporter`), `serde_json` (`ExportContext.params`), `thiserror`, `blake3` (`ExportedFile.blake3`), `wmi` (только Windows, `default-features = false`: `printers`, `disks-info`, `windows-info`), `serde`, `serde-saphyr` (`licensing-hints.yaml`); dev: `tempfile`, `sk-testkit` (`RegTestKey`), `insta` (снапшоты `checklist.md`) |
| `sk-heuristics` | Неизвестные папки, git, пользовательские файлы, мусор | `gix` (git; features `sha1`, `status`), `tokio` (feature `rt`: `spawn_blocking`), `async-trait` (`PostCollector`), `serde`, `serde-saphyr` (`data/extensions.yaml`, SPEC-07 §4.3.2), `serde_json` (`Target::SystemExport.params` дочерней находки `git-bundle`, SPEC-07 §4.4.4), `thiserror` (`DataError`), `time` (`OffsetDateTime` в `classify_by_markers_with`, правило 8 SPEC-07 §4.7), `sk-scan` (`summarize`, `ExcludeSet` — H-UNK, SPEC-07 §4.2.4); dev: `sk-testkit` (`mem_fixture`, фикстуры `fixtures/fs/heuristics`), `tokio` (`macros`, `sync`), `tempfile` (тестовые git-репозитории в `target/tmp`, SPEC-07 §6), `criterion` (ручной бенчмарк H-USR, NFR-07-02) |
| `sk-llm` | Трейт `Classifier`, провайдеры, промпт, кэш (JSONL) | `reqwest`, `rustls` (провайдер `ring`, как в sk-games), `serde_json`, `keyring` (только `cfg(windows)`, `default-features = false`, feature `windows-native`), `secrecy`, `async-trait` (`Classifier`), `serde`, `thiserror` (`LlmError`), `globset` (проверка глобов ответа, SPEC-08 §4.6), `time` (усечение дат в `summary_for_prompt`, SPEC-08 §4.3), `blake3` (ключ кэша, SPEC-08 §4.7), `tracing` (warn о битых строках кэша), `specta` (типы `LlmHealth` для UI, SPEC-11 §4.1), `serde-saphyr` (`data/recommended.yaml`, SPEC-08 §4.11), `tokio` (`macros`, `time` — runner и `MockClassifier`), `futures` (`default-features = false`, `std`: `buffer_unordered`); dev: `wiremock`, `tokio` (`macros`, `rt`, `time`, `sync`, `test-util` — paused time), `tempfile` (кэш в `target/tmp`), `insta` (снапшот тела запроса) |
| `sk-score` | Слияние находок, скоринг, выбор по умолчанию | `globset` (покрытие include/exclude в `merge_nested`, SPEC-09 §4.4), `time` (`now` в `score()`, SPEC-09 §4.1); dev: `proptest` (`default-features = false`, `std`; свойства SPEC-09 §6.3), `criterion` (ручной бенч NFR-09-01) |
| `sk-backup` | Архив/папка, манифест, отчёт, шифрование, верификация | `zip` (без фич по умолчанию, `deflate-flate2-zlib-rs`; контейнер `zip`, SPEC-10 §4.3), `blake3`, `age` (без фич по умолчанию; шифрование паролем, SPEC-10 §4.7), `askama` (без фич по умолчанию, `derive`, `std`; отчёт и README, SPEC-10 §4.8), `schemars` (`derive`, `std`; JSON Schema `manifest.json`, SPEC-10 §4.4), `secrecy` (`Passphrase`, SPEC-10 §4.7), `serde`, `serde_json` (манифест, `params` экспортов), `specta`, `time` (метки времени RFC 3339; `local-offset` — локальное DOS-время записей zip), `uuid` (`serde`, `v4`; `backup_id`/`scan_id`), `thiserror` (`BackupError`), `globset` (include/exclude обхода, SPEC-10 §4.3), `async-trait`; dev: `tokio` (`sync`, `macros`, `rt`), `sk-testkit` (`RegTestKey`), `html5ever`, `markup5ever_rcdom` (проверка HTML отчёта), `insta` (снапшоты манифеста, его схемы и отчёта), `time` (`macros`), `tempfile` (папки назначения тестов `estimate` в `target/tmp`) |
| `sk-engine` | `ScanPipeline`, `BackupJob`, `RestoreJob` (SPEC-13), прогресс, отмена, сборка `ScanReport` | `tokio`, `sk-llm` (фаза `Classify`, SPEC-08 T-08-12), `async-trait`, `tracing`; dev: `sk-testkit`, `sk-llm` (feature `mock`), `wiremock` (T-08-17), `age`, `blake3`, `zip` (проверка бэкапа в тестах полного цикла) |
| `sk-cli` | CLI | `clap`, `anyhow`, `indicatif`, `time` (RFC 3339 в `env`), `sk-backup`; `zeroize` (буферы пароля); build: `tauri-winres`, `time` (манифест, VERSIONINFO и иконка, SPEC-14 §4.2, §4.11); dev: `wiremock` (`manifest update`), `sk-system` |
| `sk-restore` | Восстановление (P4, SPEC-13) | `zip` (без фич по умолчанию, `deflate-flate2-zlib-rs`), `age`, `secrecy`, `serde`, `serde_json`, `thiserror` (`RestoreError`), `time` (`local-offset`; даты найденных бэкапов, SPEC-13 §4.1), `blake3` (сравнение и проверка файлов, FR-13-03, FR-13-06), `uuid` (`v4`, `serde`; `restore_id`, SPEC-13 §4.6); реестр — через `sk-core::registry` и `sk-system`, без `winreg`; dev: `sk-testkit`, `sk-scan` (фикстура `gamer`, T-13-05), `time` (`macros`), `async-trait`, `tokio` (`macros`, `rt`, `sync`), `tempfile` |
| `sk-testkit` | Тестовая инфраструктура (SPEC-12): `FakeProfile`, хелперы. Фейки живут рядом с трейтами: `MemFs` в `sk-scan`, `MockClassifier` в `sk-llm` | `tempfile`, `insta` |

### 4.3 Трейт Collector

```rust
// sk-core::collector
use async_trait::async_trait;

pub struct CollectContext {
    pub env: Arc<Environment>,          // SPEC-02 §3: известные папки, пользователь, диски
    pub config: Arc<Config>,            // §4.8
    pub scanner: Arc<dyn FsScanner>,    // трейт в sk-core::fs, реализации RealFs/MemFs в sk-scan (SPEC-03 §4.1)
    pub events: EventSink,              // §4.5
    pub cancel: CancellationToken,
    pub scope: ScanScope,               // где искать эвристикам (SPEC-07 §4.3.1)
}

/// Default — диски по умолчанию, без дополнительных корней.
#[derive(Default)]
pub struct ScanScope { pub drives: Option<Vec<char>>, pub roots: Vec<PathBuf> }

#[async_trait]
pub trait Collector: Send + Sync {
    /// Стабильный идентификатор: "rules", "games", "system", "heuristics".
    fn id(&self) -> &'static str;

    /// Человекочитаемое имя для UI (ключ i18n).
    fn display_key(&self) -> &'static str;

    /// Порождает находки. Ошибки отдельных элементов кладутся в `CollectOutput::issues`,
    /// `Err` возвращается только если коллектор не может работать вообще.
    async fn collect(&self, ctx: &CollectContext) -> Result<CollectOutput, CollectorError>;
}

pub struct CollectOutput {
    pub findings: Vec<Finding>,         // SPEC-02 §2
    pub claimed_paths: Vec<PathBuf>,    // пути, которые коллектор «объяснил» (для SPEC-07: что считать неизвестным)
    pub issues: Vec<ScanIssue>,
    pub unknown_summaries: Vec<FolderSummary>, // сводки находок Unknown для ScanReport::unknown_summaries и фазы Classify (SPEC-07 FR-07-08); заполняют эвристики, остальные оставляют пустым (Default)
}
```

Эвристики (SPEC-07) работают **после** остальных коллекторов, потому что им нужен
`claimed_paths`. Поэтому у них отдельный трейт `PostCollector`:

```rust
#[async_trait]
pub trait PostCollector: Send + Sync {
    fn id(&self) -> &'static str;
    async fn collect(&self, ctx: &CollectContext, prior: &PriorResults) -> Result<CollectOutput, CollectorError>;
}

pub struct PriorResults<'a> {
    pub findings: &'a [Finding],
    pub claimed: &'a PathSet,           // префиксное дерево путей, O(depth) проверка покрытия
}
```

### 4.4 Конвейер скана

```mermaid
sequenceDiagram
  participant UI as UI / CLI
  participant E as sk-engine::ScanPipeline
  participant C as Collectors (rules, games, system)
  participant H as Heuristics (PostCollector)
  participant L as sk-llm
  participant S as sk-score
  participant FS as sk-scan
  UI->>E: start(ScanOptions)
  E->>E: Phase::Environment — Environment::detect() + sk_games::enrich + sk_system::enrich
  par параллельно
    E->>C: collect()
  end
  E->>H: collect(prior)
  E->>FS: Phase::Measure — measure(findings) (размер, кол-во, mtime)
  E->>L: Phase::Classify — classify(unknown summaries) [если включено]
  E->>S: Phase::Score — merge + score + default selection
  E-->>UI: ScanReport
```

| # | Фаза (`ScanPhase`) | Что происходит | Спека |
|---|---|---|---|
| 1 | `Environment` | Known Folders, пользователь, диски, версия Windows, лаунчеры | SPEC-02 §3, SPEC-05 §4 |
| 2 | `Collect` | `rules`, `games`, `system` параллельно (`tokio::join_all` + `spawn_blocking` для ФС) | SPEC-04/05/06 |
| 3 | `Heuristics` | Поиск неизвестного с учётом `claimed_paths` | SPEC-07 |
| 4 | `Measure` | Размеры, число файлов, последний mtime для каждой FileSet-находки | SPEC-03 §4 |
| 5 | `Classify` | LLM для находок `category = Unknown` (если включено) | SPEC-08 |
| 6 | `Score` | Слияние дублей и вложенности, скоринг, `default_selected` | SPEC-09 |
| 7 | `Done` | Сборка `ScanReport`, сохранение в data-dir (`scans/<scan_id>.json`) | SPEC-02 §6 |

```rust
// sk-engine
pub struct ScanOptions {
    pub roots: Vec<PathBuf>,            // доп. корни для эвристик (диски D:\, E:\ ...). По умолчанию: профиль + системный диск вне Windows/Program Files
    pub collectors: CollectorToggles,   // вкл/выкл каждый коллектор (SPEC-02 §6)
    pub llm: LlmMode,                   // Off | Local | Cloud (SPEC-02 §6, SPEC-08)
    pub max_depth: Option<u32>,
    pub drives: Option<Vec<char>>,      // диски для эвристик (SPEC-07 §4.3.1); None — по умолчанию (T-07-15)
}

pub struct ScanPipeline { /* collectors, post_collectors, classifier, scorer */ }

impl ScanPipeline {
    pub fn new(config: Arc<Config>) -> Self;          // регистрирует коллекторы `rules` (SPEC-04 T-04-13) и `system` (SPEC-06 T-06-14) и post-коллектор `heuristics` (SPEC-07 T-07-01), остальные — по своим спекам
    // Подмена зависимостей (тесты, CLI-отладка):
    pub fn with_collector(self, c: Arc<dyn Collector>) -> Self; // c.id() == "rules" | "games" | "system" заменяет встроенный коллектор с этим id
    pub fn with_post_collector(self, c: Arc<dyn PostCollector>) -> Self; // c.id() == "heuristics" заменяет встроенный коллектор эвристик; встроенный выполняется первым, добавленные — после, в порядке добавления
    pub fn with_scanner(self, s: Arc<dyn FsScanner>) -> Self;
    pub fn with_environment(self, env: Environment) -> Self;   // вместо Environment::detect()
    pub fn with_scans_dir(self, dir: PathBuf) -> Self;          // куда сохранять отчёты (DataDir::scans)
    pub fn with_rules_dir(self, dir: PathBuf) -> Self;          // DataDir::rules; без вызова — только встроенные правила
    pub fn with_rules_registry(self, r: Arc<dyn RegistryProbe>) -> Self; // реестр для коллектора rules (MemRegistry в тестах); без вызова — SystemRegistry; после T-02-10 — Arc<dyn sk_core::registry::RegistryReader>
    pub fn with_games_registry(self, r: Arc<dyn RegistryReader>) -> Self; // реестр детекторов лаунчеров фазы Environment и коллектора games (MemRegistry в тестах); без вызова — SystemRegistry
    pub fn with_system_registry(self, r: Arc<dyn RegistryReader>) -> Self; // реестр `sk_system::enrich_with_registry` фазы Environment (MemRegistry в тестах); без вызова — SystemRegistry (SPEC-06 T-06-14)
    pub fn with_data_dir(self, dir: PathBuf) -> Self;  // DataDir::root: ManifestStore::new(&config, dir) для коллектора games (SPEC-05 T-05-12); без вызова встроенного коллектора games нет
    pub fn with_network(self, allow: bool) -> Self;    // allow_network для ManifestStore::load (offline = !allow); по умолчанию true, сеть дополнительно ограничена games.auto_update
    pub fn with_classifier(self, c: Arc<dyn Classifier>) -> Self; // вместо провайдера llm.mode (тесты: MockClassifier); используется только при ScanOptions.llm != Off (SPEC-08 T-08-12)
    pub fn with_cloud_confirmation(self, c: Arc<dyn CloudConfirmation>) -> Self; // вопрос перед облачной классификацией (SPEC-08 §4.8); без вызова — отказ
    pub fn with_app_version(self, v: String) -> Self;           // по умолчанию версия sk-engine
    pub async fn run(&self, opts: ScanOptions, events: EventSink, cancel: CancellationToken)
        -> Result<ScanReport, EngineError>;
    /// Оценка одной папки, добавленной пользователем вручную в UI (SPEC-11):
    /// rules → heuristics → measure → (LLM, если включено) → score. Возвращает Finding с EvidenceSource::User,
    /// `FileSet` на всю папку (`include` и `exclude` пустые) и `default_selected = true`.
    pub async fn evaluate_single(&self, path: PathBuf, env: &Environment, cancel: CancellationToken)
        -> Result<Finding, EngineError>;
    /// Вносит находку пользователя в готовый отчёт (SPEC-11 §4.13). Блокирующая: читает метаданные папок.
    pub fn insert_user_finding(&self, report: &mut ScanReport, selection: &mut BTreeSet<FindingId>,
                               finding: Finding, env: &Environment) -> UserFindingOutcome;
}

/// Согласие пользователя на отправку данных в облако (SPEC-08 FR-08-05).
#[async_trait]
pub trait CloudConfirmation: Send + Sync {
    /// true — отправить ровно то, что описано в preview; false — не отправлять ничего.
    async fn confirm(&self, preview: &RequestPreview) -> bool;
}
pub use sk_llm::RequestPreview;

pub struct BackupJob;  // new(config, data_dir, env) + with_*; SPEC-10 §4.1: run(report, selection, target, events, cancel) -> Result<BackupResult, BackupError>;
                       // estimate дополнительно сообщает StalePartial из data-dir

pub struct RestoreJob; // Clone; new(data_dir, env) + with_scanner, with_registry, with_elevation, with_processes; уточнения — SPEC-13 §4.1 (T-13-08)
impl RestoreJob {
    pub async fn open(source: BackupSource) -> Result<Arc<OpenedBackup>, RestoreError>;
    pub async fn plan(&self, backup: Arc<OpenedBackup>, opts: PlanOptions) -> Result<PreparedRestore, RestoreError>;
    pub async fn apply(&self, restore: Arc<PreparedRestore>, steps: ApplySteps, events: EventSink, cancel: CancellationToken) -> Result<RestoreReport, RestoreError>;
}
pub struct PreparedRestore { pub plan: RestorePlan, /* + backup(), env() */ }

// Сохранённые отчёты, §4.8.1 (T-02-14)
pub struct ScanSummary { pub scan_id: Uuid, pub finished_at: OffsetDateTime, pub findings: u32, pub owner: Option<String> }
pub fn list_scans(dir: &Path, owner: &str) -> Vec<ScanSummary>; // новые первыми; чужие и без метки пропускаются
// Отчёт и выбор одного скана для UI (SPEC-11 T-11-04, §4.3); None — отчёт чужой или его нет, выбор не сохранён
pub fn read_scan(dir: &Path, owner: &str, id: Uuid) -> io::Result<Option<ScanReport>>;
// Отчёт, который изменил пользователь (SPEC-11 T-11-08), и его сводка; старые отчёты не удаляются
pub fn save_changed_scan(dir: &Path, report: &ScanReport) -> io::Result<()>;
pub fn read_selection(dir: &Path, id: Uuid) -> io::Result<Option<BTreeSet<FindingId>>>;
pub fn save_selection(dir: &Path, id: Uuid, selection: &BTreeSet<FindingId>) -> io::Result<()>; // без отчёта ничего не пишет
```

Поведение `run`:
- `ScanOptions.drives` и `roots` передаются в `CollectContext.scope` (T-07-15) и пишутся в `ScanOptionsSnapshot`.
- `Environment`: в начале фазы стартует загрузка манифеста встроенного коллектора `games` (`GamesCollector::preload`, SPEC-05 §4.7 п. 1). После `Environment::detect()` (или `with_environment`) — `sk_games::enrich_with_registry` в `spawn_blocking`; issues детекторов идут в отчёт и `Event::Issue` до issues загрузки правил. Выполняется всегда, независимо от `CollectorToggles.games` (от лаунчеров зависят токены `{STEAM}` правил). Паника → `launchers` без изменений, `ScanIssue { Error, source: "games", "collector.panicked", { error } }`.
- `Environment` (с SPEC-06 T-06-14): после `sk_games::enrich_with_registry` — `sk_system::enrich_with_registry` в `spawn_blocking` с реестром из `with_system_registry`. Выполняется всегда, независимо от `CollectorToggles.system` (от `installed_programs` зависят условия `installed` правил SPEC-04). Паника → `installed_programs` пустой, `ScanIssue { Error, source: "system", "collector.panicked", { error } }`. Встроенный коллектор `system` — `SystemCollector::new()`.
- Каждая фаза шлёт `PhaseStarted`/`PhaseFinished`. Между фазами и во время `Collect` проверяется `cancel`: отмена прерывает задачи коллекторов и возвращает `EngineError::Cancelled` без сохранения отчёта.
- `Collect`: встроенный коллектор `games` создаётся на каждый `run` из `Config` и `with_data_dir`, с реестром из `with_games_registry` и сетью из `with_network` (SPEC-05 T-05-12). Каждый включённый коллектор — отдельная задача `tokio::spawn`. `CollectorToggles` фильтрует по `id` (`rules`, `games`, `system`, `heuristics`), коллекторы с другими `id` работают всегда. `Err` коллектора → `ScanIssue { severity: Error, source: id, message_key: "collector.failed", args: { error } }`, паника → то же с `"collector.panicked"`. Каждый issue дублируется событием `Event::Issue`, находки — `Event::FindingsAdded`. Правила (SPEC-04 T-04-13) загружаются в начале фазы `Collect` (`RuleSet::load` в `spawn_blocking`), до запуска задач коллекторов, заново на каждый `run`; при `CollectorToggles.rules = false` не загружаются. Issues загрузки идут в отчёт и `Event::Issue` раньше issues коллекторов. Паника загрузки → `collector.panicked` с `source: "rules"`.
- `Heuristics`: post-коллекторы по очереди, `PriorResults.claimed` — `PathSet` из `claimed_paths` всех коллекторов и предыдущих post-коллекторов. `unknown_summaries` всех коллекторов и post-коллекторов переносятся в `ScanReport::unknown_summaries` в порядке выполнения (SPEC-07 T-07-05).
- `Measure`, `Classify`, `Score` в P0 только шлют события фазы; работу добавляют SPEC-03 (T-03-07), SPEC-08 и SPEC-09 (в том числе `Totals`). До этого `totals` = `Totals::default()`.
- `Classify` (с SPEC-08 T-08-12): режим — `ScanOptions.llm`, остальные поля — из `config.llm`; при `Off` фаза только шлёт события. Без `with_data_dir` (нет кэша) фаза ничего не классифицирует. Runner: `ClassifyRunner::from_config(&cfg, data_dir, &FallbackStore::for_cloud(..))` (или `with_classifier` + `LlmCache` из `<data_dir>/cache/llm-cache.jsonl`; ошибка открытия → Warning `llm.cache_error`, фаза пропускается), всегда `.with_env(env)`. Ошибки `from_config`: `Auth` при `cloud` → `no_api_key_issue()`; прочие → Error `llm.unreachable` {provider, model, error} (provider/model из секции конфига). Элементы: `Unknown`-находки с `Target::FileSet`, чей `root` равен `FolderSummary.path` из `unknown_summaries` (первая побеждает), `id = FindingId`, `hint = None`; peek — `content_peek(scanner, resolved, Category::Unknown, env)` в `spawn_blocking`, только если разрешён `allow_content_peek` (`is_local`) / `allow_content_peek_cloud` (иначе). Подтверждение облака: если `needs_cloud_confirmation()` и `preview.item_count > 0`, движок один раз за скан вызывает `CloudConfirmation::confirm`. `true` → классификация того же набора элементов. `false` или hook не задан → фаза пропускается с Info `llm.cloud_declined` {provider, model, count}. Если всё нашлось в кэше, вопроса нет. Ожидание ответа не ограничено по времени и не входит в бюджет фазы (`llm.phase_timeout`): бюджет считает runner, а он стартует после ответа. Отмена скана прерывает ожидание, как и любую фазу. Результаты — `apply_classification(.., config.llm.min_confidence_to_apply)`; сводки папок, получивших категорию, удаляются из `unknown_summaries`. Issues из `RunOutput` попадают в отчёт и шлются `Event::Issue`; `RunOutput.usage` движком не используется (поля в отчёте нет; usage логирует runner, стоимость UI показывает через `preview`/`estimate_cost`). Паника runner → `ScanIssue { Error, source: "engine", "classify.panicked", { error } }`; runner выполняется в задаче `JoinSet`, отмена её прерывает.
- `Measure` (с T-03-07): движок строит `MeasureOptions::new(Arc::new(ExcludeSet::with_user(&env, &config.scan.exclude_globs)?), opts.max_depth.unwrap_or(config.scan.max_depth))`, и это же значение пишется в `ScanOptionsSnapshot.max_depth`; если глобы не разбираются (конфиг при загрузке их не проверяет, §4.8.2), берётся `ExcludeSet::builtin(&env)` и добавляется Warning `source = "engine"`, `issue.scan.bad_exclude_globs`. `measure_all` выполняется в `spawn_blocking` (находки передаются туда и обратно); его issues идут в отчёт и в `Event::Issue`. Паника задачи `measure_all` → находки остаются без `stats`, `ScanIssue { severity: Error, source: "engine", message_key: "measure.panicked", args: { error } }` + `Event::Issue`.
- `Done`: находки уже в порядке SPEC-09 §4.8 (его задаёт фаза `Score`: порядок категорий §4.8, затем `score` по убыванию, затем `title`/`id`), движок их не пересортировывает; `totals` берутся из фазы `Score`; отчёт сохраняется в `<scans_dir>/<scan_id>.json` (если задан), в каталоге остаются 10 отчётов владельца (§4.8.1). Сохранённый отчёт содержит те же `issues`, что и возвращённый, кроме `report.save_failed`. Если запись не удалась, свой `.tmp` удаляется.
- Сканер по умолчанию до SPEC-03 T-03-04 — заглушка, которая на любой вызов возвращает `FsError::Io` («сканер ещё не реализован»); T-03-04 заменяет её на `RealFs`.
- `CloudConfirmation` (T-08-16): вопрос строится через `ClassifyRunner::with_preview` (SPEC-08 §4.12). Паника `confirm` считается ответом `false`, ошибка пишется в лог, скан продолжается. `count` в `llm.cloud_declined` — все нераспознанные папки фазы, включая найденные в кэше: фаза пропускается целиком. Если отправлять нечего (`item_count = 0`), вопрос не задаётся.
- Запрет сна: `run` держит `KeepAwake` (SPEC-02 §3.9) всё время скана, кроме ожидания ответа `CloudConfirmation`. Ошибка запроса — только в лог.
  Уточнения (T-01-11): запрос берётся до фазы `Environment` и снимается при любом завершении `run`, включая панику и сброс future. После ответа `confirm` (согласие, отказ, паника hook) он берётся снова, после отмены во время вопроса — нет. Без hook запрос не снимается. Если запрос не удался, скан идёт без него, следующая попытка — после `confirm`. `evaluate_single` запрет сна не ставит. Текст причины — `SaveKeeper is scanning`.
- `evaluate_single` и `insert_user_finding` реализует SPEC-09 T-09-11, в T-01-06 не входят. `scan.ignored_templates` к папке из `evaluate_single` не применяется. Hook `CloudConfirmation` не вызывается: если `needs_cloud_confirmation()`, LLM не используется, находка остаётся с категорией эвристики, issue не создаётся.
- Детали `evaluate_single` (T-09-11):
  - Эвристики — `sk_heuristics::evaluate_folder` (SPEC-07 §4.1), только для этой папки. Режим LLM — `config.llm.mode`. Отчёт не сохраняется, события не шлются, проблемы пишутся в лог.
  - Если папку объясняет правило, вердикт эвристики не используется, от неё остаются только теги. Берётся правило с корнем в самой папке, иначе ближайшее охватывающее; для охватывающего название находки — имя папки.
  - Папка исчезла, недоступна, не является папкой или это ссылка → `EngineError::Collector(CollectorError::Io)`. Ссылка отклоняется, потому что обход по ссылкам не идёт и сохранять было бы нечего.
- `insert_user_finding` (таблица случаев — SPEC-11 §4.13):
  - Перед повторным `merge_nested` у находок снимается тег `nested` и очищается `children`, кроме альтернатив: иначе вложенная находка осталась бы и у старого, и у нового родителя. Затем сортировка SPEC-09 §4.8 и `totals`. При `AlreadyListed` и `AlreadyIncluded` находки отчёта не меняются.
  - `id` считается до слияния, поэтому у находки, которая получила `exclude` по FR-09-03, он такой же, как у новой на всю папку. Две находки с одним `id` недопустимы: новая заменяет старую.
  - Если новая папка `Unknown`, `Cache` или `Reinstallable`, `merge_nested` исключает из неё важные находки внутри (SPEC-09 FR-09-03). Поэтому функция добавляет в выбор все находки под этой папкой, кроме `alternative`. Те из них, что не стали вложенными, получают `default_selected = true`, иначе «Сбросить» оставит часть папки без сохранения.
  - Другие `FileSet` на том же пути становятся вложенными в находку пользователя независимо от `id` и категории (`sk_score::merge_nested_with_user`), иначе их размер считался бы дважды.
  - `FileSet` внутри папки пользователя, который берёт свою папку не целиком (`coverage` ≠ `Full`), вкладывается в ближайшего родителя независимо от категории и не исключается ни из папки пользователя, ни из внешних находок: иначе файлы, которые он пропускает, не сохранил бы никто. `alternative` не вкладывается и не исключается. Правило действует и при следующих добавлениях; обычный скан не меняется.
  - Для `AlreadyIncluded` учитываются `scan.exclude_globs` (при некорректных — только встроенные исключения) и ссылки: сам корень родителя и путь от него до папки (SPEC-11 §4.13).
  - Находка, которая перестала быть вложенной, получает выбор по умолчанию и тег причины по SPEC-09 §4.7. У находок пользователя `default_selected = true` при этом не меняется.

**Виды сообщений (`sk_engine::journal`, T-01-10)** — для Журнала (SPEC-11 §4.17):

```rust
pub enum JournalSection { Lost, Know, Minor }
pub enum JournalKind { /* виды из таблиц SPEC-11 §4.17 */ }
pub const KNOWN_KEYS: &[&str];                                       // для xtask i18n-check
pub fn classify(issue: &ScanIssue) -> (JournalSection, Option<JournalKind>); // None — неизвестный ключ, раздел по severity
pub fn finding_for(path: &str, findings: &[Finding]) -> Option<FindingId>;   // path — шаблон; сама папка или ближайший родитель
```
- Таблица лежит здесь, а не в `app/`, чтобы проверяться без Tauri и WebView. Буфер и DTO — в приложении.

### 4.5 События и прогресс

```rust
// sk-core::events
#[derive(Serialize, specta::Type, Clone)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    PhaseStarted  { phase: ScanPhase },
    PhaseFinished { phase: ScanPhase, elapsed_ms: u64 },
    Progress      { phase: ScanPhase, done: u64, total: Option<u64>, current: Option<String> },
    FindingsAdded { count: u32 },              // батчем, не по одной
    Issue         { issue: ScanIssue },
    BackupProgress{ bytes_done: u64, bytes_total: u64, files_done: u64, files_total: u64, current: Option<String> },
    BackupPhaseStarted { phase: BackupPhase },
    RestorePhaseStarted { phase: RestorePhase },          // шаг восстановления начался (SPEC-13 FR-13-13)
    ProgramInstall { id: String, stage: InstallStage },   // установка программы из бэкапа (SPEC-13 §4.5)
    Log           { level: LogLevel, message: String },
}

pub type EventSink = tokio::sync::mpsc::UnboundedSender<Event>;

/// Фазы скана — строки таблицы §4.4.
pub enum ScanPhase { Environment, Collect, Heuristics, Measure, Classify, Score, Done }
pub enum LogLevel { Debug, Info, Warn, Error }
/// Этапы бэкапа, SPEC-10 §4.3.
pub enum BackupPhase { Exports, Registry, Files, Verify, Encrypt, CheckEncrypted, Finish }
/// Шаги восстановления в порядке выполнения, SPEC-13 FR-13-13.
pub enum RestorePhase { Programs, Files, Registry, Wifi, Drivers }
pub enum InstallStage { Started, Found, Downloading, Installing, Installed, AlreadyInstalled, Failed }

/// Обёртка над EventSink для источников частого прогресса (Send + Sync, общая для потоков).
pub struct ThrottledSink { /* EventSink + последнее время отправки и отложенное событие по ключу */ }
impl ThrottledSink {
    pub fn new(sink: EventSink) -> Self;               // интервал 100 мс
    pub fn send(&self, event: Event);
    pub fn flush(&self);                               // отправить отложенные; вызывается и в Drop
}
```

- **Троттлинг:** `Progress` и `BackupProgress` отправляются не чаще 10 раз/с на фазу (обёртка `ThrottledSink`). Ключ — вид события и фаза. Событие внутри интервала не отправляется, а запоминается как отложенное (промежуточные затираются). Отложенное уходит при `flush()` и в `Drop`, а следующая разрешённая отправка просто заменяет его более новым событием. Любое другое событие сначала выталкивает все отложенные, чтобы `PhaseFinished` не обгонял последний `Progress`. `BackupPhaseStarted` и `RestorePhaseStarted` сбрасывают интервал `BackupProgress`: первый прогресс нового этапа не задерживается. Закрытый канал — не ошибка: события молча отбрасываются.
- В Tauri события транслируются в `app.emit("sk://event", event)` (SPEC-11 §IPC).
- В CLI отображаются через `indicatif`.

### 4.6 Отмена
- `CancellationToken` из `tokio_util`. Дочерние токены создаются на фазу.
- Блокирующий код (`spawn_blocking`, rayon) проверяет `token.is_cancelled()` в цикле обхода.
- При отмене скана возвращается `EngineError::Cancelled`. Частичный отчёт не сохраняется.
- Отмена бэкапа: SPEC-10 §5.

### 4.7 Ошибки

```rust
// sk-core::error
#[derive(thiserror::Error, Debug)]
pub enum CollectorError { #[error("io: {0}")] Io(#[from] std::io::Error), #[error("{0}")] Other(String) }

#[derive(thiserror::Error, Debug)]
pub enum EngineError { #[error("cancelled")] Cancelled, #[error(transparent)] Collector(#[from] CollectorError),
                       #[error(transparent)] Environment(#[from] EnvError), #[error("report: {0}")] Report(String) }
```

Нефатальные проблемы превращаются в `ScanIssue` (SPEC-02 §2.6) и никогда не приводят к `Err`.

### 4.8 Конфигурация и data-dir

#### 4.8.1 Расположение
```
<папка exe>/
├── savekeeper.exe
├── savekeeper.config.json       # создаётся при первом запуске с дефолтами
└── savekeeper-data/
    ├── logs/savekeeper.YYYY-MM-DD.log   # ротация раз в сутки, хранить 7 файлов
    ├── cache/
    │   ├── ludusavi-manifest.yaml       # SPEC-05
    │   ├── ludusavi-manifest.etag
    │   └── llm-cache.jsonl              # SPEC-08 §кэш
    ├── rules.d/                         # пользовательские правила (SPEC-04 §override)
    ├── window-state.json                # размер и место окна (SPEC-11 §4.9)
    ├── webview/                         # данные WebView2, только в портативном режиме (SPEC-14 §4.1)
    └── scans/<scan_id>.json             # последние 10 отчётов владельца
        scans/<scan_id>.summary.json     # сводка для стартового экрана (T-02-14)
        scans/<scan_id>.selection.json   # выбор пользователя (SPEC-11 §4.3)
```
Портативный режим определяется по возможности записи в папку exe (пробный файл); папка запуска из zip портативной не считается (§4.8.2).
Иначе используется `%LOCALAPPDATA%\SaveKeeper\` (FR-01-05).

Сводки отчётов (T-02-14):
- Рядом с отчётом пишется `scans/<scan_id>.summary.json` (`ScanSummary`). `list_scans` читает только сводки: отчёт бывает больше 50 МБ, а окно должно открыться за 2 с (NFR-01-01). Отчёты без сводки не предлагаются.
- Сводка пишется после отчёта. Отчёт без неё или сводка без отчёта — не ошибка, такой скан пропускается.
- Очистка идёт после записи отчёта и оставляет 10 отчётов текущего владельца: только что записанный и 9 самых новых по `finished_at`. Отчёты с `finished_at` позже текущего времени более чем на сутки (часы спешили, потом их исправили) считаются самыми старыми, среди них первым удаляется самый ранний: иначе удалялись бы свежие сканы. Отчёт позже нового, но не из будущего, записал другой процесс — он считается как обычный. Она рассматривает только обычные файлы `<uuid>.json` с тем же `scan_id` внутри и вместе с отчётом удаляет его `.summary.json` и `.selection.json`; отчёт — последним (затем ещё раз `.selection.json`, если его успели записать во время очистки). Чужие отчёты, отчёты без метки, битые и более новой версии не считаются и не удаляются. Нет метки у нового отчёта или `scans` — ссылка → очистки нет. Ошибка записи сводки или очистки — только warn в логе. До T-02-14 отчётом считался любой `.json` с полем `finished_at`, и сводка попала бы в счёт.

#### 4.8.2 Схема конфига (v1)
```jsonc
{
  "schema_version": 1,
  "ui": { "language": "auto", "theme": "system" },          // auto | ru | en; system | light | dark
  "scan": {
    "extra_roots": [],                                       // доп. корни для эвристик
    "exclude_globs": [],                                     // добавляются к встроенным (SPEC-03 §исключения)
    "follow_symlinks": false,
    "max_depth": 32,
    "ignored_templates": []                                  // «Игнорировать» в разделе «Не распознано» (SPEC-11)
  },
  "games": { "manifest_url": "https://raw.githubusercontent.com/mtkennerly/ludusavi-manifest/master/data/manifest.yaml",
             "auto_update": true, "update_interval_hours": 168 },
  "system": { "disabled_exporters": [], "winget_timeout_s": 180 },   // SPEC-06
  "heuristics": {                                            // SPEC-07 §4.9
    "enabled": { "unk": true, "usr": true, "git": true, "junk": true, "web": true },
    "unknown_threshold": 0.6,
    "usr": { "min_weight": 20, "max_candidates": 200, "scan_all_fixed_drives": true },
    "git": { "max_depth": 6, "max_repos": 200 },
    "thresholds": { "save_ext_ratio": 0.2, "config_max_bytes": 5242880, "sqlite_recent_days": 90 }
  },
  "llm": {                                                   // SPEC-08 §4.4
    "mode": "off",                                           // off | local | cloud
    "local": { "kind": "ollama", "endpoint": "http://127.0.0.1:11434", "model": "qwen2.5:7b-instruct",
               "timeout_s": 120, "max_batch": 8, "max_concurrency": 1 },            // kind: ollama | openai_compat
    "cloud": { "kind": "anthropic", "model": "claude-haiku-4-5",
               "api_key_source": "credential_manager", "api_key_env": "ANTHROPIC_API_KEY", // credential_manager | env
               "timeout_s": 60, "max_batch": 20, "max_concurrency": 4 },
    "max_items_per_scan": 300,
    "allow_content_peek": false,
    "allow_content_peek_cloud": false,
    "confirm_cloud_each_scan": true,
    "min_confidence_to_apply": 0.5
  },
  "scoring": {                                               // SPEC-09 §4.1 ScoringConfig (все поля опциональны, дефолты там)
    "select_threshold": 0.40, "unknown_select_threshold": 0.30,
    "max_default_item_bytes": 2147483648, "unknown_max_default_bytes": 209715200
  },
  "backup": { "format": "zip", "compression_level": 6, "encrypt": false, "verify": true }, // SPEC-10
  "updates": { "check": false, "interval_days": 7 }          // SPEC-14 FR-14-07
}
```
- Типы: `Config` и **все** его секции определены в `sk-core::config`: `UiConfig`, `ScanConfig`, `GamesConfig`, `SystemConfig`, `HeuristicsConfig` (поля и дефолты — SPEC-07 §4.9), `LlmConfig` (SPEC-08 §4.4), `ScoringConfig` (SPEC-09 §4.1, §4.6), `BackupConfig` (SPEC-10), `UpdatesConfig` (SPEC-14). Причина: конфиг целиком отдаётся в UI (SPEC-11 `get_config`/`change_setting`), а `sk-core` не может зависеть от фичевых крейтов. Поля и дефолты нормативно описаны в указанных спеках, фичевые крейты реэкспортируют свою секцию.
- Загрузка: `Config::load_or_default(path)`. Неизвестные поля игнорируются с предупреждением в логе, битый JSON приводит к бэкапу файла в `.bak` и дефолтам.
- API-ключ **никогда** не хранится в конфиге открытым текстом. Варианты: переменная окружения или Windows Credential Manager (`keyring` crate), SPEC-08.
- Миграции: `schema_version` + функции `migrate_vN_to_vN+1`.

```rust
// sk-core::config
#[derive(Default)] // Default = значения схемы выше
pub struct Config { pub schema_version: u32, pub ui: UiConfig, pub scan: ScanConfig, pub games: GamesConfig,
                    pub system: SystemConfig, pub heuristics: HeuristicsConfig, pub llm: LlmConfig,
                    pub scoring: ScoringConfig, pub backup: BackupConfig, pub updates: UpdatesConfig }
impl Config {
    pub const SCHEMA_VERSION: u32 = 1;
    pub fn load_or_default(path: &Path) -> LoadedConfig;
    pub fn save(&self, path: &Path) -> Result<(), ConfigError>;   // атомарно: временный файл + rename
}
pub struct LoadedConfig { pub config: Config, pub warnings: Vec<ConfigWarning> }
pub enum ConfigWarning {
    Created,                                        // файла не было, записаны дефолты
    UnknownField(String),                           // путь поля: "llm.locl"
    Corrupt { backup: Option<PathBuf>, error: String },
    NewerSchema(u32),                               // файл от более новой версии программы
    Migrated { from: u32, to: u32 },
    SaveFailed(String),
}

pub struct DataDir { pub root: PathBuf /* savekeeper-data */, pub config_path: PathBuf, pub portable: bool }
impl DataDir {
    pub fn locate(exe_dir: &Path, local_app_data: Option<&Path>, temp_dir: &Path) -> Result<DataDir, ConfigError>;
    pub fn is_inside_zip(exe_dir: &Path, temp_dir: &Path) -> bool;   // запуск из zip, SPEC-14 §5
    pub fn logs(&self) -> PathBuf;  pub fn cache(&self) -> PathBuf;
    pub fn rules(&self) -> PathBuf; pub fn scans(&self) -> PathBuf;   // rules = rules.d
    pub fn create_dirs(&self) -> std::io::Result<()>;
}
```
- Все секции и поля `#[serde(default)]`: отсутствующая секция или поле берётся из дефолтов, частичный конфиг валиден. `scoring.category_weights` дополняется до полной таблицы SPEC-09 §4.6 и по категориям, и по полям (`irreplaceability`, `authored`, `size_tolerant`).
- Неизвестное поле → `UnknownField` (+ `tracing::warn`), значение игнорируется, файл не переписывается.
- Битый JSON или неверный тип поля → файл переименовывается в `<имя>.bak` (старый `.bak` заменяется), на его место пишутся дефолты, `Corrupt`. Если переименовать файл не удалось, он не трогается, дефолты действуют только в памяти (`Corrupt` без `backup`, T-01-09). Причина неудачного переименования пишется в лог (`warn`), `error` содержит причину отказа от файла. CLI сообщает, что файл оставлен без изменений.
- Файла нет → пишутся дефолты, `Created`. Ошибка записи → `SaveFailed`, программа работает с дефолтами.
- `schema_version`: отсутствует → 1; больше `SCHEMA_VERSION` → дефолты в памяти, файл не трогается, `NewerSchema`; меньше → миграции по порядку над JSON, файл переписывается, `Migrated`; 0 или не число → `Corrupt`.
- `DataDir::locate`: если `exe_dir` не временная папка zip (`is_inside_zip`, `temp_dir` — `%TEMP%`) и в ней можно создать и удалить пробный файл — портативный режим (`<exe_dir>\savekeeper.config.json`, `<exe_dir>\savekeeper-data`). Иначе `<LOCALAPPDATA>\SaveKeeper\savekeeper.config.json` и `<LOCALAPPDATA>\SaveKeeper\savekeeper-data`, `portable = false`. Ни то ни другое → `ConfigError::NoDataDir`.
- Типы значений: `ui.language` = `auto | ru | en`, `ui.theme` = `system | light | dark`, `llm.local.kind` = `ollama | openai_compat`, `llm.cloud.kind` = `anthropic | openai_compat`, `llm.cloud.api_key_source` = `credential_manager | env`, `backup.format` = `zip | dir` (`BackupFormat` из `sk-core::config`, его же использует SPEC-10). `scan.ignored_templates` и `scan.exclude_globs` хранятся строками: одно неверное значение не должно сбрасывать весь конфиг, проверяет потребитель (SPEC-11; для `exclude_globs` — `ExcludeSet::with_user`, SPEC-03 §4.6).

#### 4.8.3 Логирование
- `tracing` с уровнем из `SK_LOG` (по умолчанию `info`), в файл и в `Event::Log` (только `warn+`).
- В логах пути пользователя заменяются на шаблоны (`{HOME}\...`), чтобы логи можно было отправлять в баг-репорты.

```rust
// sk-core::logging
pub struct LogGuard { /* сбрасывает буфер файла при drop */ }
#[derive(thiserror::Error, Debug)]
pub enum LogError { Io(std::io::Error), Filter(String), AlreadyInitialized }
/// Глобальный subscriber: файл <logs_dir>/savekeeper.YYYY-MM-DD.log (7 файлов) + Event::Log (warn+) в events.
pub fn init(logs_dir: &Path, env: &Environment, events: Option<EventSink>) -> Result<LogGuard, LogError>;
/// Каждая паника процесса — строка ERROR в файле лога; прежний обработчик вызывается после.
/// Один раз, сразу после init (SPEC-14 §4.4, T-14-15).
pub fn log_panics(logs_dir: &Path, env: &Environment);
```
- Окно вызывает `init` до создания приложения с `events = None` и `env` из `Environment::detect_user()` (SPEC-14 §4.4, T-14-03).
- Уровень — `SK_LOG` в синтаксисе `EnvFilter` (`info`, `sk_scan=debug`), по умолчанию `info`. Неверное значение → `LogError::Filter`.
- Обезличивание делает писатель, а не вызывающий код: в каждой строке пути `known_folders` (и с префиксом `\\?\`) заменяются на токен (`{APPDATA}`, самый длинный путь первым, без учёта регистра), затем `user_name` и `machine_name` — на `<redacted>` по правилам SPEC-02 §4.2. Полный `redact` не применяется: он удалил бы UUID и хэши, нужные для диагностики.
- `Event::Log.message` проходит то же обезличивание. Оно доступно и другим крейтам: `sk_core::logging::LineRedactor` (`new(&Environment)`, `replace_folders`); `/` и `\` в путях равнозначны.

### 4.9 CLI (`sk-cli`)

```
savekeeper-cli scan [--roots D:\ E:\] [--llm off|local|cloud] [--no-games] [--no-system] [--out report.json] [--pretty]
savekeeper-cli backup --report report.json --to E:\backup [--format zip|dir] [--select default|all|ids.txt] [--encrypt]
savekeeper-cli restore --from <path> [--dry-run] [--strategy skip|overwrite|rename|newer] [--steps files,registry,wifi,programs,drivers] [--verify]
savekeeper-cli rules validate [path...]
savekeeper-cli manifest update [--force]  # --force: без If-None-Match
savekeeper-cli config show|path
savekeeper-cli env                      # вывести Environment (known folders, лаунчеры) — для отладки
savekeeper-cli debug summarize <path> [--pretty]   # FolderSummary папки (SPEC-03 §4.4) как JSON — для отладки
```
Коды выхода: `0` — успех, `1` — ошибка, `2` — отменено, `3` — успех с предупреждениями (есть issues).

`--roots` добавляется к `scan.extra_roots` из конфига, а не заменяет их. Относительный путь разрешается от текущего каталога (`std::path::absolute`); `E:` означает корень диска `E:\`, а не текущую папку на нём. Диски из CLI не выбираются (`drives = None`): внешний диск задаётся корнем.

`backup` (SPEC-10 T-10-14):
- `--to` — существующая папка. В stdout — только путь бэкапа, остальное в stderr.
- Коды: `0` — `Complete`; `3` — `CompleteWithIssues`, предупреждения или оставшаяся незашифрованная копия; `1` — `VerifyFailed` и ошибки; `2` — отменено.
- Файл `ids.txt`: один id на строку, пустые строки и строки с `#` пропускаются, неизвестный id — ошибка.
- Первый Ctrl+C отменяет бэкап, второй завершает программу сразу с кодом `2`; в папке назначения может остаться `.partial`, в data-dir — `backup.tmp*.partial`; сообщение называет обе папки. После этапа `Finish` первый Ctrl+C бэкап не отменяет, CLI сообщает об этом, код выхода — по результату; второй по-прежнему завершает программу с кодом `2`.
- Предупреждения `estimate` до начала бэкапа код выхода не меняют; код `3` дают предупреждения во время бэкапа (`Event::Issue`, `Event::Log` уровня warn и выше).
- `backup.encrypt = true` в конфиге действует и без `--encrypt`.
- Пароль: в консоли — скрытый ввод дважды: целая строка (`sk-core::win::hidden_input`, `ReadConsoleW` с выключенным эхом), режим консоли восстанавливается и при Ctrl+C. Строка с управляющими символами (в т.ч. Tab), U+FFFD или длиннее 16 000 символов отклоняется, а не исправляется. Вне Windows пароль — только через stdin. Из stdin — одна строка UTF-8 без перевода строки, BOM отклоняется. Windows PowerShell 5 при передаче через конвейер заменяет нелатинские символы на `?`: об этом говорит `--help`, а если в пароле из stdin есть `??`, CLI предупреждает в stderr. Пробел в начале или в конце такого пароля сохраняется, CLI о нём тоже предупреждает.

`restore` (SPEC-13 T-13-08):
- По умолчанию — только шаг `files` со стратегией `skip`: ничего существующего не меняется и ни одна программа не запускается. Реестр, Wi-Fi, программы и драйверы восстанавливаются, только если названы в `--steps`; что ещё есть в бэкапе, CLI перечисляет. Стратегия на реестр не действует.
- `--dry-run` печатает план в stdout: куда идёт каждая находка, конфликты (первые 20 на находку), предупреждения, что вернуть нельзя и почему, что в бэкапе остаётся пользователю (`hosts`, git bundle, шрифты…). Последнее — только то, что по манифесту действительно сохранено; сохранённое частично и отсутствующее — отдельными списками с причиной. С `--verify` эти файлы тоже сверяются по blake3, повреждённые названы, и код выхода — `3` (решено 2026-12-29), при `--dry-run` и при настоящем запуске. Ничего не создаётся, в том числе data-dir и лог; блокировка §4.10 не берётся.
- Без `--dry-run` план и итог идут в stderr, в stdout — путь отчёта (`restores/<id>.json`), по строке на проход.
- `programs`: после списка пакетов CLI спрашивает в консоли, ответ `yes` — согласие с лицензиями (FR-13-10). Нет консоли → ошибка до любых изменений; ключа «без вопросов» нет. Любой другой ответ → код `2`, остальные шаги не идут. С другими шагами — два прохода и два отчёта: сначала программы, затем новый план (FR-13-18) и остальное.
- `drivers`: согласие — сам шаг в `--steps` и запрос UAC.
- Пароль зашифрованного бэкапа спрашивается один раз скрытым вводом (до трёх попыток) или читается из stdin; минимальная длина не проверяется.
- Коды: `0` — сделано всё, что просили; `3` — что-то не восстановлено: `not_restored`, ошибки, шаг `failed`/`unavailable`/`elevation_denied`, файлы без времени или атрибутов, при `overwrite`/`rename` — файлы, место которых занято папкой или ссылкой, находка сохранена в бэкапе не полностью, бэкап `incomplete`/`verify_failed`, с `--verify` — повреждённые файлы экспортов, которые не восстанавливает ни один шаг; `1` — ошибка или прерванное восстановление (`interrupted`); `2` — отменено. `not_saved` с причиной `unavailable`, файлы, оставленные стратегией `skip` или `newer`, ссылки, программы «установить вручную» и нужная перезагрузка код не меняют. У `--dry-run` те же правила по плану, а также `3` при запущенной программе и нехватке места.
- Первый Ctrl+C отменяет (отчёт пишется), второй завершает сразу с кодом `2`, CLI называет папку журнала. Отката в CLI нет: итог говорит, где журнал и что можно вернуть. «Ничего не изменено» пишется, только если в журнале нет записей `pending` и `done` об изменениях; журнал не читается → «неизвестно».
- Закрытый stdout или stderr не прерывает восстановление и не меняет код выхода.
- Управляющие символы и знаки направления текста из бэкапа печатаются как U+FFFD.

Скрытый режим `savekeeper-cli --elevated-helper <task.json> --pipe <name>` — elevation-хелпер (SPEC-14 §4.5). В `--help` не показывается, коды выхода — по SPEC-14, блокировка §4.10 не берётся.

`debug summarize` только читает (P1): `env = Environment::detect()`, `fs = RealFs::new(&env)`, `SummaryOptions::new(Arc::new(ExcludeSet::with_user(&env, &config.scan.exclude_globs)))`, остальные поля по умолчанию. Если глобы не разбираются — предупреждение в stderr и `ExcludeSet::builtin(&env)`, как в фазе `Measure`. Относительный `<path>` разрешается от текущего каталога (`std::path::absolute`). Вывод — JSON `FolderSummary` в stdout, компактный, с `--pretty` — с отступами. Коды: `0` — успех (в т.ч. `truncated = true`); `1` — `NotFound`, путь — файл (`FsError::Io`), прочая `FsError`; `2` — Ctrl+C (`Cancelled`). Лог не пишется, блокировка §4.10 не берётся.

`manifest update` — `ManifestStore::update(force)` (SPEC-05 §4.1) с `games.manifest_url` из конфига, в обход `auto_update` и интервала. Коды: `0` — `Updated` (stdout `manifest updated: N games`) или `NotModified` (`manifest is up to date`); `3` — то же, но `take_issues()` непуст (например, не сохранились etag/индекс; issues — предупреждениями в stderr); `1` — `Failed` (stderr: причина и источник, который используют сканы — кэш или снапшот с датой) или `GamesError::Io`; `2` — Ctrl+C. `env` дополнительно выводит поле `manifest` { source: downloaded|cache|embedded, snapshot_date, etag, fetched_at (RFC 3339), games } по `ManifestStore::load(false)` (без сети); манифест не загрузился — `manifest: null`, предупреждение, код 3. Обе команды пишут только в `savekeeper-data/cache`, лог не пишется, блокировка §4.10 не берётся.

### 4.10 Единственный экземпляр (`sk-core::win::single_instance`)

Модуль доступен на всех ОС; вне Windows `acquire()` всегда возвращает `Ok` (заглушка).

```rust
pub const MUTEX_NAME: &str = r"Global\SaveKeeperSingleton";
#[must_use] pub struct InstanceGuard;   // Send + Sync; Drop освобождает блокировку
#[derive(thiserror::Error, Debug)]
pub enum SingleInstanceError { AlreadyRunning, Os { code: i32 } }
pub fn acquire() -> Result<InstanceGuard, SingleInstanceError>;
```

- Блокировка — это сам факт существования мьютекса (`CreateMutexW(None, false, MUTEX_NAME)`), владеть им не нужно. Поэтому при завершении или падении процесса Windows снимает её сама.
- `ERROR_ALREADY_EXISTS` → `AlreadyRunning`. `ERROR_ACCESS_DENIED` (мьютекс другого пользователя или процесса с повышенными правами) → тоже `AlreadyRunning`. Любая другая ошибка → `Os`.
- Кто берёт блокировку: CLI — `backup` и `restore` без `--dry-run` (`AlreadyRunning` → код 1); GUI — при старте на всё время жизни (SPEC-11 §4.9). `scan`, `env`, `config` блокировку не берут.

## 5. Ошибки и граничные случаи

| Ситуация | Поведение |
|---|---|
| Коллектор паникует | `catch_unwind` в `spawn_blocking`/`JoinError::is_panic` → `ScanIssue { severity: Error, source: collector_id }`. Скан продолжается. |
| Папка exe только для чтения (запуск с CD или защищённой флешки) | Fallback data-dir (FR-01-05) + предупреждение в UI. |
| Запуск без прав администратора (норма) | Экспорты, требующие админа, помечаются `requires_elevation` (SPEC-06). |
| Два экземпляра программы | Именованный мьютекс `Global\SaveKeeperSingleton`. Второй экземпляр активирует окно первого (GUI) или завершается с ошибкой (CLI в режиме backup). |

## 6. Тестирование

- Unit: `Config` load/migrate/битый JSON, `ThrottledSink`, `PathSet` (покрытие путей).
- Интеграционный: `ScanPipeline` с фейковыми коллекторами (успех, ошибка, паника, долгий с отменой) → проверка событий и `ScanReport`.
- CLI: `assert_cmd` на `scan --out` с фикстурой ФС (SPEC-12).

## 7. Задачи

- [x] **T-01-01** — Создать workspace: корневой `Cargo.toml`, `rust-toolchain.toml`, пустые крейты из `crates/` (§4.1): библиотеки с `lib.rs`, `sk-cli` — бинарник `savekeeper-cli` с `main.rs` (`xtask/` создаётся в T-12-01, `app/` — в SPEC-11), общие `[workspace.dependencies]` и `[workspace.lints]`. *Готово, когда:* `cargo build --workspace` проходит.
- [x] **T-01-02** — `sk-core::events`: `Event`, `ScanPhase`, `EventSink`, `ThrottledSink`. *Зависит:* T-01-01, T-02-01. *Готово, когда:* тест троттлинга (1000 событий за 100 мс → ≤ 2 доставлено + последнее).
- [x] **T-01-03** — `sk-core::collector`: `Collector`, `PostCollector`, `CollectContext`, `CollectOutput`, `PriorResults` (использует `PathSet` из `sk-core::path`, реализован в T-02-02). *Зависит:* T-01-02, T-01-04, T-02-01, T-02-02, T-02-05, T-03-01 (трейт `FsScanner` в `sk-core::fs`). *Готово, когда:* тест: фейковые `Collector` и `PostCollector` — `claimed_paths` первого собираются в `PathSet` и доходят до второго через `PriorResults` (тесты самого `PathSet` — в T-02-02).
- [x] **T-01-04** — `sk-core::config`: схема §4.8.2 со всеми секциями (поля и дефолты из SPEC-07 §4.9, SPEC-08 §4.4, SPEC-09 §4.1/§4.6, SPEC-10, SPEC-14), `load_or_default`, миграции, поиск data-dir (портативный или fallback). *Зависит:* T-02-01 (`Category`, `LlmMode`). *Готово, когда:* unit-тесты из §6 и insta-снапшот конфига по умолчанию (SPEC-12 §4.4).
- [x] **T-01-05** — Логирование: инициализация `tracing` в файл с ротацией и обезличиванием путей. *Зависит:* T-02-04.
- [x] **T-01-06** — `sk-engine::ScanPipeline` с фазами §4.4, параллельным запуском коллекторов, изоляцией паник, отменой. *Зависит:* T-01-02, T-01-03. *Готово, когда:* интеграционный тест с фейковыми коллекторами.
- [x] **T-01-07** — `sk-cli`: команды `scan`, `env`, `config` (остальные как заглушки `unimplemented` с понятным сообщением). *Зависит:* T-01-06.
- [x] **T-01-08** — Singleton-мьютекс (`sk-core::win::single_instance`). *Готово, когда:* ручной тест: второй запуск CLI с `backup` завершается кодом 1.
- [x] **T-01-09** — `Config::load_or_default` не перезаписывает битый файл, который не удалось переименовать (SPEC-01 §4.8.2). *Зависит:* T-01-06. *Готово, когда:* тест: `.bak` занят каталогом, файл после загрузки не изменился.
- [x] **T-01-10** — `sk_engine::journal`: виды, разделы, поиск находки по пути; тексты сообщений из SPEC-11 §4.17 (ru, en). *Зависит:* T-01-06. *Готово, когда:* тест проходит по каждой строке таблиц SPEC-11 §4.17, у каждого ключа из них есть текст ru и en.
- [x] **T-01-11** — `KeepAwake` на время скана (§4.4). *Зависит:* T-01-06, T-02-13. *Готово, когда:* тест: запрос есть во время фаз, снят на время `confirm`, после скана, отмены и ошибки; ошибка запроса скан не прерывает.

## 8. Критерии приёмки

- [x] Структура репозитория соответствует §4.1, граф зависимостей крейтов соответствует §4.2 (проверяется `cargo tree` в CI, SPEC-12).
- [x] `savekeeper-cli scan --out r.json` на Windows создаёт валидный `ScanReport` (пустой, если коллекторы ещё не реализованы).
- [x] Отмена (Ctrl+C в CLI) завершает процесс за ≤ 1 с с кодом 2. *Принято по тесту `interrupt_cancels_quickly` (sk-cli); ручная проверка на реальном скане — в SPEC-04 T-04-07.*

## 9. Открытые вопросы

- ~~Кэш LLM: SQLite или JSONL?~~ **Решено в SPEC-08:** JSONL.
- Нужен ли `sk-engine` отдельно от `sk-core`, или объединить? Пока оставляем отдельно, чтобы `sk-core` не тянул все фичи.
