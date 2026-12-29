# SPEC-02: Модель данных

| Поле | Значение |
|---|---|
| ID | SPEC-02 |
| Статус | in-progress |
| Фаза | P0 |
| Крейт(ы) | `sk-core` |
| Зависит от | SPEC-00 |
| Используется в | все спеки |
| Последнее изменение | 2026-12-29 (§3.4: `RegistryReader::exact_values` — SPEC-06 T-06-19); 2026-12-29 (§3.4: `ExactKey` — списки имён и значений, SPEC-06 T-06-18); 2026-12-27 (§3.4: `ExactKey` — SPEC-13 T-13-06); 2026-12-27 (§3.7: `remove_open`, применение при восстановлении — SPEC-13 T-13-05); 2026-12-26 (§3.3: `Environment::detect_user()` — SPEC-14 T-14-03); 2026-12-26 (T-02-09: уточнения об экспорте TS-типов); 2026-12-25 (§6: формат `exclude_digest` — T-02-15); 2026-12-25 (§3.9: запрет сна и на время восстановления — SPEC-13 §4.7); 2026-12-25 (§3.9: запрет сна и на время скана — SPEC-11 §4.18); 2026-12-25 (§4.2: `MessageCleaner`, новая T-02-16 — SPEC-11 §4.17); 2026-12-25 (§9: критерий T-02-14 о SID и имени пользователя); 2026-12-25 (§6: `ScanOptionsSnapshot.exclude_digest`, `ScanConfig::exclude_digest`; T-02-15 — SPEC-10 §4.6, SPEC-11 §4.16); 2026-12-25 (§3.3, §3.6, §3.9: уточнения о типах шины, томах на нескольких дисках и `KeepAwake` — T-02-13); 2026-12-25 (§3.3: `owner_tag`; §6: `ScanReport.owner`, `ScanOptionsSnapshot.drives`; T-02-14 — SPEC-11 §4.15); 2026-12-25 (§3.3: `DriveInfo.bus`, `disk_numbers`, публичные `list_drives`, `running_processes`; §3.6: `system_disk`; новый §3.9 — запрет сна; T-02-13 — SPEC-10, SPEC-11 §4.14); 2026-12-24 (§3.7: `rename_new` — SPEC-10 T-10-10); 2026-12-24 (§3.8: уточнения о длинных путях и `RmAppType` — SPEC-10 T-10-06); 2026-12-24 (§3.8: `sk_core::win::restart_manager` — SPEC-10 T-10-06); 2026-11-21 (§3.7: `sk_core::fs::set_attributes` — SPEC-10 T-10-04); 2026-11-21 (§3.6: `sk_core::fs::volume_info` — SPEC-10 T-10-03); 2026-10-17 (§2: `Finding.children` — также альтернативы с тегом `alternative`, SPEC-07 T-07-10); 2026-10-10 (`ScanReport.unknown_summaries` — источник `CollectOutput::unknown_summaries`, SPEC-07 T-07-05); 2026-10-10 (T-02-12: уточнения §3.5 — NotFound, ссылки, папки); 2026-10-10 (§3.5: `sk_core::fs::cloud_state` — проверка cloud-only без скачивания для бэкапа и копирующих экспортёров, задача T-02-12); 2026-10-10 (T-02-11: детали декодирования `values`, FFI в §3.4); 2026-10-10 (§3.4: `RegistryReader::values`, `RegData`, `RegValue`, `MemRegistry::set_value` — сырые значения ключа для sk-system, задача T-02-11); 2026-10-03 (T-02-10: `normalize_key`, корень вне Windows; общий RegistryReader и PathTemplate::specialize в sk-core; §3.2: `specialize`; §3.4: реестр только для чтения; T-04-05: §3.2, §2.7 — специализация мульти-значных токенов в шаблоне находки до расчёта `FindingId`); 2026-10-02 (§4.1: `Marker::ALL`; §6: `from_env`, `from_json`, `ReportError`, правила снапшота окружения; §2.7: API `FindingId::for_target`, уточнения формулы; §4.2: API `sk-core::privacy`, правила замен, `machine_name`; §3.1–§3.3: синтаксис шаблонов, `Token`, `TemplateError`, правила `resolve`/`from_path`, токены `{STORE_GAME_ID}`/`{GAME_DIR_NAME}` в таблице, `Environment.store_packages` для `{PACKAGE:…}`; §3.3: `Environment::known_folder`, `KnownFolder::ALL/token/from_token`; §3.1, §3.3: OneDrive-корни заполняет `detect()`, `EnvError`, раскладка `fake`, правила для дисков и процессов, состав T-02-05; §5: API `sk-core::path` и `PathSet`; §8, T-02-09: снапшот контракта — TS-декларации вместо JSON Schema, `u64` → `number`; T-02-09: `xtask bindings`, зависит от T-11-01; определены `OsInfo`, `KnownFolder`, `DriveSnapshot`, `LauncherSnapshot`, `ScanOptionsSnapshot`, `CollectorToggles`, `LlmMode`; обязательные Known Folders; состав и зависимости T-02-01/05/08) |

## 1. Цель

Единые доменные типы, которыми обмениваются все крейты и UI: находки (`Finding`),
доказательства (`Evidence`), шаблоны путей (`PathTemplate`), окружение (`Environment`),
сводки папок (`FolderSummary`), отчёт скана (`ScanReport`). Изменение этой спеки требует
проверки всех зависимых спек.

## 2. Доменные типы

Все типы: `#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]`,
`#[serde(rename_all = "snake_case")]`. JSON-представление является публичным контрактом
(UI, `scans/*.json`, манифест бэкапа).

### 2.1 Finding

```rust
pub struct Finding {
    pub id: FindingId,                  // §2.7 — стабильный между сканами
    pub target: Target,                 // что сохраняем
    pub category: Category,
    pub app: Option<AppRef>,            // к какому приложению/игре относится
    pub title: String,                  // "Elden Ring — сохранения", "VS Code — настройки"
    pub evidence: Vec<Evidence>,        // ≥ 1 (принцип P3)
    pub stats: Option<TargetStats>,     // заполняется в фазе Measure (SPEC-03)
    pub sensitivity: Sensitivity,
    pub score: Option<Score>,           // заполняется в фазе Score (SPEC-09)
    pub default_selected: bool,         // рекомендация SPEC-09
    pub requires_elevation: bool,       // для бэкапа нужны права админа
    pub tags: Vec<String>,              // свободные метки: "steam", "unity", "cloud-synced"
    pub children: Vec<FindingId>,       // вложенные находки, поглощённые при слиянии (SPEC-09 §merge), а также альтернативы, заданные коллектором (тег `alternative`, SPEC-07 §4.4.4)
    pub notes_key: Option<String>,      // ключ i18n подсказки: «лучше синхронизировать аккаунтом», «пароли DPAPI не переносятся» (SPEC-04)
}
```

### 2.2 Target — что именно сохраняется

```rust
#[serde(tag = "kind")]
pub enum Target {
    /// Набор файлов под корнем.
    FileSet {
        root: PathTemplate,             // §3
        resolved: PathBuf,              // абсолютный путь на текущей машине
        include: Vec<String>,           // glob относительно root; пусто = "**"
        exclude: Vec<String>,           // glob относительно root
    },
    /// Отдельный файл (частый случай для конфигов).
    File { path: PathTemplate, resolved: PathBuf },
    /// Ветка реестра, экспортируется в .reg.
    Registry { hive: RegHive, key: String, recursive: bool },
    /// Результат выполнения экспортёра (winget export, netsh ...). SPEC-06.
    SystemExport { exporter_id: String, params: serde_json::Value },
}

pub enum RegHive { Hkcu, Hklm }         // HKLM — только чтение, для справки (Uninstall и т.п.)
```

### 2.3 Category

```rust
pub enum Category {
    GameSave,          // сохранения игр
    GameConfig,        // настройки и конфиги игр, моды
    AppConfig,         // настройки программ (маленькие, важные)
    AppData,           // данные программ (базы, профили, локальные библиотеки)
    UserFiles,         // документы, медиа, проекты пользователя вне стандартных мест
    DevEnvironment,    // ssh, git, IDE, репозитории, WSL
    Credentials,       // ключи, сертификаты, менеджеры паролей (всегда sensitivity >= High)
    SystemSettings,    // winget, Wi-Fi, драйверы, шрифты, hosts ...
    Reinstallable,     // восстанавливается переустановкой/скачиванием
    Cache,             // кэш, временные файлы, логи
    Unknown,           // не распознано (кандидат для LLM, SPEC-08)
}
```

Для UI у каждой категории есть: ключ i18n, иконка, цвет, вес по умолчанию для скоринга (SPEC-09 §4).

### 2.4 AppRef

