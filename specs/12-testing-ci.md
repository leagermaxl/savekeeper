# SPEC-12: Тестирование и CI

| Поле | Значение |
|---|---|
| ID | SPEC-12 |
| Статус | in-progress |
| Фаза | P0 (сквозная, дополняется в каждой фазе) |
| Крейт(ы) | все, `fixtures/`, `xtask/`, `.github/workflows/` |
| Зависит от | SPEC-00, SPEC-01, SPEC-02 |
| Используется в | все спеки (§6 «Тестирование» каждой спеки опирается на эту) |
| Последнее изменение | 2026-12-27 (FR-12-01, FR-12-06, §4.8, §5, §8: тесты в CI только на Windows, job `test` на Ubuntu убран); 2026-12-26 (§4.8: `--locked` и bash в `build-windows` — T-12-10); 2026-12-26 (§4.8, §4.9, T-12-09: генератор `bindings.ts` — тест `savekeeper-app`, SPEC-11 T-11-02); 2026-12-26 (T-12-04: исключение лицензии для `target-lexicon` — SPEC-11 T-11-01); 2026-12-25 (`i18n-check`: таблица видов Журнала, T-12-09 — SPEC-11 §4.17); 2026-12-25 (§4.2: `is_manual_profile`, `ExpectedFinding`, `expected_findings`; §4.3: ключи `repeat_dirs`, `non_utf8`, `manual`, формат `expected/*.findings.yaml` и `known_gap`, тест recall — T-12-07); 2026-12-25 (§4.9: команда `bump` — SPEC-14 T-14-04); 2026-10-19 (§4.5: eval-набор — `fixtures/llm-eval/*.json` из SPEC-08 T-08-14); 2026-10-10 (§4.2: `RegTestKey::set_raw_value` — SPEC-02 T-02-11); 2026-10-04 (§4.3: маркеры `cargo xtask fixtures` и кэша фикстур, вывод в CI — исправление падения CI); 2026-10-03 (§4.3: образец `samples/epic` — T-05-04; T-04-11: проверки xtask i18n-check; T-05-01: API разбора манифеста, конкретные типы, параллельный разбор, бенч; §4.3: фикстура `samples/ludusavi/manifest-sample.yaml`); 2026-10-02 (§4.2: `mem_fixture`; §4.3: фикстуры `fixtures/fs/` для `MemFs` и их ключи; §4.2: `materialize_profile`; §4.3: ключи `git.unpushed`, `attrs: system`, правила `size`/`sample`/`launchers`, повторяемый `--profile`, ключ кэша, `samples/dev/node.gitignore`; §4.6: исключение `xtask` для `sk-testkit`; §4.2: `UnboundedReceiver` в `collect_ctx`/`drain_events`, API `RegTestKey` и `REG_TEST_PARENT`; §7: граница T-12-05/T-12-06 по ключам формата фикстур и кэшу; 2026-10-01: §4.4: снапшот TS-деклараций вместо JSON Schema для SPEC-02; §4.8: Node 24 LTS; §4.2: состав `sk-testkit`, `collect_ctx` со сканером, правило unit-тестов; §4.5: `MockClassifier` в `sk-llm`; §4.6: транзитивные рёбра, `xtask`; зависимости T-12-02/04/05/06; §4.8: MSRV 1.93) |

## 1. Цель

Общая стратегия тестирования: как тестировать Windows-специфичную программу, разрабатывая
преимущественно кроссплатформенный код. Как устроены фикстуры, снапшоты, eval LLM и e2e GUI.
Какие проверки выполняет CI на каждый PR. Спеки фич описывают *что* тестировать,
эта спека — *как* и *где*.

## 2. Область

### 2.1 Входит
- Пирамида тестов и соглашения по размещению.
- Генератор фикстур ФС и формат описания фикстур.
- Snapshot-тесты (`insta`).
- Windows-интеграционные тесты, в т.ч. требующие админа.
- Eval-набор для LLM-классификатора (моки + опциональный прогон реальной модели).
- E2E smoke GUI через `tauri-driver` (WebDriver).
- CI GitHub Actions: матрица, шаги, кэши, проверки архитектуры.
- Ручной чек-лист приёмки на эталонной машине.