```rust
pub struct AppRef {
    pub id: String,                     // нормализованный slug: "elden-ring", "vscode", "obs-studio"
    pub name: String,                   // "ELDEN RING"
    pub kind: AppKind,                  // Game | Application | System | DevTool
    pub source_ids: BTreeMap<String, String>, // {"steam": "1245620", "ludusavi": "ELDEN RING", "winget": "Microsoft.VisualStudioCode"}
    pub installed: Option<bool>,        // установлено ли сейчас (по Uninstall-ключам или лаунчерам)
    pub process_names: Vec<String>,     // lowercase имена exe ("eldenring.exe") — детект запущенных при бэкапе/восстановлении (SPEC-10, SPEC-13)
}
```
Правило нормализации `id`: lowercase, ASCII-транслитерация, `[^a-z0-9]+` → `-`, trim `-`.

### 2.5 Evidence

```rust
pub struct Evidence {
    pub source: EvidenceSource,
    pub message_key: String,            // ключ i18n, например "evidence.rule_match"
    pub message_args: BTreeMap<String, String>, // аргументы для подстановки
    pub confidence: f32,                // 0.0..=1.0
    pub importance: Option<f32>,        // 0.0..=1.0, оценка «насколько больно потерять» от источника (сейчас только LLM, SPEC-08); вход для SPEC-09
}

#[serde(tag = "kind")]
pub enum EvidenceSource {
    Rule { rule_id: String },                          // SPEC-04
    Ludusavi { game: String, manifest_version: String },// SPEC-05
    Launcher { launcher: String },                     // SPEC-05 (steam, epic, gog ...)
    System { exporter_id: String },                    // SPEC-06
    Heuristic { heuristic_id: String },                // SPEC-07
    Llm { provider: String, model: String },           // SPEC-08
    User,                                              // пользователь вручную
}
```
Для LLM `message_key = "evidence.llm"`, а текст объяснения лежит в `message_args["reason"]` (не переводится).

### 2.6 TargetStats, Sensitivity, Score, ScanIssue

```rust
pub struct TargetStats {
    pub total_bytes: u64,
    pub file_count: u64,
    pub dir_count: u64,
    pub newest_mtime: Option<OffsetDateTime>,
    pub oldest_mtime: Option<OffsetDateTime>,
    pub locked_files: u32,               // файлы, которые не удалось открыть на чтение (SPEC-03)
    pub cloud_only_bytes: u64,           // часть total_bytes, лежащая только в облаке (плейсхолдеры OneDrive и т.п., не гидрируются, SPEC-03 FR-03-03)
    pub cloud_only_files: u64,
    pub largest_file_bytes: Option<u64>, // для проверки лимита FAT32 (SPEC-10 FR-10-04)
    pub truncated: bool,                 // обход прерван лимитом или ошибкой
}

pub enum Sensitivity { None, Low, High }  // High: пароли, ключи, токены — предупреждение в UI, шифрование рекомендуется

pub struct Score {
    pub value: f32,                       // 0.0..=1.0
    pub components: BTreeMap<String, f32>,// "irreplaceability", "user_authored", "recency", "size_penalty" ... (SPEC-09)
}

pub struct ScanIssue {
    pub severity: IssueSeverity,          // Info | Warning | Error
    pub source: String,                   // id коллектора/фазы
    pub path: Option<String>,             // обезличенный (шаблон), если есть
    pub message_key: String,
    pub message_args: BTreeMap<String, String>,
}
```

### 2.7 FindingId — стабильный идентификатор

`FindingId(String)` = первые 16 hex-символов `blake3(canonical_key)`, где `canonical_key`:
- `FileSet`/`File`: `"fs:" + lowercase(normalized template string) + "|" + sorted(include).join(",") + "|" + sorted(exclude).join(",")`
- `Registry`: `"reg:" + hive + "\" + lowercase(key)`
- `SystemExport`: `"sys:" + exporter_id + "|" + canonical_json(params)`

Используем шаблон, а не resolved-путь, поэтому id совпадает на разных машинах и у разных
пользователей. Это нужно для SPEC-13 (restore) и для сравнения сканов. Мульти-значные токены
(`{DRIVE:*}`, `{STEAM_USERID}`, сегменты `*` `glob_root`) в шаблоне находки специализированы до
расчёта id (§3.2), `{PACKAGE:name}` — нет.

```rust
impl FindingId {
    pub fn for_target(target: &Target) -> FindingId;   // по формуле выше
    pub fn as_str(&self) -> &str;
}
```
- `File` использует ту же формулу с пустыми `include`/`exclude`: `"fs:" + шаблон + "||"`.
- `hive` — имя из JSON (`hkcu`, `hklm`). `lowercase` — Unicode `to_lowercase`.
- `canonical_json` — компактный JSON с рекурсивно отсортированными ключами объектов, не зависящий от feature `preserve_order` у `serde_json`.
- Формула — часть контракта: изменение меняет id всех находок и ломает сопоставление со старыми бэкапами (SPEC-13). Значения id для эталонных целей закреплены тестом.

## 3. Шаблоны путей и окружение

### 3.1 Токены PathTemplate

| Токен | Источник (Windows) | Пример |
|---|---|---|
| `{HOME}` | `FOLDERID_Profile` | `C:\Users\max` |
| `{APPDATA}` | `FOLDERID_RoamingAppData` | `C:\Users\max\AppData\Roaming` |
| `{LOCALAPPDATA}` | `FOLDERID_LocalAppData` | `...\AppData\Local` |
| `{LOCALLOW}` | `FOLDERID_LocalAppDataLow` | `...\AppData\LocalLow` |
| `{DOCUMENTS}` | `FOLDERID_Documents` (**учитывает перенаправление в OneDrive**) | `C:\Users\max\OneDrive\Документы` |
| `{DESKTOP}` | `FOLDERID_Desktop` | |
| `{PICTURES}`, `{MUSIC}`, `{VIDEOS}`, `{DOWNLOADS}` | соответствующие FOLDERID | |
| `{SAVED_GAMES}` | `FOLDERID_SavedGames` | `C:\Users\max\Saved Games` |
| `{PROGRAMDATA}` | `FOLDERID_ProgramData` | `C:\ProgramData` |
| `{PUBLIC}` | `FOLDERID_Public` | `C:\Users\Public` |
| `{WINDIR}` | `FOLDERID_Windows` | `C:\Windows` |
| `{PROGRAMFILES}`, `{PROGRAMFILES_X86}` | FOLDERID_ProgramFiles(X86) | |
| `{ONEDRIVE}` | `Environment.cloud_roots`: корень `OneDrive`, иначе первый `OneDriveBusiness` (§3.3) | может отсутствовать |
| `{STEAM}` | `root` лаунчера `steam` из `Environment.launchers` (SPEC-05) | `C:\Program Files (x86)\Steam` |
| `{STEAM_USERID}` | id3 пользователя Steam (SPEC-05), может раскрываться в несколько | `12345678` |
| `{GAME_DIR}` | каталог установки конкретной игры, `ResolveContext.game_dir` (SPEC-05) | контекстный |
| `{STORE_GAME_ID}` | `ResolveContext.store_game_id` (`<storeGameId>` Ludusavi, §3.2) | контекстный, значение |
| `{GAME_DIR_NAME}` | `ResolveContext.game_dir_name` (`<game>` Ludusavi, §3.2) | контекстный, значение |
| `{DRIVE:X}` | корень диска `X:\`, если диск есть в `Environment.drives` | для эвристик на других дисках |
| `{DRIVE:*}` | корни **всех** фиксированных дисков (мульти-значный) | портативные эмуляторы и т.п. (SPEC-04) |
| `{PACKAGE:<name>}` | `{LOCALAPPDATA}\Packages\<pfn>` для каждого `pfn` из `Environment.store_packages` вида `<name>_<publisherId>` (мульти-значный, сравнение имени регистронезависимое) | MS Store/UWP-пакеты (SPEC-04) |

Токены регистрозависимы и пишутся в верхнем регистре. Разделитель в шаблоне всегда `\`.

Синтаксис (проверяет `parse`):
- Токен — `{NAME}` или `{NAME:arg}`, где `NAME` = `[A-Z][A-Z0-9_]*`. Скобки с другим содержимым — обычный текст: папки с GUID вроде `{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}` не считаются токенами. Неизвестный `NAME` — ошибка.
- **Корневые** токены (папки из таблицы до `{PROGRAMFILES_X86}`, `{ONEDRIVE}`, `{STEAM}`, `{GAME_DIR}`, `{DRIVE:…}`, `{PACKAGE:…}`) стоят только целым первым сегментом. **Значения** (`{STEAM_USERID}`, `{STORE_GAME_ID}`, `{GAME_DIR_NAME}`) могут быть частью любого сегмента, кроме первого.
- `{DRIVE:X}`: одна латинская буква в верхнем регистре или `*`. `{PACKAGE:name}`: непустое имя из `[A-Za-z0-9.-]`.
- `*` в обычных сегментах допустим (glob-сегменты `glob_root`, SPEC-04), `resolve` оставляет его как есть.
- Нормализация: `/` → `\`, повторные разделители схлопываются, завершающий `\` убирается. Сегменты `.` и `..` — ошибка. Шаблон без корневого токена (например UNC-путь из `from_path`) допустим.

### 3.2 API

```rust
pub struct PathTemplate(String);        // "{APPDATA}\\Code\\User"

impl PathTemplate {
    pub fn parse(s: &str) -> Result<Self, TemplateError>;   // валидирует токены
    pub fn tokens(&self) -> impl Iterator<Item = Token>;
    /// Раскрывает шаблон. Мульти-значные токены ({STEAM_USERID}) дают несколько путей.
    pub fn resolve(&self, env: &Environment, ctx: &ResolveContext) -> Vec<PathBuf>;
    /// Специализация мульти-значных токенов для шаблона находки (см. ниже). T-02-10.
    pub fn specialize(&self, env: &Environment, ctx: &ResolveContext) -> Vec<PathTemplate>;
    /// Обратная операция: абсолютный путь → самый специфичный шаблон (выбирается самый длинный совпавший префикс).
    pub fn from_path(path: &Path, env: &Environment) -> PathTemplate;
    pub fn as_str(&self) -> &str;
}
// Deserialize проверяет строку через parse; Display выводит as_str().

pub enum Token {
    Folder(KnownFolder),                    // {HOME}, {APPDATA} ...
    OneDrive, Steam, GameDir,
    Drive(char),                            // {DRIVE:X}
    AllDrives,                              // {DRIVE:*}
    Package(String),                        // {PACKAGE:name}
    SteamUserId, StoreGameId, GameDirName,  // значения
}

#[derive(thiserror::Error, Debug)]
pub enum TemplateError {
    Empty,
    UnknownToken(String),                   // {APPDTA}
    Unclosed(usize),                        // `{` без `}`, байтовая позиция
    MisplacedToken(String),                 // корневой токен не первым сегментом или значение в первом
    InvalidArgument(String),                // {DRIVE:cd}, {PACKAGE:}
    DotSegment,                             // `.` или `..`
}

#[derive(Debug, Clone, Default)]
pub struct ResolveContext {
    pub game_dir: Option<PathBuf>,          // {GAME_DIR}
    pub steam_user_ids: Vec<String>,        // {STEAM_USERID}
    pub store_game_id: Option<String>,      // <storeGameId> из манифеста Ludusavi (SPEC-05)
    pub game_dir_name: Option<String>,      // <game> из манифеста Ludusavi (SPEC-05)
}
```

- `from_path` используется для обезличивания (логи, LLM, манифест бэкапа). Сравнение префиксов регистронезависимое, по компонентам пути, а не по строке (`C:\Users\maxim` не является потомком `C:\Users\max`).
- При отсутствии токена в окружении (`{ONEDRIVE}` нет) `resolve` возвращает пустой список, не ошибку.
- `resolve`: декартово произведение значений всех токенов (`{DRIVE:*}` × `{STEAM_USERID}`), порядок — порядок значений в `Environment`/`ResolveContext`. `{DRIVE:*}` — диски `Fixed`.
- `from_path`: кандидаты — пути `known_folders`, `{ONEDRIVE}`, `{STEAM}` и корни дисков `Environment.drives`; выбирается самый длинный по числу компонентов, при равенстве — в этом порядке. Если результат `{LOCALAPPDATA}\Packages\<name>_<publisherId>\…` (publisherId — 13 символов `[a-z0-9]`), он записывается как `{PACKAGE:name}\…`. Путь вне кандидатов с буквой диска даёт `{DRIVE:X}\…`, иначе (UNC, относительный) — сам путь. Регистр хвоста сохраняется.
- **Решение по SPEC-05 §9:** плейсхолдеры Ludusavi `<storeGameId>` и `<game>` **не** подставляются строкой до `parse`, а передаются через `ResolveContext`. Так шаблон остаётся стабильным, а `FindingId` не зависит от имени папки установки. В нашем синтаксисе они записываются как `{STORE_GAME_ID}` и `{GAME_DIR_NAME}` (токены, валидные только в контексте игр).
- **Исключение — специализация мульти-значных токенов в шаблоне находки.** Перед созданием находки мульти-значные токены специализируются: `{DRIVE:*}` → `{DRIVE:X}`, `{STEAM_USERID}` → конкретный id3 (стабилен для аккаунта), сегменты `*` `glob_root` → имя совпадения; `FindingId` (§2.7) считается от специализированного шаблона. `{PACKAGE:name}` не специализируется. Так каждый раскрытый путь даёт свою находку со своим id (SPEC-04 §4.5, SPEC-05). Контекстные значения `{STORE_GAME_ID}` и `{GAME_DIR_NAME}` по-прежнему не подставляются.
- `specialize` (T-02-10; сейчас — приватная `specialize` в `sk-rules::expand_paths`, переносится без изменения поведения): `{DRIVE:*}` (только целым первым сегментом, §3.1) → `{DRIVE:X}` для каждого диска `Fixed` из `Environment.drives`, `{STEAM_USERID}` (все вхождения в шаблоне) → каждый id3 из `ctx.steam_user_ids`. Порядок как у `resolve`: сначала диски в порядке `Environment.drives`, внутри — id в порядке `ResolveContext`. Токен без значений (нет `Fixed`-дисков, пустой `steam_user_ids`) — пустой список. Шаблон без этих токенов возвращается как есть (один элемент). Вариант, который не проходит `parse`, отбрасывается (для id3 и букв дисков из `Environment` не случается). `{PACKAGE:…}` и контекстные значения не трогаются. Сегменты `*` (`glob_root`) специализирует вызывающий по совпадениям в листинге (SPEC-04 §4.5).

### 3.3 Environment

```rust
pub struct Environment {
    pub os: OsInfo,                     // версия, build, edition, архитектура, язык UI
    pub machine_name: String,
    pub user_name: String,
    pub user_sid: Option<String>,
    pub is_elevated: bool,
    pub known_folders: BTreeMap<KnownFolder, PathBuf>,
    pub drives: Vec<DriveInfo>,
    pub cloud_roots: Vec<CloudRoot>,    // OneDrive — detect() (§3.3); Dropbox, Google Drive, Yandex.Disk — sk-scan::cloud::detect_roots (SPEC-03)
    pub launchers: Vec<LauncherInfo>,   // заполняет SPEC-05
    pub installed_programs: Vec<InstalledProgram>, // заполняет SPEC-06 §4.4 (Uninstall-ключи HKLM+HKCU+WOW6432Node, MSIX)
    pub running_processes: Vec<String>, // lowercase имена exe, снимок в фазе Environment (SPEC-04 условия, SPEC-10 locked-подсказки)
    pub store_packages: Vec<String>,    // имена папок {LOCALAPPDATA}\Packages (package family names), для {PACKAGE:…}
}

pub struct DriveInfo {
    pub letter: char,
    pub kind: DriveKind,                // Fixed | Removable | Network | CdRom | Unknown
    pub media: DriveMedia,              // Ssd | Hdd | Unknown (IOCTL_STORAGE_QUERY_PROPERTY, SPEC-03 NFR)
    pub fs: Option<String>,             // "NTFS", "exFAT", "FAT32"
    pub label: Option<String>,
    pub volume_serial: Option<u32>,     // для детекта смены буквы диска при восстановлении (SPEC-13)
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub bus: DriveBus,                  // Usb | Internal | Unknown (BusType из StorageDeviceProperty)
    pub disk_numbers: Vec<u32>,         // физические диски тома (IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS); пусто — неизвестно
}

pub struct CloudRoot { pub provider: CloudProvider, pub path: PathBuf } // OneDrive | OneDriveBusiness | Dropbox | GoogleDrive | YandexDisk | ICloud | Other(String)

pub struct OsInfo {
    pub product: String,                // "Windows 11 Pro" (редакция входит в строку)
    pub display_version: Option<String>,// "24H2" (DisplayVersion из HKLM\...\CurrentVersion)
    pub build: String,                  // "26100.2033" = CurrentBuildNumber + "." + UBR
    pub arch: String,                   // архитектура ОС (не процесса): "x86_64" | "aarch64" | "x86"
    pub ui_language: String,            // язык интерфейса, BCP-47: "ru-RU"
}