### 2.2 Не входит
- Релизный pipeline: SPEC-14 §4.7.
- Бенчмарки производительности как CI-гейт (только ручные `cargo bench` в P1). См. §9.

## 3. Требования

### 3.1 Функциональные
- **FR-12-01** — Каждый крейт, кроме `sk-cli`, имеет unit-тесты, которые не зависят от состояния реальной Windows-среды, за счёт `Environment::fake` (SPEC-02 §3.3) и фейкового `FsScanner` (SPEC-03 §4.1). В CI тесты выполняются только на Windows; прохождение на Linux и macOS не гарантируется.
- **FR-12-02** — Windows-специфичные тесты помечены `#[cfg(windows)]` и живут в `tests/win_*.rs` или модулях `win::tests`. Требующие прав администратора или изменяющие систему дополнительно помечены `#[ignore = "admin"]`/`#[ignore = "manual"]`.
- **FR-12-03** — Фикстуры ФС генерируются детерминированно из YAML-описаний командой `cargo xtask fixtures`. Бинарные фикстуры в git не хранятся (кроме ≤ 100 КБ образцов форматов: `.vdf`, `.acf`, `.reg`).
- **FR-12-04** — JSON-контракты (`ScanReport`, `Finding`, `BackupManifest`, конфиг) покрыты `insta`-снапшотами. Изменение контракта видно в PR как дифф `.snap`.
- **FR-12-05** — LLM тестируется без сети: `MockClassifier` и `ReplayProvider` (воспроизведение записанных ответов). Реальная модель — только вручную (`cargo xtask llm-eval --provider ollama`).
- **FR-12-06** — CI на каждый PR и push в `main`: fmt, clippy, тесты (Windows), cargo-deny, проверка графа крейтов, фронтенд lint/typecheck/test, актуальность `bindings.ts`, сборка release-exe (Windows).
- **FR-12-07** — E2E smoke GUI запускается в CI на Windows (nightly и по метке PR `e2e`), не на каждый push.

### 3.2 Нефункциональные
- **NFR-12-01** — Полный CI на PR ≤ 20 мин (с кэшем).
- **NFR-12-02** — Unit-тесты workspace локально ≤ 60 с.
- **NFR-12-03** — Тесты не зависят от порядка и могут идти параллельно: каждый использует собственный `tempfile::TempDir`. Глобальных путей нет.
- **NFR-12-04** — Тесты никогда не пишут в реальный профиль пользователя. Исключение — Windows-интеграционные тесты, которые используют ключи реестра `HKCU\Software\SaveKeeperTest\<uuid>` и удаляют их в `Drop`-guard.

## 4. Дизайн

### 4.1 Пирамида и размещение

| Уровень | Где | Что | Запуск |
|---|---|---|---|
| Unit | `src/**` `#[cfg(test)] mod tests` | Чистые функции, парсеры, алгоритмы | везде |
| Snapshot | `tests/snapshots/*.snap` | JSON-контракты, `report.html`, промпты LLM | везде |
| Интеграционный (кросс) | `crates/*/tests/*.rs` | Коллектор / бэкап на фикстуре ФС | везде |
| Интеграционный (Windows) | `crates/*/tests/win_*.rs` | Known Folders, реестр, RM API, `reg.exe`, `winget` | windows |
| Admin/manual | те же файлы, `#[ignore]` | драйверы, VSS, UAC | вручную: `cargo test -- --ignored` |
| Pipeline | `crates/sk-engine/tests/` | Полный скан фикстуры `fixtures/profiles/gamer` | везде |
| CLI | `crates/sk-cli/tests/` (`assert_cmd`, `predicates`) | `scan --out`, `backup`, коды выхода | везде |
| Фронт | `app/src/**/*.test.ts(x)` (vitest) | дерево, фильтры, форматирование, i18n | везде |
| E2E GUI | `app/e2e/` (WebdriverIO + tauri-driver) | smoke-сценарий | windows (nightly) |
| LLM eval | `crates/sk-llm/eval/` | качество классификации | вручную |