/// Известные папки из §3.1, которые берутся из Known Folders API.
/// Сериализуются именем токена (`"DOCUMENTS"`, `"SAVED_GAMES"`, `"PROGRAMFILES_X86"`) —
/// исключение из правила snake_case §2: так ключи `known_folders` совпадают с токенами шаблонов.
pub enum KnownFolder {
    Home, AppData, LocalAppData, LocalLow, Documents, Desktop, Pictures, Music, Videos, Downloads,
    SavedGames, ProgramData, Public, WinDir, ProgramFiles, ProgramFilesX86,
}
```
- `KnownFolder` ↔ токен ↔ `FOLDERID` — ровно строки таблицы §3.1. Токены из других источников (`{ONEDRIVE}`, `{STEAM}`, `{DRIVE:X}`, `{PACKAGE:...}` и т.п.) в `KnownFolder` не входят.
- `cloud_roots` для OneDrive заполняет `Environment::detect()`, потому что от них зависят `{ONEDRIVE}` и `EnvironmentSnapshot` в `sk-core`: `OneDrive` — `HKCU\Software\Microsoft\OneDrive\Accounts\Personal\UserFolder` (если нет — `HKCU\Software\Microsoft\OneDrive\UserFolder`), `OneDriveBusiness` — `UserFolder` каждого `Accounts\Business<N>`. Несуществующие на диске пути пропускаются. Остальных провайдеров добавляет `sk-scan::cloud::detect_roots(env)` через обогатитель (конец §3.3).
- `drives`: том запрашивается (`GetVolumeInformationW`, `GetDiskFreeSpaceExW`, тип носителя) только для `Fixed` и `Removable`; у сетевых и CD-дисков заполняются только `letter` и `kind`, чтобы отключённый сетевой диск не блокировал скан.
- `running_processes`: снимок `CreateToolhelp32Snapshot`, имена exe в lowercase, без дублей, отсортированы.
- `bus` и `disk_numbers` (T-02-13): внешние USB-диски Windows часто сообщает как `Fixed`, поэтому по `kind` их не отличить от внутренних.
- Виртуальные диски (VHD) → `Unknown`. Запрос без прав администратора; ошибка → `Unknown` и пустой список. `DriveSnapshot` и формат отчёта не меняются.
- Уточнения (T-02-13): `Usb` — `BusTypeUsb`; `Internal` — SCSI, ATA/ATAPI, SATA, SAS, SSA, RAID, NVMe, SCM, UFS, MMC; остальные (виртуальные, Storage Spaces, iSCSI, Fibre Channel, FireWire, SD) → `Unknown`. `disk_numbers` отсортированы, без дублей; неполный ответ драйвера → пустой список. Оба поля — с `#[serde(default)]`. Сетевые диски и CD не опрашиваются. Серийный номер и модель диска не читаются. Вне Windows `list_drives` и `running_processes` возвращают пустой список.
- Публичные функции (T-02-13): `sk_core::env::list_drives() -> Vec<DriveInfo>` и `sk_core::env::running_processes() -> Vec<String>` (правила как в `Environment`).
- `store_packages`: имена подкаталогов `{LOCALAPPDATA}\Packages` как есть, отсортированы. Только имена, без обхода вглубь. В `fake()` список пуст.
- `OsInfo.product`: в `ProductName` у Windows 11 записано «Windows 10 …», поэтому при `build ≥ 22000` префикс заменяется на «Windows 11».
- `owner_tag` (T-02-14): первые 16 hex-символов `blake3("savekeeper-owner-v1\n" + machine_name + "\n" + user_sid)`. Без `user_sid` → `None`. SID содержит 96 случайных бит, поэтому по метке его не подобрать.
- `owner_tag` после переустановки Windows другой, потому что у локального пользователя другой SID; старые сканы не предлагаются. У доменной учётной записи SID прежний: при том же имени компьютера старый скан предложится.

Типы окружения, которые **заполняют фичевые крейты**, определяются в `sk-core`, чтобы не было
зависимости `sk-core → sk-games/sk-system`. Поля соответствуют SPEC-05 §4.1 и SPEC-06 §4.4:

```rust
pub struct LauncherInfo { pub id: String, pub root: Option<PathBuf>, pub user_ids: Vec<StoreUser>, pub games: Vec<InstalledGame> }
pub struct StoreUser { pub id: String, pub alt_id: Option<String>, pub name: Option<String> }   // Steam: id = id3, alt_id = id64
pub struct InstalledGame {
    pub store_game_id: String, pub name: String, pub install_dir: PathBuf,
    pub size_bytes: Option<u64>, pub manifest_key: Option<String>,
}
pub struct InstalledProgram {
    pub name: String, pub publisher: Option<String>, pub version: Option<String>,
    pub install_location: Option<PathBuf>, pub install_date: Option<String>,
    pub estimated_size_kb: Option<u64>, pub source: ProgramSource,  // Hklm | Hklm32 | Hkcu | Msix
    pub uninstall_key: String,
}

impl Environment {
    pub fn detect() -> Result<Self, EnvError>;           // Windows: Known Folders API; другие ОС: заглушка из env/home
    pub fn detect_user() -> Result<Self, EnvError>;      // только os, компьютер, пользователь, права и known_folders, без опроса дисков; остальные списки пусты, для скана не годится (T-14-03)
    pub fn fake(root: &Path) -> Self;                    // для тестов: все папки внутри root (SPEC-12)
    pub fn known_folder(&self, folder: KnownFolder) -> Option<&Path>;
    pub fn owner_tag(&self) -> Option<String>;           // метка компьютера и пользователя (T-02-14)
}

impl KnownFolder {
    pub const ALL: [KnownFolder; 16];                   // в порядке объявления
    pub fn token(self) -> &'static str;                 // имя токена без скобок: "SAVED_GAMES"
    pub fn from_token(token: &str) -> Option<Self>;     // регистрозависимо, как токены §3.1
}

#[derive(thiserror::Error, Debug)]
pub enum EnvError {
    /// Не удалось получить обязательные данные (профиль, имя пользователя).
    Os { api: &'static str, code: i32 },
    /// Обязательная Known Folder `Home` недоступна.
    MissingHome,
}
```
- Отсутствие необязательных папок, OneDrive, сведений о дисках и процессах — не ошибка: поле остаётся пустым.
- Раскладка `fake(root)` (как у Windows, относительно `root`): `{HOME}` = `Users\user`; `{APPDATA}`, `{LOCALAPPDATA}`, `{LOCALLOW}` = `{HOME}\AppData\Roaming|Local|LocalLow`; `Documents`, `Desktop`, `Pictures`, `Music`, `Videos`, `Downloads`, `Saved Games` под `{HOME}`; `{PUBLIC}` = `Users\Public`, `{PROGRAMDATA}` = `ProgramData`, `{WINDIR}` = `Windows`, `{PROGRAMFILES}` = `Program Files`, `{PROGRAMFILES_X86}` = `Program Files (x86)`. `user_name = "user"`, `machine_name = "FAKE-PC"`, ОС «Windows 11 Pro» 26100, один диск `C` (Fixed, Ssd, NTFS), остальные списки пусты. Папки на диске не создаются (это делает `FakeProfile`, SPEC-12).
- `Environment::fake` обязателен: на нём строятся все кроссплатформенные тесты.
- `launchers` и `installed_programs` заполняются в фазе `Environment` соответствующими крейтами через функцию-обогатитель `fn enrich(env: &mut Environment)`, чтобы не создавать зависимость `sk-core → sk-games`.

### 3.4 Реестр (только чтение)

Общий доступ к реестру для фичевых крейтов: `sk-rules` (`registry_exists`, registry-targets, SPEC-04), `sk-games` (детекторы лаунчеров, SPEC-05 §4.4), `sk-system` (`enrich`, SPEC-06 §4.4; `env-vars` и `.reg`-сериализатор, SPEC-06 §4.3/§4.5). Трейт позволяет тестировать их на любой ОС. Ключи открываются только для чтения (`KEY_READ`, принцип P1); записи в реестр в `sk-core` нет. Вводится в T-02-10 вместо `sk-rules::registry` (`RegistryProbe`) и `sk-games::registry` (`RegistryReader` только со `string_value`).

```rust
// sk-core::registry
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyState { Present, Missing, AccessDenied }

pub trait RegistryReader: Send + Sync {
    fn key_state(&self, hive: RegHive, key: &str) -> KeyState;
    fn string_value(&self, hive: RegHive, key: &str, name: &str) -> Option<String>;
    fn dword_value(&self, hive: RegHive, key: &str, name: &str) -> Option<u32>;
    fn subkeys(&self, hive: RegHive, key: &str) -> Vec<String>;
    fn values(&self, hive: RegHive, key: &str) -> Option<Vec<RegValue>>; // все значения ключа, сырые
    fn exact_values(&self, hive: RegHive, key: &str) -> io::Result<Option<ExactValues>>;  // без потерь; есть реализация по умолчанию
}
pub type ExactValues = Vec<(Vec<u16>, RegData)>; // имя в UTF-16, данные

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegData {
    String(String),                     // REG_SZ
    ExpandString(String),               // REG_EXPAND_SZ как хранится, без раскрытия
    MultiString(Vec<String>),           // REG_MULTI_SZ
    Dword(u32),                         // REG_DWORD
    Qword(u64),                         // REG_QWORD
    Binary(Vec<u8>),                    // REG_BINARY
    Other { kind: u32, bytes: Vec<u8> }, // прочие типы (REG_NONE, REG_DWORD_BIG_ENDIAN, …): номер типа и сырые байты
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegValue { pub name: String, pub data: RegData } // name "" — значение по умолчанию

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemRegistry;   // реестр этой машины через sk-core::win::registry; вне Windows — Missing (в т.ч. для корня) / None / пусто
pub fn normalize_key(key: &str) -> String; // каноническая форма ключа: разделитель `\`, без повторных и крайних разделителей

#[derive(Debug, Clone, Default)]
pub struct MemRegistry;      // фейк для тестов
impl MemRegistry {
    pub fn new() -> Self;
    pub fn add_key(&mut self, hive: RegHive, key: &str) -> &mut Self;         // читаемый ключ и его родители
    pub fn add_denied_key(&mut self, hive: RegHive, key: &str) -> &mut Self;  // ключ без права чтения, родители читаемы
    pub fn set_string(&mut self, hive: RegHive, key: &str, name: &str, value: &str) -> &mut Self; // + ключ и родители
    pub fn set_dword(&mut self, hive: RegHive, key: &str, name: &str, value: u32) -> &mut Self;   // + ключ и родители
    pub fn set_value(&mut self, hive: RegHive, key: &str, name: &str, data: RegData) -> &mut Self; // любой тип; + ключ и родители
}
```

- `RegHive` — §2.2. Ключ пишется через `\` или `/`, повторные и крайние разделители игнорируются (`\Software\\Foo\` = `Software/Foo` = `Software\Foo`). Пустой ключ — корень куста, он всегда `Present`.
- `key_state`: ключ открывается `RegOpenKeyExW(KEY_READ)` и сразу закрывается. Успех → `Present`, `ERROR_ACCESS_DENIED` → `AccessDenied`, любая другая ошибка → `Missing`.
- `string_value`: `REG_SZ`; `REG_EXPAND_SZ` возвращается раскрытым (`RegGetValueW` с `RRF_RT_REG_SZ` без `RRF_NOEXPAND`, как текущий `win::registry::string`). Строка — до первого NUL. Другой тип, нет ключа или значения, нет доступа → `None`. Имя `""` — значение по умолчанию ключа.
- `dword_value`: только `REG_DWORD` (`RRF_RT_REG_DWORD`), иначе `None`.
- `subkeys`: имена прямых подключей; нет ключа или доступа → пустой список. Порядок у `SystemRegistry` — порядок `RegEnumKeyExW`, у `MemRegistry` — по алфавиту без учёта регистра; кому нужен стабильный порядок, сортирует сам.
- `MemRegistry`: имена ключей и значений сравниваются без учёта регистра, `subkeys` отдаёт имя в регистре первого добавления. Значение типизировано: `set_string` не читается через `dword_value` и наоборот. У ключа из `add_denied_key` значения и подключи не читаются (`None` / пусто), как у реального ключа без права чтения.
- `values`: все значения ключа без раскрытия `REG_EXPAND_SZ`; строки — до первого NUL, у `REG_MULTI_SZ` пустой хвост отбрасывается. Нет ключа или доступа → `None` (причину даёт `key_state`). Значение, которое не удалось прочитать (удалено между перечислением и чтением), пропускается. Порядок у `SystemRegistry` — порядок `RegEnumValueW`, у `MemRegistry` — по алфавиту без учёта регистра. В `MemRegistry` значения из `set_string`/`set_dword` видны в `values` как `String`/`Dword`, а значения из `set_value` — в `string_value` (`String`; `ExpandString` возвращается как есть, без раскрытия) и `dword_value` (`Dword`).
- Реализация: `sk-core::registry` — кроссплатформенный модуль (трейт, фейк, нормализация ключа). FFI — в `sk-core::win::registry` (`string`, `dword`, `subkeys`, `key_state` и `values` — `RegQueryInfoKeyW` + `RegEnumValueW`), для других ОС — заглушка. Декодирование `values` (T-02-11): строки и имена значений — UTF-16 с заменой некорректных символов на U+FFFD, нечётный последний байт отбрасывается; `REG_DWORD`/`REG_QWORD` неверного размера → `Other { kind, bytes }`; при `ERROR_MORE_DATA` буферы увеличиваются, значение, которое растёт дольше 4 попыток, пропускается; другая ошибка перечисления завершает список. `Environment::detect()` (OneDrive, `OsInfo`) по-прежнему вызывает `win::registry` напрямую.
- `ExactKey::open(hive, path) -> io::Result<Option<ExactKey>>`, `value(name) -> io::Result<Option<(u32, Vec<u8>)>>` (SPEC-13 T-13-06) — точное чтение для восстановления: разделитель только `\`, байты как хранятся, `None` — только если ключа или значения нет, остальное — ошибка. Вне Windows ключа нет.
- `ExactKey::open_to_list(hive, path: &[u16])`, `subkeys()`, `value_names()` → `io::Result<Vec<Vec<u16>>>`, `values()` → `io::Result<Vec<(Vec<u16>, RegData)>>` (SPEC-06 T-06-18) — то же точное чтение для экспорта: имена в UTF-16 как хранятся, неполный список — ошибка, NUL в пути — ошибка. `value_names` не читает данные. Строка, которую `RegData` изменил бы (NUL внутри, нет NUL в конце, некорректный UTF-16), — `Other` с байтами. После чтения `values` ещё раз перечисляет имена (T-06-19): имя есть, а среди прочитанных его нет → чтение повторяется, всего до 4 раз, затем ошибка; удалённое за это время значение потерей не считается.
- `RegistryReader::exact_values(hive, key)` (SPEC-06 T-06-19) — значения ключа без потерь: у `SystemRegistry` это `ExactKey::values` (путь — по правилам трейта, `/` — разделитель). `Ok(None)` — только если ключа нет; нет доступа или список неполный — ошибка. Реализация по умолчанию — для фейков: список `values` считается полным, `None` при `key_state` ≠ `Missing` — `PermissionDenied`.

### 3.5 Облачные файлы (cloud-only)

Общая проверка для кода, который открывает пользовательские файлы вне `FsScanner` (копирующие экспортёры SPEC-06, бэкап SPEC-10): файл, который есть только в облаке (OneDrive Files On-Demand и т. п.), не открывается, чтобы не запустить скачивание.

```rust
// sk-core::fs
pub fn cloud_state(path: &Path) -> std::io::Result<CloudState>; // CloudState — SPEC-03 §4.1 (Local | CloudOnly)
```

- Атрибуты читаются без открытия файла (`GetFileAttributesW` на расширенном пути, `sk-core::path::to_extended`), это не вызывает скачивание. `CloudOnly` — по тому же правилу, что SPEC-03 §4.2: `attrs & (0x400000 | 0x40000 | 0x1000) != 0` (RECALL_ON_DATA_ACCESS, RECALL_ON_OPEN, OFFLINE).
- Нет файла или родительской папки → `Err(NotFound)`; прочие ошибки — как есть. Атрибуты берутся у самой записи, по ссылкам не следуем; папку тоже можно проверить. Вне Windows — `Ok(Local)` для существующей записи (`symlink_metadata`, в т.ч. битая ссылка).
- FFI — в `sk-core::win`, для других ОС — заглушка.

### 3.6 Сведения о томе

Для оценки бэкапа (SPEC-10 §4.6): FFI разрешён только в `sk-core::win` (SPEC-00 §7.1).

```rust
// sk-core::fs
pub fn volume_info(path: &Path) -> std::io::Result<VolumeInfo>;
pub struct VolumeInfo {
    pub root: PathBuf,             // корень тома (GetVolumePathNameW)
    pub fs_name: Option<String>,   // "NTFS", "exFAT", "FAT32", … (GetVolumeInformationW)
    pub remote: bool,              // сетевой диск (GetDriveTypeW)
    pub free_bytes: u64,           // свободно для пользователя (GetDiskFreeSpaceExW)
    pub system: bool,              // том системной папки Windows
    pub system_disk: bool,         // том на том же физическом диске, что и Windows; false, если неизвестно (T-02-13)
}
```

- `path` — существующая папка; иначе `Err(NotFound)` / `Err(NotADirectory)`. Длинные пути — через `sk-core::path::to_extended`.
- Вне Windows — заглушка: `root = /`, `fs_name = None`, `free_bytes = u64::MAX`, `system = false`.
- Уточнения (T-02-13) для `system_disk`: у тома Windows всегда `true`; для тома на нескольких дисках — `true`, если хотя бы один диск общий с Windows; для сетевых и `subst`-дисков, а также вне Windows — `false`. VHD-файл на системном диске имеет свой номер диска, поэтому для его тома тоже `false`.

### 3.7 Атрибуты файлов бэкапа

```rust
// sk-core::fs
pub fn set_attributes(path: &Path, attrs: u32) -> std::io::Result<()>;
pub fn rename_new(from: &Path, to: &Path) -> std::io::Result<()>;
pub fn remove_open(file: &std::fs::File, path: &Path) -> std::io::Result<()>;
```

- `SetFileAttributesW` на расширенном пути (`sk-core::path::to_extended`); `0` → `FILE_ATTRIBUTE_NORMAL`.
- Только для файлов, записанных самим SaveKeeper (папка `dir`-бэкапа, SPEC-10 §4.3): пользовательские файлы не меняются (P1). Исключение — восстановление и его откат (SPEC-13 §4.3).
- `rename_new`: `MoveFileExW` без `MOVEFILE_REPLACE_EXISTING`; существующая цель → `Err(AlreadyExists)` (`std::fs::rename` может её заменить).
- `remove_open`: удаляет открытый файл или пустую папку по дескриптору, а не по пути; вне Windows — по пути. Только для отката восстановления (SPEC-13 §4.3).
- Вне Windows действует только `READONLY` (0x1) через read-only permission. FFI — в `sk-core::win`.

### 3.8 Процессы, которые держат файлы

Для заблокированных файлов бэкапа (SPEC-10 §4.5): FFI разрешён только в `sk-core::win` (SPEC-00 §7.1).

```rust
// sk-core::win::restart_manager
pub fn processes_using(paths: &[PathBuf]) -> std::io::Result<Vec<RmProcess>>;
pub struct RmProcess { pub pid: u32, pub name: String, pub app_name: String, pub app_type: RmAppType }
```

- Одна RM-сессия на вызов (`RmStartSession`, `RmRegisterResources`, `RmGetList` с повтором при `ERROR_MORE_DATA`, `RmEndSession` и при ошибке). Результат — процессы, которые используют хотя бы один из путей.
- `name` — имя exe процесса, `app_name` — `strAppName`. `RmShutdown` и `RmRestart` не вызываются: чужие процессы не завершаются.
- Вне Windows — заглушка: пустой список.
- Уточнения (T-10-06):
  - Пути передаются в расширенном виде (`sk-core::path::to_extended`). Restart Manager не принимает пути длиннее 259 символов вместе с префиксом `\\?\` (ошибка 29 на всю сессию), поэтому такие пути пропускаются: процессы для них не определяются.
  - `RmAppType`: `Unknown`, `MainWindow`, `OtherWindow`, `Service`, `Explorer`, `Console`, `Critical`. `name` — пустая строка, если процесс завершился до чтения имени. `RmGetList` вызывается не более 8 раз, затем возвращается ошибка.
  - Передаются только файлы: для папки `RmGetList` возвращает ошибку 5.

### 3.9 Запрет сна

На время бэкапа (SPEC-10 §4.3), скана (SPEC-01 §4.4) и восстановления (SPEC-13 §4.7).

```rust
// sk-core::win::power
pub struct KeepAwake { /* дескриптор запроса */ }
impl KeepAwake { pub fn new(reason: &str) -> std::io::Result<Self>; } // Drop снимает запрос
```

- `PowerCreateRequest` и `PowerSetRequest(PowerRequestSystemRequired)`: запрос привязан к дескриптору, а не к потоку, поэтому подходит для задач в разных потоках. Экран гаснуть может. Явный сон и закрытие крышки не блокируются. Вне Windows — заглушка.
- Уточнения (T-02-13): `reason` виден в `powercfg /requests`, поэтому не содержит личных данных. `KeepAwake` — `Send + Sync`.

## 4. FolderSummary

Компактное, обезличенное описание папки для эвристик (SPEC-07) и LLM (SPEC-08).

```rust
pub struct FolderSummary {
    pub path: PathTemplate,             // обезличенный путь
    pub total_bytes: u64,
    pub file_count: u64,
    pub dir_count: u64,
    pub max_depth: u32,
    pub newest_mtime: Option<OffsetDateTime>,
    pub oldest_mtime: Option<OffsetDateTime>,
    pub ext_histogram: Vec<ExtStat>,    // top-15 по количеству: {ext, count, bytes}
    pub sample_names: Vec<String>,      // до 20 относительных путей: приоритет — top-level, затем самые свежие, затем разнообразие расширений
    pub top_children: Vec<ChildStat>,   // до 10 крупнейших подпапок: {name, bytes, files}
    pub markers: Vec<Marker>,           // §4.1
    pub truncated: bool,                // упёрлись в лимит обхода
}