### 4.2 Общие тестовые утилиты — крейт `sk-testkit`
Dev-dependency для всех крейтов (не входит в релиз; правило графа §4.6 это разрешает).
Сам зависит только от `sk-core` и `sk-scan` (SPEC-01 §4.2). Фейки живут рядом со своими трейтами:
`MemFs` в `sk-scan` (SPEC-03 §4.1), `MockClassifier` в `sk-llm` под feature `mock` (SPEC-08 §4.2.4).
Unit-тесты (`src/**`) крейтов `sk-core` и `sk-scan` не используют `sk-testkit`: в них была бы вторая
копия крейта, и типы не совпали бы. `sk-testkit` в этих крейтах подключается только в `tests/`.

```rust
// sk-testkit
pub struct FakeProfile { pub root: TempDir, pub env: Environment }

impl FakeProfile {
    /// Разворачивает фикстуру fixtures/profiles/<name>.yaml во временную папку и строит Environment::fake(root).
    pub fn load(name: &str) -> Self;
    pub fn path(&self, template: &str) -> PathBuf;             // "{APPDATA}\\Foo" → абсолютный путь внутри root
    pub fn write(&self, template: &str, content: impl AsRef<[u8]>);
    pub fn set_mtime(&self, template: &str, t: OffsetDateTime);
}

/// Контекст коллектора над профилем + приёмник событий для проверок. Сканер передаётся явно (MemFs или RealFs).
pub fn collect_ctx(profile: &FakeProfile, config: Config, scanner: Arc<dyn FsScanner>) -> (CollectContext, UnboundedReceiver<Event>); // tokio::sync::mpsc, пара EventSink (SPEC-01 §4.5); новый CancellationToken
pub fn drain_events(rx: &mut UnboundedReceiver<Event>) -> Vec<Event>; // уже пришедшие события, без ожидания (try_recv)
pub fn tree_hash(dir: &Path) -> BTreeMap<String, String>;   // относительный путь → blake3 (сравнение деревьев в тестах бэкапа)
pub struct RegTestKey { /* HKCU\Software\SaveKeeperTest\<uuid>, удаляется вместе с подключами в Drop */ } // #[cfg(windows)]: new()/Default, key() -> &winreg::RegKey, subkey() (относительно HKCU), path() ("HKCU\…" для reg.exe), set_raw_value(name, kind: u32, bytes) (значение любого типа `REG_*` ≤ 11; паника при другом типе или ошибке записи)
pub const REG_TEST_PARENT: &str = r"Software\SaveKeeperTest"; // #[cfg(windows)]

/// Общий материализатор §4.3: пишет профиль fixtures/profiles/<name>.yaml в пустой dest через кэш target/fixtures-cache.
/// Используется FakeProfile::load и `cargo xtask fixtures`. Ошибка — текст (dev-only крейт).
pub fn materialize_profile(name: &str, dest: &Path) -> Result<Environment, String>;

/// Загружает fixtures/fs/<name>.yaml в память, без записи на диск (§4.3 «Фикстуры fixtures/fs»).
/// Шаблоны разрешаются через Environment::fake(root) + known_folders/launchers, как в materialize_profile.
/// Паникует с текстом ошибки, как FakeProfile::load.
pub fn mem_fixture(name: &str, root: &Path) -> (MemFs, Environment);

pub fn is_manual_profile(name: &str) -> Result<bool, String>; // ключ `manual` профиля (§4.3)

/// Запись fixtures/expected/<name>.findings.yaml (§4.3).
pub struct ExpectedFinding { pub path: PathTemplate, pub category: Category, pub app: Option<String>, pub known_gap: Option<String> }
impl ExpectedFinding { pub fn matches(&self, finding: &Finding) -> bool; } // шаблон, category и app.id; include/exclude не сравниваются
pub fn expected_findings(name: &str) -> Vec<ExpectedFinding>; // паникует с текстом ошибки
```

### 4.3 Фикстуры ФС

```
fixtures/
├── profiles/                 # описания «профилей пользователя»
│   ├── empty.yaml
│   ├── gamer.yaml            # Steam + 5 игр (Unity LocalLow, Unreal SaveGames, Documents\My Games, Saved Games), Discord, OBS
│   ├── developer.yaml        # .ssh, .gitconfig, VS Code, JetBrains, 3 git-репо (clean / dirty / unpushed), node_modules
│   ├── office.yaml           # документы вне Documents, OneDrive-перенаправление, Outlook .pst
│   ├── messy.yaml            # 200 неизвестных AppData-папок, кэши, длинные пути, кириллица, пробелы, non-UTF8 (только Linux)
│   └── huge.yaml             # генеративный: 1 млн файлов (для ручных бенчей, #[ignore])
├── fs/                       # деревья для MemFs (SPEC-03 §4.1), без диска: electron-app.yaml, unity-locallow.yaml, …; подпапки по спекам (heuristics/)
├── samples/                  # маленькие реальные образцы форматов
│   ├── steam/libraryfolders.vdf, loginusers.vdf, appmanifest_1245620.acf
│   ├── epic/<guid>.item          # манифест установленной игры Epic (SPEC-05 §4.4)
│   ├── ludusavi/manifest-mini.yaml   # 20 игр из реального манифеста
│   ├── ludusavi/manifest-sample.yaml # рукописный образец: все поля и варианты модели SPEC-05 §4.2, игнорируемые поля, Unicode-имена
│   ├── reg/putty-sessions.reg
│   └── dev/node.gitignore    # .gitignore репозитория dirty-app в developer.yaml
└── expected/                 # ожидаемые находки: <profile>.findings.yaml (id шаблона, category, app.id)
```

Формат описания профиля:
```yaml
# fixtures/profiles/gamer.yaml
known_folders:                     # переопределения относительно root (по умолчанию стандартная раскладка)
  DOCUMENTS: "OneDrive/Documents"  # эмуляция перенаправления
launchers:
  steam: { root: "Program Files (x86)/Steam", users: ["12345678"] }
tree:
  - path: "{APPDATA}/EldenRing/76561198000000000/ER0000.sl2"
    size: 28311552                  # генерируется детерминированный псевдослучайный контент (seed = path)
    mtime: "-1d"                    # относительные даты от «сейчас» теста
  - path: "{LOCALLOW}/Team Cherry/Hollow Knight/user1.dat"
    size: 12 KiB
  - path: "{LOCALAPPDATA}/discord/Cache/Cache_Data/f_000001"
    size: 1 MiB
    repeat: 500                     # f_000001..f_000500
  - path: "{HOME}/Projects/app/.git"
    git: { commits: 3, dirty: true, remote: null, unpushed: 0 }   # генератор создаёт настоящий git-репо через gix
  - path: "{STEAM}/config/libraryfolders.vdf"
    sample: "steam/libraryfolders.vdf"
```
- `git: { commits, dirty, remote, unpushed }`: `unpushed` — сколько последних коммитов нет в `origin/main` (≤ `commits`, требует `remote`; при `unpushed = commits` у ветки нет upstream). `path` оканчивается на `.git`; `git` не сочетается с `size`/`sample`/`mtime`/`repeat`/`attrs`.
- `size` и `sample` взаимоисключающие; `sample` — относительный путь внутри `fixtures/samples`.
- `repeat_dirs: N` — N копий папки: увеличивается последнее число в папочной части пути; вместе с `repeat` каждая папка получает все файлы. Не сочетается с `git`.
- `non_utf8: true` — в имя файла перед расширением добавляется байт `0xFF`; файл создаётся только на Linux. Не сочетается с `git` и `dir`, в `fixtures/fs` запрещён.
- `manual: true` (верхний уровень, `huge`) — профиль только для ручных бенчей: `cargo xtask fixtures` без `--profile` его пропускает, `FakeProfile::load` паникует, кэш не используется, на диске `C:` — ошибка, существующая папка не перезаписывается.
- `launchers.<id>: { root?: путь от root, users: [...] }`; для `steam` `users` — id3, `alt_id` (id64) вычисляется.
- `cargo xtask fixtures [--profile gamer]... [--out target/fixtures]` материализует профили; `--profile` можно повторять, без него — все профили, кроме `manual`. `FakeProfile::load` делает то же в `TempDir` через `materialize_profile` (с кэшем в `target/fixtures-cache`, копированием). Ключ кэша — хэш версии генератора, YAML профиля и использованных `samples`. `cargo xtask fixtures` пишет в `--out` маркер `.savekeeper-fixtures`; непустая папка без маркера — ошибка, а папка, в которой только пустые подпапки, считается пустой (так CI-кэш `target/` восстанавливает прежний вывод). В CI вывод идёт в `${{ runner.temp }}/fixtures`. Запись кэша — папка `target/fixtures-cache/<name>-<key>` с профилем в `tree/` и маркером `.complete`, который пишется до атомарного переименования; запись без маркера не используется и не удаляется — берётся первая полная или первая свободная из `<name>-<key>-1`, `-2`, …
- На Windows генератор выставляет атрибуты, если они указаны в YAML (`attrs: [hidden, readonly, system]`).