pub struct ExtStat { pub ext: String, pub count: u64, pub bytes: u64 } // ext в lowercase без точки, "" — без расширения
pub struct ChildStat { pub name: String, pub bytes: u64, pub files: u64 }
```

### 4.1 Marker — быстрые признаки

```rust
pub enum Marker {
    HasExecutables,      // .exe/.dll/.sys составляют > 30% байт
    GitRepo,             // есть .git
    UnityGame,           // структура LocalLow\<Company>\<Product>, файлы Player.log / output_log.txt
    UnrealSaveGames,     // Saved\SaveGames
    ElectronApp,         // Local Storage, IndexedDB, Cache, GPUCache, Code Cache
    ChromiumProfile,     // "Default\Preferences", "Local State"
    SqliteFiles,         // *.sqlite, *.db с сигнатурой "SQLite format 3"
    CacheLike,           // имя содержит cache/temp/tmp/logs/crash или доминируют .tmp/.log
    ConfigLike,          // доминируют .json/.ini/.xml/.cfg/.toml/.yaml
    MediaHeavy,          // изображения/видео/аудио > 70% байт
    DocumentHeavy,       // office/pdf/txt/md > 50% файлов
    ProjectLike,         // package.json, Cargo.toml, *.sln, *.csproj, pyproject.toml, *.uproject, *.blend
    CloudSynced,         // внутри одного из Environment.cloud_roots
    UwpPackage,          // папка {LOCALAPPDATA}\Packages\<PFN> (MS Store / UWP)
}
```
Правила вычисления маркеров описаны в SPEC-03 §summarize. Список расширяется только через правку этой спеки. `Marker::ALL` — все маркеры в порядке объявления.

### 4.2 Приватность FolderSummary
- `path` — всегда шаблон (`{LOCALAPPDATA}\Foo`), никогда не абсолютный путь с именем пользователя.
- В `sample_names` имя пользователя, email-подобные строки и строки, похожие на токены (≥ 24 символов `[A-Za-z0-9_-]`), заменяются на `<redacted>` (функция `sk-core::privacy::redact`).

```rust
// sk-core::privacy
pub const REDACTED: &str = "<redacted>";
/// Заменяет на REDACTED: email, токеноподобные строки, user_name и machine_name из env.
pub fn redact(text: &str, env: &Environment) -> String;
/// Обезличенный путь для логов и issue: PathTemplate::from_path + redact.
pub fn redact_path(path: &Path, env: &Environment) -> String;
/// Очистка сообщений ОС и программ: пути известных папок → токены, имя любой папки профиля
/// в C:\Users → REDACTED, затем redact.
pub struct MessageCleaner { /* … */ }
impl MessageCleaner {
    pub fn new(env: &Environment) -> Self;
    pub fn clean(&self, text: &str) -> String;
    /// То же, но без замены строк, похожих на токены: для путей, id правил и названий моделей.
    pub fn clean_names(&self, text: &str) -> String;
}
```
- Порядок замен: email → токены → имена. Email — `local@domain.tld` (local из `[A-Za-z0-9._%+-]`, домен из `[A-Za-z0-9.-]` с точкой и буквенной зоной ≥ 2). Токен — непрерывная серия ≥ 24 символов `[A-Za-z0-9_-]` (GUID тоже попадает).
- `user_name` и `machine_name` ищутся без учёта регистра как отдельное слово: соседние символы не буквы и не цифры. Имена короче 2 символов не заменяются.
- `MessageCleaner` (T-02-16) — для сообщений, которые видит или копирует пользователь: манифест бэкапа (SPEC-10 §4.4) и Журнал (SPEC-11 §4.17). Порядок обязателен: сначала пути, потом имена. До T-02-16 этот код — приватный `Messages` в `sk-backup::session`, он переносится без изменения поведения.

## 5. Пути и кодировки
- Внутри программы используются `PathBuf`. Для JSON: `String` через `to_string_lossy()`. Если была потеря, добавляется тег `non_utf8_path` к находке.
- Длинные пути: функция `sk-core::path::to_extended(&Path) -> PathBuf` добавляет `\\?\` (или `\\?\UNC\`) для всех операций ФС в `sk-scan`/`sk-backup`.
- Сравнение путей регистронезависимое (на всех ОС, чтобы кроссплатформенные тесты вели себя как Windows): `sk-core::path::eq_ci`, `starts_with_ci` (по компонентам, с Unicode case folding через `to_lowercase`). Сравнение лексическое, без обращения к ФС; префикс `\\?\` игнорируется, `..` не раскрывается.
- `PathSet` — множество путей в виде префиксного дерева компонентов, с тем же сравнением:

```rust
// sk-core::path
pub fn to_extended(path: &Path) -> PathBuf;
pub fn eq_ci(a: &Path, b: &Path) -> bool;
pub fn starts_with_ci(path: &Path, base: &Path) -> bool;   // path == base или под ним