**Фикстуры `fixtures/fs/*.yaml`.** Формат тот же, что у профилей (`known_folders`, `launchers`, `tree` с `path`/`size`/`mtime`/`repeat`/`attrs`, те же правила). Загружаются в `MemFs` функцией `mem_fixture` (§4.2), без записи на диск.
- Запрещены (ошибка): `git`, `sample`.
- Разрешены только здесь: `content: "<utf-8 текст>"` (исключает `size`; размер — длина в байтах), `dir: true` (пустая папка, без других ключей содержимого), `reparse: symlink|junction|cloud_placeholder|app_exec_link|<u32 tag>`, `locked: true`, `cloud_only: true`. Материализатор профилей может принимать `content` и `dir`; `reparse`/`locked`/`cloud_only` в профилях — ошибка.
- Файл, заданный только `size`, читается как нули. Без `mtime` время — момент загрузки (в снапшотах `mtime` редактируется, §4.4).
- `expected/*.findings.yaml` — «золотые» ожидания для pipeline-тестов: тест проверяет, что каждая ожидаемая находка присутствует (recall), и выводит список лишних (без падения, как warning в отчёте теста). Тест — `crates/sk-engine/tests/recall.rs`.
- Формат `expected/<profile>.findings.yaml`: `findings: [{ path, category, app?, known_gap? }]`; `path` — шаблон корня `FileSet` или файла, без `app` приложение не проверяется. Ожидания пишутся по спекам и пользе для пользователя, а не по выводу программы. `known_gap: "<причина>"` — находка нужна, но пока не выдаётся: входит в recall как пропуск, тест не роняет; если нашлась — тест падает, пока ключ не убран. В `gamer` и `developer` запрещён (§8).

### 4.4 Snapshot-тесты
- `insta` с `json`/`yaml`-снапшотами, `redactions` для недетерминированных полей: `scan_id`, `*_at`, `app_version`, `mtime`, абсолютные пути (`[root]`).
- Обновление: `cargo insta review`. В CI `INSTA_UPDATE=no`, так что несовпадение роняет тест.
- Что обязательно покрыть снапшотами: TS-декларации типов (`specta-typescript`, SPEC-02 T-02-09) и пример `ScanReport`/`Finding` (SPEC-02), `Config` по умолчанию (SPEC-01), `BackupManifest` (SPEC-10), промпт и JSON Schema ответа LLM (SPEC-08), `report.html` фикстуры (SPEC-10).

### 4.5 LLM: моки и eval
- `MockClassifier` (в `sk-llm`, feature `mock`, SPEC-08 §4.2.4): правила «шаблон пути → Classification», по умолчанию `Unknown`. Используется во всех тестах pipeline.
- `ReplayProvider` (в `sk-llm`, feature `replay`): читает `eval/cassettes/<provider>-<model>.jsonl` (запрос-хэш → ответ). Проверяет парсинг, ретраи, кэш без сети.
- Eval-набор — `fixtures/llm-eval/*.json` (SPEC-08 §6.3, T-08-14): ≥ 150 размеченных `FolderSummary` с полями `expected_category`, `acceptable_categories`, опционально `expected_app`, `must_not`, `trap`. `xtask llm-eval` переиспользует код `crates/sk-llm/examples/eval`.
- `cargo xtask llm-eval --provider ollama|anthropic|openai-compat --model <m> [--record]`:
  - метрики: accuracy по категории, macro-F1, доля «опасных ошибок» (незаменимое → `Cache`/`Reinstallable`), средняя латентность, стоимость (для облака);
  - `--record` пишет кассету для `ReplayProvider`;
  - результат в `target/llm-eval/<date>-<model>.md`.
- Порог приёмки для модели по умолчанию (SPEC-08): accuracy ≥ 0.8, опасные ошибки ≤ 3%.

### 4.6 Проверка архитектуры (граф крейтов)
`cargo xtask check-deps` на базе `cargo metadata --format-version 1`:
- разрешённые рёбра между крейтами workspace — граф SPEC-01 §4.2 с транзитивным замыканием, плюс `sk-testkit → sk-core, sk-scan`; `xtask` может зависеть от любых крейтов (таблица в `xtask/src/deps_rules.rs`);
- `sk-testkit` разрешён только как `dev-dependency` (исключение — `xtask`), от `xtask` не зависит никто;
- крейт workspace, которого нет в таблице, — ошибка (новый крейт требует правки SPEC-01 §4.2);
- `reqwest` (сеть) разрешён только в `sk-llm`, `sk-games` (NFR-01-03) и `app/src-tauri` (проверка обновлений SPEC-14, опционально);
- запрещены `openssl-sys` (используем `rustls`) и дубли крупных зависимостей (`windows` — одна мажорная версия).
Нарушение выводит ребро и правило, CI падает.

### 4.7 E2E GUI
- `tauri-driver` + `msedgedriver` (версия под WebView2 раннера) + WebdriverIO (`app/e2e/wdio.conf.ts`).
- Приложение собирается с feature `e2e`. Команды `start_scan` игнорируют реальный профиль и используют `SK_E2E_PROFILE=<path>` (материализованная фикстура `gamer`), бэкап пишется в `SK_E2E_OUT`.
- Сценарий smoke (`app/e2e/smoke.spec.ts`):
  1. окно открылось, язык — en (форсируется `SK_LANG=en`);
  2. «Start scan» → ожидание экрана результатов ≤ 60 с;
  3. в дереве есть «ELDEN RING» и «Hollow Knight», выбраны по умолчанию;
  4. снять Discord cache (если выбран), «Next: backup», задать папку через тестовый хук (`SK_E2E_OUT`, диалог не открывается);
  5. «Start backup» → экран итога со статусом complete;
  6. проверка на ФС: zip существует, `manifest.json` валиден.
- Фича `e2e` не попадает в релизную сборку (проверка в SPEC-14).

### 4.8 CI (GitHub Actions)

`.github/workflows/ci.yml`:

```yaml
on: { pull_request: {}, push: { branches: [main] } }
concurrency: { group: ci-${{ github.ref }}, cancel-in-progress: true }
jobs:
  lint:            # ubuntu-latest
    steps: [checkout, rust-toolchain(stable, rustfmt, clippy), rust-cache,
            "cargo fmt --all --check",
            "cargo xtask check-deps",
            "cargo deny check"]           # EmbarkStudios/cargo-deny-action
  test:
    runs-on: windows-latest   # только Windows: продукт под другие ОС не выпускается
    steps: [checkout, rust-toolchain, rust-cache (key: os + Cargo.lock),
            "cargo clippy --workspace --all-targets --locked -- -D warnings",
            "cargo xtask fixtures",
            "cargo test --workspace --locked"]
    env: { INSTA_UPDATE: "no", RUST_BACKTRACE: "1" }
  msrv:            # ubuntu-latest, toolchain 1.93: cargo check --workspace --exclude savekeeper-app
  frontend:        # ubuntu-latest
    steps: [checkout, pnpm/action-setup, setup-node(24, cache pnpm),
            "pnpm -C app install --frozen-lockfile",
            "pnpm -C app lint", "pnpm -C app typecheck", "pnpm -C app test -- --run",
            "cargo xtask i18n-check"]     # ключи ru/en и аргументы {{…}} совпадают, все message_key из Rust присутствуют, ссылки $t(…) разрешаются (SPEC-11 §4.7), у каждого ключа ScanIssue есть вид в sk_engine::journal (SPEC-11 §4.17)
  build-windows:   # windows-latest, needs: [test, frontend]
    steps: ["pnpm -C app tauri build --no-bundle -- --locked" (shell: bash — PowerShell теряет `--`), upload-artifact(savekeeper.exe, retention 7d)]
```

Уточнение (T-11-02): актуальность `bindings.ts` проверяет тест `committed_file_is_current` в `savekeeper-app` (job `test`, windows-latest), а не job `frontend`: генератору нужны команды Tauri, а на Linux — GTK и WebKit.