#[derive(Debug, Clone, Default)]
pub struct PathSet { /* trie */ }
impl PathSet {
    pub fn new() -> Self;
    pub fn insert(&mut self, path: impl Into<PathBuf>) -> bool;  // false, если равный путь уже есть
    pub fn contains(&self, path: &Path) -> bool;                 // точное совпадение
    pub fn covers(&self, path: &Path) -> bool;                   // path — элемент или лежит под элементом
    pub fn has_descendant(&self, path: &Path) -> bool;           // есть элемент строго под path
    pub fn descendants(&self, path: &Path) -> Vec<&Path>;        // элементы строго под path (SPEC-07 §4.2.4)
    pub fn iter(&self) -> impl Iterator<Item = &Path>;
    pub fn len(&self) -> usize;
    pub fn is_empty(&self) -> bool;
}
impl<P: Into<PathBuf>> FromIterator<P> for PathSet;
impl<P: Into<PathBuf>> Extend<P> for PathSet;
```

## 6. ScanReport

```rust
pub struct ScanReport {
    pub schema_version: u32,            // = 1
    pub scan_id: Uuid,
    pub app_version: String,
    pub started_at: OffsetDateTime,
    pub finished_at: OffsetDateTime,
    pub environment: EnvironmentSnapshot, // обезличенная копия Environment (без путей с именем пользователя, только шаблоны и OS info)
    pub options: ScanOptionsSnapshot,
    pub findings: Vec<Finding>,         // отсортированы: category order, затем score desc
    pub unknown_summaries: Vec<FolderSummary>, // папки, которые остались Unknown (для UI «Не распознано»); заполняется из CollectOutput::unknown_summaries (SPEC-01 §4.3)
    pub issues: Vec<ScanIssue>,
    pub totals: Totals,                 // SPEC-09 §4.9
    pub owner: Option<String>,          // Environment::owner_tag(), #[serde(default)]; в EnvironmentSnapshot и манифест бэкапа не входит (T-02-14)
}

pub struct Totals {
    pub by_category: BTreeMap<Category, CategoryTotals>,
    pub all: CategoryTotals,
    pub sensitive_selected: u32,
    pub unknown_count: u32,
    pub needs_elevation_count: u32,
    pub too_large_count: u32,
}
pub struct CategoryTotals { pub count: u32, pub bytes: u64, pub selected_count: u32, pub selected_bytes: u64 }

/// Обезличенная копия Environment. Используется в ScanReport и в манифесте бэкапа (SPEC-10 §4.4), на неё опирается SPEC-13.
pub struct EnvironmentSnapshot {
    pub os: OsInfo,                                  // product, build, arch, ui_language
    pub machine_name: String,
    pub known_folders: BTreeMap<KnownFolder, PathTemplate>, // относительно {HOME}/{ONEDRIVE}/{DRIVE:X}, без имени пользователя
    pub drives: Vec<DriveSnapshot>,                  // letter, kind, fs, label, volume_serial (без свободного места)
    pub launchers: Vec<LauncherSnapshot>,            // id, root как шаблон, число игр
    pub is_elevated: bool,
}

pub struct DriveSnapshot {
    pub letter: char,
    pub kind: DriveKind,
    pub fs: Option<String>,
    pub label: Option<String>,
    pub volume_serial: Option<u32>,     // SPEC-13: детект смены буквы диска (DifferentDriveLetter)
}

pub struct LauncherSnapshot {
    pub id: String,                     // "steam", "epic" ...
    pub root: Option<PathTemplate>,     // PathTemplate::from_path(LauncherInfo.root)
    pub game_count: u32,                // LauncherInfo.games.len()
}

/// Параметры скана, с которыми построен отчёт (обезличенная копия ScanOptions, SPEC-01 §4.4).
pub struct ScanOptionsSnapshot {
    pub roots: Vec<PathTemplate>,       // ScanOptions.roots через PathTemplate::from_path
    pub collectors: CollectorToggles,
    pub llm: LlmMode,
    pub max_depth: Option<u32>,
    pub drives: Option<Vec<char>>,      // ScanOptions.drives, #[serde(default)] (T-07-15)
    pub exclude_digest: Option<String>, // ScanConfig::exclude_digest(), #[serde(default)] (T-02-15)
}

/// Вкл/выкл коллекторов по их id (SPEC-01 §4.3). По умолчанию все true.
pub struct CollectorToggles { pub rules: bool, pub games: bool, pub system: bool, pub heuristics: bool }

/// Режим LLM-классификации: значение `llm.mode` конфига (SPEC-01 §4.8.2) и `ScanOptions.llm` (SPEC-08 FR-08-01).
pub enum LlmMode { Off, Local, Cloud }  // по умолчанию Off
```

`ScanConfig::exclude_digest()` (`sk-core::config`) — отпечаток `scan.exclude_globs`: строки обрезаются, пустые и повторы отбрасываются, остальные сортируются по байтам UTF-8. Хэшируется текст `savekeeper-exclude-v1\n`, затем для каждой строки `<длина в байтах>:<строка>\n`; результат — blake3, 64 строчных hex-символа. Регистр и вид разделителя (`\`, `/`) не приводятся. У пустого списка тоже есть отпечаток, `None` — только у отчётов старых версий. `ScanPipeline` пишет отпечаток конфига, с которым шёл скан, даже если глобы не разобрались и действовали только встроенные исключения. По нему видно, что исключения изменились после скана (SPEC-10 §4.6). Сами исключения в отчёт не пишутся: в них бывает имя пользователя.

```rust
impl ScanReport {
    pub const SCHEMA_VERSION: u32 = 1;
    /// Читает отчёт; schema_version > SCHEMA_VERSION → ReportError::UnsupportedVersion.
    pub fn from_json(json: &str) -> Result<Self, ReportError>;
}
#[derive(thiserror::Error, Debug)]
pub enum ReportError { Json(serde_json::Error), UnsupportedVersion { found: u32, supported: u32 } }

impl EnvironmentSnapshot { pub fn from_env(env: &Environment) -> Self; }
impl From<&DriveInfo> for DriveSnapshot { .. }
impl LauncherSnapshot { pub fn from_launcher(launcher: &LauncherInfo, env: &Environment) -> Self; }
```
- `EnvironmentSnapshot::from_env`: `known_folders` — путь каждой папки как шаблон относительно самой длинной подходящей базы из `{HOME}` (кроме самой `HOME`), `{ONEDRIVE}` и `{DRIVE:X}`; затем `privacy::redact`, так что `HOME` = `{DRIVE:C}\Users\<redacted>`. `LauncherSnapshot.root` строится так же, но базы — все токены `from_path`, кроме `{STEAM}` (пример: `{PROGRAMFILES_X86}\Steam`). `machine_name` копируется как есть: снапшот лежит у пользователя, а наружу (LLM) не уходит.
- Сохраняется в `savekeeper-data/scans/<scan_id>.json` (SPEC-01 §4.8.1).
- Совместимость: читатель принимает `schema_version <= current`. Для новых полей используется `#[serde(default)]`.

## 7. Ошибки и граничные случаи

| Ситуация | Поведение |
|---|---|
| Неизвестный токен в шаблоне | `TemplateError::UnknownToken`. Для правил это ошибка валидации (SPEC-04). |
| Known Folder не существует (удалён, сетевой) | Нет в `known_folders`. Шаблоны с ним дают пустой resolve + `ScanIssue::Info`. |
| Documents перенаправлены на другой диск или в OneDrive | Берём фактический путь из API. Находки получают тег `cloud-synced`, если путь внутри `{ONEDRIVE}`. |
| Имя пользователя с кириллицей или пробелами | Работает (UTF-16 → OsString). Покрыто тестом. |
| Путь без UTF-8 представления | Тег `non_utf8_path`, lossy строка в JSON, операции идут по `PathBuf`. |

## 8. Тестирование

- Round-trip serde (JSON) для всех типов + insta-снапшоты JSON-примеров. Схема контракта для UI — снапшот TS-деклараций, которые `specta-typescript` генерирует в T-02-09 (JSON Schema через specta не используется: `specta-jsonschema` незрелый).
- `FindingId` стабилен: одинаковый для двух `Environment::fake` с разными корнями и именами пользователей.
- `PathTemplate::from_path` выбирает самый специфичный токен: `{LOCALLOW}` вместо `{HOME}\AppData\LocalLow`.
- Покомпонентное сравнение: `C:\Users\maxim` не начинается с `C:\Users\max`.
- `redact()`: email, токены, имя пользователя.
- `MessageCleaner`: прежние тесты `sk-backup`; `clean_names` оставляет имя папки и модели длиннее 24 знаков, но убирает имя пользователя.
- Windows-only: `Environment::detect()` возвращает обязательные Known Folders (`Home`, `AppData`, `LocalAppData`, `LocalLow`, `Documents`, `ProgramData`, `WinDir`, `ProgramFiles`); `{DOCUMENTS}` совпадает с `SHGetKnownFolderPath`.

## 9. Задачи