`.github/workflows/nightly.yml` (cron `0 3 * * *` + `workflow_dispatch` + PR label `e2e`):
- `e2e-windows`: сборка с `--features e2e`, установка `msedgedriver` под версию WebView2, `cargo install tauri-driver --locked`, `pnpm -C app e2e`.
- `slow-tests`: `cargo test --workspace -- --ignored` **без** admin-тестов (фильтр `--skip admin`), в т.ч. zip64 5 ГиБ (только если на раннере ≥ 15 ГБ свободно).
- `advisories`: `cargo deny check advisories` (падает только nightly, в PR — warning).

Кэши: `Swatinem/rust-cache` (отдельно по os и job), pnpm store, `target/fixtures-cache`.
Секреты в CI: **нет** (LLM eval не выполняется в CI).

### 4.9 `xtask`
Крейт `xtask/` (бинарник, не публикуется): `fixtures`, `check-deps`, `bindings` (экспорт specta, SPEC-02 T-02-09: запускает генератор — тест `savekeeper-app` с `SK_UPDATE_BINDINGS=1`; `xtask` от `savekeeper-app` не зависит), `i18n-check`, `llm-eval`, `dist` и `licenses` (SPEC-14 §4.7), `bump` (SPEC-14 §4.6). Алиас в `.cargo/config.toml`: `xtask = "run -p xtask --"`.

### 4.10 Ручной чек-лист приёмки на эталонной машине (P1 и далее)
Эталонная машина — реальный Windows-ПК разработчика (+ по возможности чистая VM Windows 10 22H2 и Windows 11 с тестовыми данными).
Файл `specs/checklists/reference-machine.md` (создаётся в T-12-08), поля:
1. Составить вручную список «что я обязан сохранить» (≥ 40 пунктов: игры, программы, dev, система) до запуска SaveKeeper.
2. Запустить `savekeeper-cli scan --out ref.json` (без LLM), затем с `--llm local`.
3. Для каждого пункта отметить: найдено / найдено с неверной категорией / не найдено. Метрика P1: recall ≥ 90% (SPEC-00 §6).
4. Отметить ложные «важные» (`default_selected = true`, но это мусор): не более 5% выбранного объёма.
5. Засечь время скана и пиковую память (Диспетчер задач / `Get-Process`), сверить с SPEC-00 P1 и NFR-01-02.
6. Каждый пропуск оформить задачей в правила (SPEC-04) или эвристики (SPEC-07).

## 5. Ошибки и граничные случаи

| Ситуация | Поведение |
|---|---|
| На Linux нет `reg.exe`/`winget` | Соответствующие тесты под `#[cfg(windows)]`, заглушки `sk-system` возвращают `Unavailable`. В CI под Linux проверяется только компиляция (job `msrv`). |
| Флаки из-за mtime-разрешения ФС (FAT/exFAT 2 с) | Фикстуры только на NTFS/ext4 (temp раннера). В сравнениях mtime допуск 2 с. |
| Non-UTF8 имена недоступны на Windows (NTFS — UTF-16, но возможны непарные суррогаты) | Отдельный Windows-тест с непарным суррогатом через `OsString::from_wide`. На Linux — невалидные байты. |
| GitHub windows-latest сменил образ | Фиксировать `windows-2022` для e2e (версия WebView2/Edge driver), `windows-latest` для остального. |
| Тест оставил ключ реестра | `RegTestKey` удаляет в `Drop`. Nightly-джоба в конце проверяет, что `HKCU\Software\SaveKeeperTest` пуст. |

## 6. Тестирование

Эта спека описывает тесты; самопроверка:
- `sk-testkit`: тест, что `FakeProfile::load("gamer")` детерминирован (два раза → одинаковый `tree_hash`).
- `xtask check-deps`: тест на фейковом `cargo metadata` JSON с запрещённым ребром.
- `xtask i18n-check`: тесты с намеренно отсутствующим ключом, с ключом `ScanIssue` без вида в `sk_engine::journal` и с видом без `title` или `hint` (ru, en).

## 7. Задачи

- [x] **T-12-01** — Крейт `xtask` с алиасом, подкоманда-заглушка для каждой команды §4.9. *Зависит:* T-01-01.
- [x] **T-12-02** — CI `ci.yml`: jobs lint, test (win+linux; с 2026-12-27 только win), msrv. *Зависит:* T-12-01, T-12-03 (lint-job вызывает `check-deps`). Шаг `cargo xtask fixtures` подключается в T-12-06, `cargo deny check` — в T-12-04. *Готово, когда:* зелёный прогон на пустом workspace.
- [x] **T-12-03** — `cargo xtask check-deps` по правилам §4.6. *Зависит:* T-12-01. *Готово, когда:* тест с запрещённым ребром.
- [x] **T-12-04** — `deny.toml`: лицензии (allow: MIT, Apache-2.0, BSD-2/3, ISC, Zlib, Unicode-3.0, MPL-2.0), bans, advisories, sources (только crates.io) + шаг `cargo deny check` в lint-job `ci.yml`. Уточнение (T-11-01): `Apache-2.0 WITH LLVM-exception` разрешена только крейту `target-lexicon` — это зависимость сборки GTK под Linux, в релиз она не попадает. *Зависит:* T-12-02.
- [x] **T-12-05** — `sk-testkit`: `FakeProfile` (ключи формата §4.3: `known_folders`, `tree` с `path`/`size`/`mtime`/`repeat`), `collect_ctx`, `drain_events`, `tree_hash`, `RegTestKey` (`MockClassifier` — в SPEC-08 T-08-01). *Зависит:* T-02-05, T-01-03. *Готово, когда:* тест детерминизма на встроенном YAML (две загрузки → одинаковый `tree_hash`).
- [x] **T-12-06** — Генератор фикстур (`cargo xtask fixtures`) + остальные ключи §4.3 (`launchers`, `git`, `sample`, `attrs`) в общем материализаторе + кэш `target/fixtures-cache` в `FakeProfile::load` + профили `empty`, `gamer`, `developer` + `samples/` + шаг `cargo xtask fixtures` в `ci.yml`. *Зависит:* T-12-05, T-12-02. *Готово, когда:* тест детерминизма §6 на `FakeProfile::load("gamer")`.
- [x] **T-12-07** — Профили `office`, `messy`, `huge` + `expected/*.findings.yaml`. *Зависит:* T-12-06, фаза P1.
- [x] **T-12-08** — Ручной чек-лист `specs/checklists/reference-machine.md`. *Зависит:* —.
- [x] **T-12-09** — CI job `frontend` + `xtask i18n-check`, включая таблицу видов Журнала. *Зависит:* T-11-02, T-01-10.
- [x] **T-12-10** — CI job `build-windows` (артефакт exe). *Зависит:* T-11-01.
- [ ] **T-12-11** — E2E: feature `e2e` (`SK_E2E_PROFILE`, `SK_E2E_OUT`, `SK_LANG`), WebdriverIO + tauri-driver, smoke-сценарий §4.7, `nightly.yml`. *Зависит:* T-11-11, T-12-06.
- [ ] **T-12-12** — LLM eval: датасет ≥ 150 примеров, `xtask llm-eval`, `ReplayProvider`-кассеты. *Зависит:* SPEC-08 (провайдеры), T-12-07.

## 8. Критерии приёмки

- [ ] PR с намеренной ошибкой форматирования, clippy-предупреждением, запрещённым ребром крейтов, устаревшим `bindings.ts` или отсутствующим i18n-ключом — каждый падает в CI на соответствующем шаге.
- [ ] `cargo test --workspace` проходит на Windows, а `cargo check` кроссплатформенных крейтов — на Linux (job `msrv`).
- [ ] Pipeline-тест на `gamer` и `developer` показывает recall 100% по `expected/*.findings.yaml` к концу P2.
- [ ] Nightly e2e smoke зелёный 5 прогонов подряд перед релизом v0.1.0.

## 9. Открытые вопросы

- Бенчмарки (`criterion`) скана на `huge` как нерегулярный CI-гейт (раз в неделю, сравнение с baseline)? Предварительно: ручные в P1, автоматизировать при появлении регрессий.
- Self-hosted Windows-раннер для admin-тестов (драйверы, VSS)? Пока ручной прогон перед релизом.
- ~~Предложение к SPEC-01 §4.1: добавить в структуру репозитория `xtask/` и `crates/sk-testkit/` (dev-only), а в §4.2 — правило «`sk-testkit` только как dev-dependency».~~ **Принято** в SPEC-01 §4.1, §4.2.