- [x] **T-02-01** — Модуль `sk-core::model`: `Finding`, `Target`, `Category`, `AppRef`, `Evidence`, `EvidenceSource`, `TargetStats`, `Sensitivity`, `Score`, `ScanIssue`, а также `CollectorToggles` и `LlmMode` из §6 (нужны конфигу, T-01-04) + serde/specta derive. *Готово, когда:* round-trip тесты и insta-снапшот.
- [x] **T-02-02** — `sk-core::path`: `to_extended`, `eq_ci`, `starts_with_ci` (покомпонентно), `PathSet` (префиксное дерево, используется SPEC-01). *Готово, когда:* тесты §8.
- [x] **T-02-03** — `PathTemplate`: синтаксис §3.1, `Token`, `TemplateError`, parse (+ проверка при десериализации), resolve (включая мульти-значные токены), from_path, поле `Environment.store_packages` и его заполнение в `detect()`. *Зависит:* T-02-02, T-02-05.
- [x] **T-02-04** — `sk-core::privacy::redact` и обезличивание путей для логов. *Зависит:* T-02-03.
- [x] **T-02-05** — `Environment` (+ `OsInfo`, `KnownFolder`, `DriveInfo`, `CloudRoot`, `LauncherInfo`, `InstalledProgram` и вложенные типы §3.3): структура, `fake()`, `detect()` для Windows (`SHGetKnownFolderPath`, `GetUserNameW`, `IsUserAnAdmin`/token elevation, `GetLogicalDrives`+`GetDriveTypeW`+`GetVolumeInformationW`, версия ОС из `RtlGetVersion` / реестра `CurrentVersion`) OneDrive-корни, `running_processes` (`CreateToolhelp32Snapshot`, SPEC-04 §9), тип носителя (`IOCTL_STORAGE_QUERY_PROPERTY`) и заглушка для других ОС. *Готово, когда:* Windows-тест §8.
- [x] **T-02-06** — `FindingId` по §2.7. *Зависит:* T-02-01, T-02-03.
- [x] **T-02-07** — `FolderSummary`, `Marker`, `ExtStat`, `ChildStat` (только типы; вычисление в SPEC-03).
- [x] **T-02-08** — `ScanReport`, `EnvironmentSnapshot` (+ `from_env`), `DriveSnapshot`, `LauncherSnapshot`, `ScanOptionsSnapshot`, `Totals`, `CategoryTotals` + версионирование (`SCHEMA_VERSION`, `from_json`, `ReportError`). *Зависит:* T-02-01, T-02-03, T-02-05, T-02-07.
- [x] **T-02-09** — `cargo xtask bindings` (SPEC-12 §4.9): экспорт TS-типов `sk-core` через specta в `app/src/bindings.ts`. В SPEC-11 T-11-02 тот же экспорт дополняется командами и событиями `tauri-specta` (один генератор, один файл). `u64`/`i64` экспортируются как `number` (правило `specta_util::Remapper` → `specta_typescript::Number`, одно для типов, команд и событий): размеры и счётчики не превышают 2^53. Уточнения (T-02-09): `f32`/`f64` — тоже `number`: ожидаются конечные значения (бесконечность из исправленного вручную конфига serde запишет как `null`); `serde_json::Value` — `unknown`; типы описывают JSON, который пишет Rust, поэтому поле с `#[serde(default)]` в TS обязательное; экспортируются все публичные сериализуемые типы `sk-core`, тест падает, если тип пропущен или `bindings.ts` устарел. *Зависит:* T-02-08, T-11-01 (`app/` и `tsconfig` для проверки), T-12-01. *Готово, когда:* файл генерируется и компилируется `tsc`, insta-снапшот TS-деклараций типов `sk-core` зафиксирован.
- [x] **T-02-10** — `sk-core::registry` (§3.4) и `PathTemplate::specialize` (§3.2). Миграция: sk-rules (`RegistryProbe` → `RegistryReader`, `KeyState` из sk-core, удалить `sk-rules::win` и зависимость `winreg`, `specialize` из sk-core вместо приватной в `expand_paths`) и sk-games (удалить свои `registry.rs`, `win.rs`, `winreg`; `SteamDetector::with_registry(Arc<dyn RegistryReader>)`); реэкспорты `KeyState`/`RegistryProbe`/`RegistryReader`/`SystemRegistry`/`MemRegistry` из sk-rules и sk-games убираются, потребители (`sk-engine::ScanPipeline::with_rules_registry(Arc<dyn RegistryReader>)`, `sk-cli`, тесты) импортируют из `sk_core::registry`. Поведение и тесты SPEC-04/SPEC-05 не меняются (кроме того, что `REG_EXPAND_SZ` теперь раскрывается, §3.4). *Зависит:* T-02-03, T-04-13, T-05-03. *Готово, когда:* в workspace одна реализация реестра и одна специализация шаблонов; `cargo test --workspace` зелёный; unit-тесты `MemRegistry` и `specialize` (порядок, пустые значения, шаблон без токенов); Windows-тест `SystemRegistry` на временном ключе HKCU (`sk_testkit::RegTestKey`, SPEC-12 §4.2; в `sk-core/tests/` через dev-зависимость `sk-testkit`): все четыре метода, `REG_EXPAND_SZ` раскрыт, значение другого типа → `None`, отсутствующий ключ → `Missing`.
- [x] **T-02-11** — `RegistryReader::values`, `RegData`, `RegValue`, `MemRegistry::set_value` (§3.4); FFI перечисления значений в `sk-core::win::registry` (`RegEnumValueW`, `KEY_READ`). Миграция sk-system: `env-vars` читает значения через `RegistryReader::values` (реестр подменяется `MemRegistry` в тестах), удаляются `sk-system::reg_values`, `sk-system::win` и зависимость `winreg` у sk-system (SPEC-01 §4.2). Вывод и поведение `env-vars` не меняются. *Зависит:* T-02-10, SPEC-06 T-06-06. *Готово, когда:* unit-тесты `MemRegistry::values` (порядок, все типы, `Missing`/`AccessDenied` → `None`, перекрёстная видимость с `set_string`/`set_dword`/`string_value`/`dword_value`); Windows-тест `SystemRegistry::values` на временном ключе HKCU (`sk_testkit::RegTestKey`): `REG_SZ`, `REG_EXPAND_SZ` не раскрыт, `REG_MULTI_SZ`, `REG_DWORD`, `REG_QWORD`, `REG_BINARY`, отсутствующий ключ → `None`; тесты `env-vars` зелёные; в workspace нет других чтений реестра, кроме `sk-core::win::registry`.
- [x] **T-02-12** — `sk_core::fs::cloud_state` (§3.5). *Зависит:* T-02-11. *Готово, когда:* Windows-тест: файл с атрибутом OFFLINE (`SetFileAttributesW`, во временной папке не на C:) → `CloudOnly`, обычный файл → `Local`, отсутствующий → `NotFound`; путь длиннее 260 символов; тест вне Windows → `Local`.
- [x] **T-02-13** — `DriveInfo.bus`, `disk_numbers`, `VolumeInfo.system_disk`, публичные `list_drives` и `running_processes`, `win::power::KeepAwake`. *Зависит:* T-02-05. *Готово, когда:* Windows-тест: системный том имеет непустой `disk_numbers` и `system_disk = true` без прав администратора; запрос сна создаётся и снимается.
- [x] **T-02-14** — `Environment::owner_tag`, `ScanReport.owner`, `ScanSummary`, `list_scans` и очистка отчётов (SPEC-01 §4.4). *Зависит:* T-02-08, T-01-06. *Готово, когда:* тесты: разные SID или имя компьютера дают разные метки; чужой отчёт и отчёт без метки не в списке; очистка оставляет 10 отчётов и не оставляет их сводок и выбора; SID в отчёте и сводке нет, имени пользователя нет в сводке и в отчёте вне `resolved`-путей находок.
- [x] **T-02-15** — `ScanConfig::exclude_digest`, `ScanOptionsSnapshot.exclude_digest`, заполнение в `ScanPipeline`. *Зависит:* T-02-08. *Готово, когда:* порядок, пробелы и повторы не меняют отпечаток, старый отчёт читается.
- [x] **T-02-16** — `sk_core::privacy::MessageCleaner`, `clean_names`; `sk-backup` переходит на него. *Зависит:* T-02-04, T-10-10. *Готово, когда:* тесты очистки `sk-backup` проходят без изменения ожидаемых строк, тесты `clean_names` зелёные.

## 10. Критерии приёмки

- [ ] Все типы §2–§6 реализованы и совпадают со спекой по полям и именам.
- [ ] JSON-снапшоты зафиксированы. Любое изменение контракта видно в диффе снапшота.
- [ ] На Windows с перенаправленными в OneDrive Documents шаблон `{DOCUMENTS}` раскрывается верно.

## 11. Открытые вопросы

- Нужно ли хранить в `Finding` список конкретных файлов? **Решение:** нет, файлы перечисляются лениво при бэкапе (SPEC-10), чтобы не раздувать память и отчёт.
- ~~`{STEAM_USERID}`: id3 или id64?~~ **Решено:** `StoreUser.id` = id3, `alt_id` = id64. `{STEAM_USERID}` раскрывается в id3, для `<storeUserId>` Ludusavi перебираются оба (SPEC-05 §4.3).
- **Слияние и `exclude` (вопрос из SPEC-09):** `exclude`, добавленные при слиянии (родитель исключает поглощённого ребёнка), дописываются в `target.exclude`. `FindingId` вычисляется **один раз при создании** находки коллектором и после слияния не пересчитывается. Так id остаётся стабильным между сканами.
