# SPEC-10: Бэкап

| Поле | Значение |
|---|---|
| ID | SPEC-10 |
| Статус | in-progress |
| Фаза | P3 |
| Крейт(ы) | `sk-backup` (оркестрация — `sk-engine::BackupJob`) |
| Зависит от | SPEC-01, SPEC-02, SPEC-03, SPEC-06, SPEC-09 |
| Используется в | SPEC-11, SPEC-13, SPEC-14 |
| Последнее изменение | 2026-12-29 (§4.3: `incomplete` и для `recursive = false` — SPEC-06 T-06-19); 2026-12-29 (§4.3, §4.4: код `incomplete` — ветка реестра сохранена не полностью, SPEC-06 T-06-18); 2026-12-27 (§4.1: `manifest` в `NotEncrypted` и `Rename` — SPEC-11 T-11-11); 2026-12-27 (§6: совместимость zip проверяется системным `tar.exe` Windows, а не в Linux CI — SPEC-12 §4.8); 2026-12-26 (§4.1: `counted_findings` — SPEC-11 T-11-04); 2026-12-26 (§4.1: публичны `is_valid_archive_path` и `MAX_WORK_FACTOR` — T-13-01); 2026-12-25 (§4.1: очистка сообщений — `MessageCleaner`, SPEC-02 §4.2); 2026-12-25 (§4.1, §4.6: `ExclusionsChanged`, новая T-10-17 — SPEC-11 §4.14); 2026-12-25 (§4.3: уточнения об этапах и запрете сна — T-10-15); 2026-12-25 (§4.1, §4.6: строгие признаки остатков, чтобы не удалять чужие папки; `StalePartial`, `NotStalePartial` — T-10-16); 2026-12-25 (§4.1, §4.6: `estimate_size`, `TargetOnSystemDisk`, поля `StalePartial`, `remove_stale_partial` — T-10-16; §4.3: этапы и запрет сна — T-10-15; для SPEC-11 §4.14); 2026-12-25 (§4.1: предупреждения экспортов как `Event::Issue`, публичные `stale_partials`, `MIN_PASSPHRASE_CHARS`; §4.3: `logs/backup.log` — T-10-14); 2026-12-25 (§4.1: `ui_language`; §4.3: проверка отчёта и README; §4.8: пределы таблиц, условия чек-листа; `logs/backup.log` — в T-10-14 — T-10-13); 2026-12-24 (FR-10-10, §4.7, §9: шифрование после верификации, временная незашифрованная копия; §4.1: `unencrypted_copy`, ошибки шифрования; §4.3: отмена при шифровании; NFR-10-02, FR-10-08: оговорка про scrypt — T-10-12); 2026-12-24 (§4.3: порядок верификации; §4.4: `mismatches`; §4.1: `Unverified` — T-10-11); 2026-12-24 (§4.1: `data_dir` и `app_version` в `BackupContext`, `RetryOutcome`, ошибки; §4.3: сессия и временная папка; §4.4, §4.6, §5, §9 — T-10-10); 2026-12-24 (§4.3: уточнения фазы экспортов; §4.4: `original_name` в `exports[].files` — T-10-09); 2026-12-24 (§4.1, §4.3: экспорты с правами через `elevated_task` — SPEC-06 T-06-12); 2026-12-24 (§4.3: коды и статусы фазы реестра; §4.4: `size` и `blake3` файла `.reg` в `ManifestFinding` — T-10-08); 2026-12-24 (§4.1: `excludes_names_only` в `BackupContext`; §4.3: уточнения фазы файлов — T-10-07); 2026-12-24 (§4.5: порядок результата `find_lockers`, длинные пути — T-10-06); 2026-12-24 (§4.1: `BackupContext`, `ExportRunner` возвращает `ExportResult`; §4.3: реестр через `sk-core::registry`; §4.5: FFI Restart Manager в `sk-core::win`, привязка процессов к файлам — согласовано до T-10-06..10); 2026-11-21 (§4.3, NFR-10-05: открытие источника, `HashingReader`, atime — T-10-05); 2026-11-21 (§4.3: `ArchiveSink`, детали zip и dir; зависимость `zip` 9 — SPEC-01 §4.2, T-10-04); 2026-11-21 (§4.6: уточнения оценки — T-10-03); 2026-11-21 (§4.2: правила экранирования имён и семантика `original_name` — T-10-02); 2026-11-21 (§4.4: код ошибки `cloud_only` в списке кодов, как в FR-10-15 и §5 — T-10-01); 2026-10-10 (T-10-09: `params` экспортёра `checklist` из находок — SPEC-06 §4.7); 2026-10-10 (FR-10-15: cloud-only файлы не открываются и не скачиваются); 2026-10-10 (имя файла экспорта winget — `winget.json`, как в SPEC-06 §4.3); 2026-10-01 (пример `environment` в манифесте по SPEC-02 §6; закрыт вопрос по `EnvironmentSnapshot`) |

## 1. Цель

Записать выбранные пользователем находки в один переносимый бэкап: zip-архив или папку.
В бэкап входят машиночитаемый `manifest.json` (для верификации и восстановления, SPEC-13)
и самодостаточный `report.html` для человека. Запись атомарна, отменяема и верифицируема.
Заблокированные файлы не ломают бэкап: они попадают в отчёт с подсказкой, что закрыть.

## 2. Область

### 2.1 Входит
- Форматы `zip` (deflate, zip64) и `dir` (обычная папка).
- Ленивое перечисление файлов `FileSet`/`File`, экспорт `Registry`, выполнение `SystemExport` (через SPEC-06).
- Структура бэкапа, схема `manifest.json` v1.
- Предварительная оценка: размер, свободное место, ограничения ФС назначения (FAT32).
- Заблокированные файлы: режимы шаринга, ретраи, определение процессов-блокировщиков (Restart Manager).
- Атомарность (`.partial` + rename), отмена, прогресс.
- Верификация после записи (blake3).
- Шифрование всего архива через `age` (passphrase/scrypt).
- `report.html` и `README.txt`.

### 2.2 Не входит
- Восстановление: SPEC-13.
- VSS-снимки для заблокированных файлов: SPEC-15 (бэклог).
- Разбиение архива на тома, инкрементальные бэкапы: SPEC-19 (бэклог).
- Облачные назначения (Google Drive и т.п.). Пишем только в локальный или смонтированный путь.

## 3. Требования

### 3.1 Функциональные
- **FR-10-01** — Бэкап содержит только находки из `selection`. Каждая находка лежит в своей подпапке `files/<FindingId>/`.
- **FR-10-02** — Для каждого файла в манифесте записываются: шаблон исходного пути, путь в архиве, размер, mtime, атрибуты, blake3.
- **FR-10-03** — До старта выполняется `estimate()`: суммарный размер (из `TargetStats`, SPEC-02 §2.6), свободное место, ограничения ФС. Если места не хватает, запуск отклоняется с ошибкой `InsufficientSpace`.
- **FR-10-04** — Формат `zip` на FAT32 при наличии файла > 4 ГиБ − 1 или итоговом архиве > 4 ГиБ − 1 отклоняется с `FsLimit`. UI предлагает `dir` (но и `dir` не примет файл > 4 ГиБ на FAT32) или диск exFAT/NTFS.
- **FR-10-05** — Файлы открываются с `FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE` и `FILE_FLAG_BACKUP_SEMANTICS` (без требования привилегии). При `ERROR_SHARING_VIOLATION`/`ERROR_LOCK_VIOLATION` делается до 3 ретраев с задержкой 200/500/1000 мс. Потом файл записывается в `locked` с процессами-блокировщиками (FR-10-06).
- **FR-10-06** — Для заблокированных файлов через Restart Manager (`RmStartSession`, `RmRegisterResources`, `RmGetList`) определяются процессы (имя, PID, `strAppName`). После записи основного объёма предлагается «Повторить заблокированные» (UI SPEC-11).
- **FR-10-07** — Запись идёт в `<target>.partial` (файл zip или папка). Только после успешного завершения (и верификации, если включена) выполняется rename в итоговое имя. Если прерванный `.partial` найден при следующем запуске, UI предлагает удалить его.
- **FR-10-08** — Отмена прекращает запись за ≤ 1 с (при шифровании — после текущего вычисления ключа scrypt, обычно до 1 с, на слабом ПК дольше: его нельзя прервать). `.partial` удаляется (по умолчанию) или сохраняется с `manifest.json`, где `status: "incomplete"` (опция `keep_partial_on_cancel`).
- **FR-10-09** — Верификация (по умолчанию включена, `config.backup.verify`): повторное чтение каждой записи из архива или папки, пересчёт blake3 и сравнение с манифестом. Расхождение делает бэкап невалидным: `status: "verify_failed"`, `.partial` не переименовывается.
- **FR-10-10** — Шифрование (опция): итоговый zip шифруется потоково в `<name>.zip.age` (age, recipient scrypt passphrase). До шифрования на диске назначения временно лежит незашифрованный `.zip.partial` (§4.7): UI, CLI и `README.txt` об этом предупреждают; после успешного шифрования он удаляется. Формат `dir` + шифрование не поддерживается (UI блокирует комбинацию).
- **FR-10-11** — `report.html` самодостаточен (инлайн CSS, без JS или с минимальным инлайн JS, без сетевых ресурсов). Содержит: сводку, список сохранённого, пропущенные и заблокированные файлы, ошибки, **чек-лист ручных действий** (§4.8).
- **FR-10-12** — В бэкап пишется `README.txt` (ru+en): что это, как восстановить SaveKeeper'ом, как вручную.
- **FR-10-13** — Прогресс: `Event::BackupProgress` (SPEC-01 §4.5) с троттлингом, по байтам и файлам. Системные экспорты считаются как 1 «файл» с неизвестным размером до выполнения.
- **FR-10-14** — Имя по умолчанию: `SaveKeeper-<MACHINE>-<YYYYMMDD-HHMM>.zip` (или папка без расширения). Недопустимые символы заменяются на `_`.
- **FR-10-15** — Cloud-only файлы (OneDrive Files On-Demand и т. п.; признак — SPEC-03 §4.2, `CloudState::CloudOnly` из `FsScanner::walk` или `sk_core::fs::cloud_state`, SPEC-02 §3.5) не открываются и не скачиваются: файл пропускается, в манифест — `errors[code=cloud_only]`, находка `partial`, в отчёте — число и размер пропущенных файлов. То же правило соблюдают копирующие экспортёры SPEC-06 (`fonts`, `hosts`, `powershell-modules`; warning `issue.system.cloud_only` {path}).

### 3.2 Нефункциональные
- **NFR-10-01** — Пропускная способность ≥ 80% от скорости последовательного копирования диска для крупных файлов (уровень сжатия 6). Уже сжатые форматы (`.zip .7z .rar .jpg .png .mp4 .mkv .mp3 .gz .zst .pak`) пишутся методом `Stored`.
- **NFR-10-02** — Память ≤ 200 МБ независимо от размера бэкапа. Файлы стримятся буфером 1 МиБ, список файлов в памяти не держится (кроме записей манифеста, ~200 байт на файл). Исключение — вычисление ключа scrypt при шифровании (§4.7): кратковременно ещё 256 МиБ.
- **NFR-10-03** — Zip открывается встроенным Проводником Windows 10/11 и 7-Zip. Для zip64 с Проводником проверено (Win10 22H2+ поддерживает zip64 на чтение).
- **NFR-10-04** — Имена в zip хранятся в UTF-8 с флагом EFS (bit 11), разделитель `/`.
- **NFR-10-05** — Принцип P1: ни один исходный файл не открывается на запись и не модифицируется (в том числе не меняется atime; используем `FILE_READ_ATTRIBUTES | GENERIC_READ`). atime не восстанавливается явно (для этого нужен `FILE_WRITE_ATTRIBUTES`, что противоречит P1); обновит ли его ОС, зависит от настроек тома. Тесты проверяют неизменность mtime, ctime и атрибутов.

## 4. Дизайн

### 4.1 Публичный API

```rust
// sk-backup
pub struct BackupRequest {
    pub report: Arc<ScanReport>,           // SPEC-02 §6
    pub selection: BTreeSet<FindingId>,    // выбранные находки
    pub target: BackupTarget,
    pub options: BackupOptions,
}

pub struct BackupTarget {
    pub parent_dir: PathBuf,               // куда писать
    pub name: String,                      // без расширения; расширение добавляется по формату
}

pub struct BackupOptions {
    pub format: BackupFormat,              // Zip | Dir
    pub compression_level: u8,             // 0..=9, из config.backup.compression_level
    pub encryption: Option<Passphrase>,    // только для Zip; Passphrase = secrecy::SecretString
    pub verify: bool,
    pub keep_partial_on_cancel: bool,
    pub retry_locked: RetryPolicy,         // {attempts: 3, delays_ms: [200, 500, 1000]}
}

pub struct BackupEstimate {
    pub total_bytes: u64,                  // сумма TargetStats.total_bytes выбранного (+ оценка экспортов)
    pub file_count: u64,
    pub estimated_archive_bytes: u64,      // total_bytes * коэффициент сжатия по категориям (§4.6)
    pub free_bytes: u64,
    pub fs_kind: FsKind,                   // Ntfs | ExFat | Fat32 | ReFs | Network | Other(String)
    pub largest_file_bytes: Option<u64>,   // если известно из скана, иначе None
    pub blockers: Vec<EstimateBlocker>,    // InsufficientSpace | FsLimit{..} | TargetInsideSource{finding} | EncryptWithDir | NotWritable
    pub warnings: Vec<EstimateWarning>,    // Sensitive{count} | RequiresElevation{ids} | LargeSelection | TargetOnSystemDrive | TargetOnSystemDisk | StalePartial{..} | ExclusionsChanged …
}

pub fn estimate(req: &BackupRequest) -> Result<BackupEstimate, BackupError>;

// T-10-16
pub struct SizeEstimate { pub total_bytes: u64, pub file_count: u64, pub estimated_archive_bytes: u64, pub required_bytes: u64 }
pub fn estimate_size(report: &ScanReport, selection: &BTreeSet<FindingId>, format: BackupFormat, compression_level: u8, encrypt: bool) -> SizeEstimate;
// Находки, которые считает estimate_size, и размер каждой: по ним UI считает SelectionTotals (SPEC-11 T-11-04)
pub fn counted_findings<'a>(report: &'a ScanReport, selection: &BTreeSet<FindingId>) -> Vec<(&'a Finding, u64)>;
pub fn remove_stale_partial(path: &Path) -> Result<(), BackupError>;

pub struct BackupResult {
    pub output_path: PathBuf,              // итоговый файл/папка
    pub manifest: BackupManifest,          // §4.4
    pub status: BackupStatus,              // Complete | CompleteWithIssues | Incomplete | VerifyFailed
}

// Реализация в sk-backup, вызывается из sk-engine::BackupJob::run
pub async fn run_backup(req: BackupRequest, ctx: &BackupContext) -> Result<BackupResult, BackupError>;

/// Окружение и зависимости бэкапа. Собирает sk-engine; в тестах — фейки.
#[derive(Clone)]
pub struct BackupContext {
    pub env: Arc<Environment>,             // SPEC-02 §3.3: шаблоны путей, is_elevated
    pub scanner: Arc<dyn FsScanner>,       // SPEC-03 §4.1: walk фазы файлов
    pub excludes: Arc<dyn PathFilter>,     // те же глобальные исключения, что в фазе Measure
    pub excludes_names_only: Arc<dyn PathFilter>, // тот же набор после ExcludeSet::names_only (SPEC-03 §4.5)
    pub registry: Arc<dyn RegistryReader>, // SPEC-02 §3.4: write_reg_values
    pub exporters: Arc<dyn ExportRunner>,
    pub elevation: Arc<dyn ElevationBroker>, // SPEC-14 §4.5
    pub data_dir: PathBuf,                 // savekeeper-data: временная папка при сетевом или длинном пути
    pub app_version: String,               // в manifest.json (SPEC-14 §4.6)
    pub ui_language: UiLanguage,           // config.ui.language; Auto — по языку Windows (ru-* → ru, иначе en)
    pub events: EventSink,
    pub cancel: CancellationToken,
}

/// Абстракция над SPEC-06, чтобы тестировать без реальных winget/netsh.
#[async_trait]
pub trait ExportRunner: Send + Sync {
    /// Выполняет экспорт в out_dir (SPEC-06 §4.1 SystemExporter::run).
    /// ExportResult и ExportError — типы sk-system: файлы с размером и blake3, warnings, restore_hint.
    async fn run(&self, exporter_id: &str, params: &serde_json::Value, out_dir: &Path, cancel: &CancellationToken)
        -> Result<ExportResult, ExportError>;
    /// Задача хелпера; None — обычный `run` (SPEC-06 §4.1 SystemExporter::elevated_task).
    fn elevated_task(&self, exporter_id: &str, out_dir: &Path) -> Option<ElevatedTask>;
    /// ExportResult из итога задачи хелпера (SystemExporter::elevated_result в `spawn_blocking`).
    async fn elevated_result(&self, exporter_id: &str, out_dir: &Path, outcome: ElevatedOutcome, cancel: &CancellationToken)
        -> Result<ExportResult, ExportError>;
}

/// Повтор только для заблокированных файлов из результата (FR-10-06). Работает с .partial до финализации.
pub async fn retry_locked(session: &mut BackupSession, ctx: &BackupContext) -> Result<RetryOutcome, BackupError>;
```

`sk-engine::BackupJob::run(report, selection, target, events, cancel)` (SPEC-01 §4.4)
собирает `BackupRequest` из конфига и передаёт в `run_backup` вместе с `BackupContext` (`ExportRunner` — над `sk-system`).

Warnings из `ExportResult` не меняют схему манифеста: `issue.system.cloud_only` → `errors[code=cloud_only]` (FR-10-15), остальные хранятся в `BackupSession` и попадают в `report.html` (раздел «Требует внимания») и `logs/backup.log`.

`BackupSession` — внутреннее состояние между фазами «запись» и «финализация». Благодаря ему
UI может предложить повтор заблокированных до финализации. Жизненный цикл:
`open → write_all → [retry_locked]* → finalize (manifest, report, verify, encrypt, rename)`.
В простом API `run_backup` это делается целиком. Для UI есть разбитый API:

```rust
pub async fn begin(req: BackupRequest, ctx: &BackupContext) -> Result<BackupSession, BackupError>;   // до конца write_all
pub async fn finalize(session: BackupSession, ctx: &BackupContext) -> Result<BackupResult, BackupError>;
pub fn abort(session: BackupSession, keep_partial: bool) -> Result<(), BackupError>;

pub struct RetryOutcome { pub saved: u64, pub locked: u64, pub failed: u64 }
impl BackupSession {
    pub fn locked(&self) -> Vec<LockedEntry>; // ещё не сохранённые, с процессами
    pub fn partial_path(&self) -> &Path;
}
pub fn default_backup_name(machine: &str, at: OffsetDateTime) -> String; // FR-10-14
```

Уточнения (T-10-10):
- `BackupResult.manifest.entries` пуст: записи о файлах есть только в `manifest.json` (NFR-10-02). `totals.archive_bytes` в результате — итоговый размер, в самом файле — размер контейнера до записи `manifest.json`.
- `BackupError`: `Blocked { blockers }` (блокеры `estimate`), `Cancelled`, `DiskFull { required_bytes }`, `TargetLost`, `Rename`, `EntryLog { partial }`, `Unverified { partial, source }`, `Cleanup { paths, cause }`. У `Cancelled`, `DiskFull` и `TargetLost` есть `partial: Option<PathBuf>` — сохранённый `.partial`.
- Все `errors[].message` перед записью проходят один общий шаг (с T-02-16 — `sk_core::privacy::MessageCleaner`, SPEC-02 §4.2): пути известных папок заменяются шаблонами, затем `redact`; имя папки профиля, отличное от имени учётной записи, тоже скрывается.

Уточнения (T-10-14):
- Предупреждения экспортов, кроме `cloud_only`, дополнительно отправляются как `Event::Issue`.
- Публичны `stale_partials` (поиск незавершённых бэкапов, в том числе в data-dir) и `MIN_PASSPHRASE_CHARS`.

Уточнения (T-10-12):
- `BackupResult.unencrypted_copy: Option<PathBuf>` — незашифрованный `.zip.partial`, который не удалось удалить после шифрования или который остался незашифрованным при статусе `VerifyFailed`. UI и CLI обязаны показать этот путь.
- `BackupError`: `PassphraseTooShort { min_chars }` (до создания файлов); `NotEncrypted { partial, source }` — бэкап записан, но не зашифрован, `partial` — готовый незашифрованный `.zip.partial`; у `Rename` есть `unencrypted_copy: Option<PathBuf>`.
- У `NotEncrypted` и `Rename` есть `manifest: Box<BackupManifest>` записанного бэкапа (T-11-11): вызывающая сторона показывает, что не сохранено. Иначе потери остались бы незамеченными.

Уточнения (T-13-01):
- Публичны `is_valid_archive_path` (путь такой, какой пишет бэкап, §4.2) и `MAX_WORK_FACTOR` (22, §4.7) — для чтения бэкапа в `sk-restore`.

### 4.2 Структура бэкапа

```
SaveKeeper-DESKTOP-01-20260928-1430.zip      (или папка с тем же содержимым)
├── manifest.json            # §4.4 — пишется последним (в zip — последней записью)
├── report.html              # §4.8
├── README.txt               # FR-10-12
├── files/
│   ├── 3fa2c9e01b7d44aa/     # FindingId (SPEC-02 §2.7)
│   │   └── <относительные пути от корня FileSet>
│   │       └── SL2/ER0000.sl2
│   └── 91bd0f7e2c3a1188/     # Target::File → один файл с исходным именем
│       └── settings.json
├── registry/
│   └── 5c1e.. .reg          # <FindingId>.reg, UTF-16LE с BOM (формат reg.exe export)
├── system/
│   ├── winget/
│   │   └── winget.json
│   ├── wifi/
│   │   └── Wi-Fi-HomeNet.xml
│   └── <exporter_id>/...    # то, что вернул ExportRunner
└── logs/
    └── backup.log           # обезличенный лог сессии бэкапа
```

- Пути внутри `files/<id>/` — это относительные пути от `resolved` корня `FileSet`, с разделителем `/`.
- Для `Target::File` внутри `files/<id>/` лежит один файл с исходным именем.
- Имена, недопустимые в zip или на целевой ФС (`CON`, `aux.txt`, завершающие точки и пробелы), экранируются: `CON` → `CON~sk`. Исходное имя сохраняется в манифесте (`original_name`).
  Правила экранирования (покомпонентно): зарезервированное имя устройства (`CON`, `PRN`, `AUX`, `NUL`, `COM0-9`, `COM¹²³`, `LPT…`, `CONIN$`, `CONOUT$`, без учёта регистра и расширения) получает `~sk` после части до первой точки (`aux.txt` → `aux~sk.txt`); имя с завершающей точкой или пробелом получает `~sk` в конце (`a.` → `a.~sk`); символы `<>:"/\|?*` и управляющие → `%XX`; компонент `..` → `..~sk`. Абсолютный или пустой относительный путь — ошибка `name_invalid`.
  `original_name` — исходный относительный путь внутри `files/<id>/` (или `system/<exporter>/`) с разделителем `/` (для `Target::File` — имя файла); заполняется, если экранирован хотя бы один компонент.
- Файлы выбранной находки, которые попадают под другую выбранную находку (вложенность), пишутся **один раз**, в самую специфичную находку. Слияние выполнено в SPEC-09 (`children`), но `sk-backup` дополнительно проверяет дубли через `PathSet` (SPEC-01 §4.3).

### 4.3 Алгоритм записи

```mermaid
flowchart TD
  A[estimate] -->|blockers?| X[Err]
  A --> B[create target.partial]
  B --> C[phase: exports — SystemExport через ExportRunner во временную папку]
  C --> D[phase: registry — reg export каждой ветки]
  D --> E[phase: files — ленивое перечисление и стрим]
  E --> F{locked?}
  F -->|да| G[BackupSession: offer retry_locked]
  F -->|нет| H[finalize]
  G --> H
  H --> H1[write report.html, README.txt, logs]
  H1 --> H2[write manifest.json последним]
  H2 --> H3{verify}
  H3 -->|ok| H4{encrypt?}
  H3 -->|fail| Y[status=verify_failed, оставить .partial]
  H4 -->|да| H5[stream zip → .zip.age.partial, удалить zip.partial]
  H4 -->|нет| H6[rename .partial → итог]
  H5 --> H6
```

1. **Порядок фаз:** экспорты → реестр → файлы. Экспорты быстрые, и если что-то пойдёт не так, пользователь узнает об этом рано. Экспорт, у которого `elevated_task` возвращает задачу, всегда выполняется через `BackupContext.elevation` (SPEC-14 §4.5; у процесса с правами — `AlreadyElevatedBroker`), прямой `run` для него не вызывается. Если пользователь отказал в UAC, экспорт записывается в `errors` с кодом `elevation_denied`, бэкап продолжается.
2. **Реестр:** `sk_system::export_registry` (SPEC-06 §4.1), то есть `reg.exe export "<HIVE>\<key>" <tmp>.reg /y` (надёжнее и совместимее собственного сериализатора). `recursive=false` не поддерживается `reg.exe`. В этом случае используется собственный экспорт значений ключа в формат `.reg` v5 (функция `write_reg_values`); значения читаются без потерь через `RegistryReader::exact_values` (SPEC-02 §3.4), без `winreg`. Код выхода ≠ 0 записывается в `errors`.
3. **Файлы:** для каждой находки в порядке `category order → score desc` (важное первым: при нехватке времени и отмене важное уже записано):
   - перечисление через `FsScanner::walk(root, include, exclude)` (SPEC-03 §4.1) — итератор, без материализации списка;
   - символические ссылки и junction не разыменовываются (как в SPEC-03, `follow_symlinks=false`). Ссылка записывается в манифест как `kind: "symlink"` с `link_target`, но содержимое не копируется;
   - открытие файла по FR-10-05, стрим в `zip::ZipWriter` (`large_file(true)` для > 4 ГиБ) или `std::io::copy` в папку. blake3 считается «на лету» тем же проходом (`HashingReader` — tee на чтении);
   - после копирования проверяется, что `mtime` и размер не изменились во время чтения. Если изменились, запись получает флаг `changed_during_read` и предупреждение (файл всё равно сохранён);
   - mtime и атрибуты: zip хранит mtime в extended timestamp (0x5455) и NTFS extra field (0x000a). Для `dir` выставляются `SetFileTime` и атрибуты `READONLY|HIDDEN|SYSTEM|ARCHIVE`.
4. **Проверка отмены** — между файлами и каждые 8 МиБ внутри большого файла.

Открытие источника (T-10-05):
- Порядок: проверка отмены → `sk_core::fs::cloud_state` (cloud-only не открывается, FR-10-15) → открытие с ретраями. Ожидание ретрая делится на шаги по 50 мс с проверкой отмены; индекс за концом `delays_ms` берёт последнюю задержку, пустой список — без ожидания.
- Флаги: дополнительно `FILE_FLAG_OPEN_NO_RECALL | FILE_FLAG_OPEN_REPARSE_POINT` (как в SPEC-03); открытая папка или ссылка → `errors[code=io]`. Плейсхолдер облака с локальным содержимым считается файлом. Через std `OpenOptionsExt` на `to_extended(path)`, без FFI.
- Ретраи — только на открытие. Нарушение блокировки при чтении (`LockFileEx`, ошибки 32/33) — ретрай всей записи по той же политике (T-10-07).
- Коды: 206 → `path_too_long`, NotFound → `not_found`, PermissionDenied → `access_denied`, 32/33 → `locked[]`, прочее → `io`.
- `changed_during_read`: прочитано не столько байт, сколько было при открытии, или у открытого дескриптора изменились размер или mtime; если метаданные не читаются повторно — `true`.

Сессия, уточнения (T-10-10):
- **Временная папка** экспортов и реестра — рядом с `.partial`: `<имя>.tmp[-N].partial`; при сетевом назначении или пути длиннее 150 символов — `<data-dir>/backup.tmp[-N].partial`. Удаляется до фазы файлов, при неудаче — повторно при финализации. Если удалить не удалось: `errors[io]` с `finding_id = null`, при отмене или сбое — `BackupError::Cleanup`. В итоговый бэкап она не попадает.
- **Итоговое имя** занимается через `sk_core::fs::rename_new` (SPEC-02 §3.7), то есть без замены существующего; если имя появилось во время работы, берётся следующий суффикс. Старый `.partial` не используется и не удаляется.
- Отмена после записи `manifest.json` не действует: бэкап завершается. С шифрованием отмена действует, пока зашифрованный файл не получил итоговое имя; сохранённый при этом `.zip.partial` — готовый бэкап, его статус не меняется на `incomplete`.
- **Готовый контейнер не удаляется.** Сброс на диск идёт через тот же дескриптор, которым писались данные, до его закрытия. После закрытия полного контейнера никакая ошибка (кратко открытый антивирусом файл, занятое имя) его не удаляет: `.partial` остаётся, путь возвращается в ошибке.
- **Сверка журнала:** сессия помнит число и общую длину записей, добавленных в `entries.jsonl`. При финализации журнал должен совпасть точно, включая blake3 добавленных строк (T-10-11), иначе `BackupError::EntryLog { partial }`: итоговое имя не присваивается, контейнер сохраняется. Сохранённый контейнер получает манифест со `status: incomplete` и `errors[io]`, повреждённый журнал остаётся рядом. Оборванный хвост отбрасывается только для `status: incomplete`.
- Путь временной папки в `errors[].source` и `Event::Log` — без имени пользователя; настоящий путь есть только в `BackupError::Cleanup`.
- Удаляется только созданное самой сессией, по ссылкам не следуя.

Этапы (T-10-15, `BackupPhase` — SPEC-01 §4.5):
- `BackupPhaseStarted` отправляется перед каждым этапом, пропущенные этапы событий не дают. «Повторить» шлёт `Files` ещё раз.
- `Exports`, `Registry` и `Files` ведут общий счётчик `BackupProgress`. `Verify`, `Encrypt` и `CheckEncrypted` начинают его с нуля.
- `Finish` отправляется сразу после последней проверки отмены: дальше отмена не действует.
- CLI показывает название этапа рядом с прогрессом.
- Уточнения (T-10-15): `Verify` отправляется после сброса контейнера на диск. «Повторить» без занятых файлов событий не даёт. При `verify_failed` после `Verify` сразу идёт `Finish`, даже если выбрано шифрование. `Finish` отправляется один раз.
- **Сон:** `BackupSession` держит `KeepAwake` (SPEC-02 §3.9) от `begin` до завершения или `abort`, в том числе пока ждёт ответа. Ошибка запроса — только в `logs/backup.log`; в сохранённом незавершённом `.partial` этого лога нет.

Верификация, уточнения (T-10-11):
- `logs/backup.log` (T-10-14) обезличен, не больше 1 МиБ, пишется и проверяется как `report.html`. В сохранённом незавершённом `.partial` его нет.
- `report.html` и `README.txt` (T-10-13) пишутся после удаления временной папки, до верификации, и проверяются вместе с остальными файлами, но в манифест, `totals` и `checked_files` не входят. Результат проверки в отчёт не попадает: отчёт отсылает к `manifest.json`.
- Контейнер завершается без `manifest.json` и сбрасывается на диск, затем открывается заново другим дескриптором и сверяется с журналом (blake3 строк), `.reg`-файлами находок и `exports.files`: наличие, размер, blake3; у zip — и оглавление. Дескриптор записи zip остаётся открытым, чтобы файл не подменили. Затем `manifest.json` с результатом дописывается последней записью: в zip меняются только байты с начала старого оглавления. После этого манифест и оглавление перечитываются, и только потом выполняется переименование.
- Записи читаются потоком; в памяти — 16 байт на имя (`dir`) или оглавление zip. На Windows чтение идёт мимо кэша ОС (`FILE_FLAG_NO_BUFFERING`). Обычное чтение — только если диск такой режим не поддерживает; ошибка чтения (CRC, сбой устройства) никогда не обходится чтением из кэша.
- **Оглавление zip** сверяется побайтно: байты от его начала до конца файла, прочитанные с диска, равны записанным (blake3) — и до, и после добавления манифеста. Прежние записи оглавления после добавления манифеста сравниваются с первыми по смыслу (имя, смещение, настоящие размеры, CRC, метод, время, флаги, атрибуты, прочие extra fields): `zip` может переписать zip64-поля в другой верной форме. У локальных заголовков сверяются все поля, которые дублирует оглавление.
- **Лишнее в контейнере:** в zip лишняя запись или дубль имени — расхождение. В `dir` посторонний файл (`desktop.ini`, `Thumbs.db`) сохранённым данным не вредит: `errors[io]`, статус `complete_with_issues`, файл не удаляется. Ссылка на месте папки с сохранёнными файлами — расхождение: сами файлы лежат вне бэкапа.
- Файл, занятый другой программой, открывается с ретраями по `retry_locked`; не открылся — расхождение с `actual_blake3 = null`.
- **После начала завершения контейнера** (все файлы записаны) и далее `.partial` и журнал удаляет только отмена (по `keep_partial_on_cancel`). Любая другая ошибка, в том числе нехватка места при добавлении манифеста, их сохраняет и возвращает путь.
- Расхождение не удаляет контейнер, итоговое имя не присваивается (FR-10-09): `output_path` — путь `.partial`. Если повреждено оглавление zip, контейнер не изменяется: манифеста в нём нет, `entries.jsonl` остаётся рядом, статус `verify_failed` — в `BackupResult`.
- Контейнер не читается целиком (диск извлечён, файл занят) → `BackupError::Unverified`, `.partial` сохраняется всегда.
- Статусу внутри `.partial` верить нельзя: итог определяет только верификация.

Фаза экспортов, уточнения (T-10-09):
- **Порядок** — `sk_system::registry()` (`programs` читает файл `winget`), неизвестные id после них, `checklist` последним; внутри одного экспортёра — как в фазе файлов. Находки с одним экспортёром делят папку `system/<exporter_id>/`; повтор имени файла → `errors[name_invalid]`, ничего не перезаписывается.
- **Временная папка** — параметр фазы: существующая, локальная, с коротким путём, сама является или лежит внутри data-dir либо папки `*.partial` (требование хелпера, SPEC-14 §4.5); для сетевого назначения — data-dir. В ней создаётся `exports[-N]/<exporter_id>/`; папка удаляется в конце фазы, в том числе при ошибке и отмене (в ней могут быть ключи Wi-Fi). До конца фазы нужно место под полную копию экспортов.
- **Упаковка** не следует по ссылкам; `size` и `blake3` считаются по записанным байтам.
- **Статусы:** `NotAvailable` или результат без файлов и ошибок → `exports.status = unavailable`, находка `skipped` + `export_failed`; отказ в UAC, `Unsupported` или `NeedsElevation` → `elevation_denied`, находка `failed`; прочая ошибка экспортёра → `failed` + `export_failed`; ошибка временной папки → `failed` + `io`; файл экспорта, который не удалось упаковать, → ошибка с кодом этого файла (`io`, `not_found`, `access_denied`, `path_too_long`; ссылка или папка — `io`; путь вне папки экспорта — `name_invalid`); не сохранён ни один файл → экспорт и находка `failed`; сохранён хотя бы один файл → `complete`, находка `partial`, если есть ошибки; только cloud-only → экспорт `failed`, находка `partial`.

Фаза реестра, уточнения (T-10-08):
- Порядок находок — как в фазе файлов. У ошибок реестра `source = null`.
- Ключа нет → `skipped` + `not_found`; `key_state = AccessDenied` → `failed` + `access_denied`; код выхода ≠ 0 или таймаут → `failed` + `export_failed`; ошибка временного файла → `failed` + `io`. Ключ без значений → `complete`. Ветка сохранена не полностью (`is_whole = false` у `ExportedBranch` или, при `recursive = false`, у `ExportedValues`; SPEC-06 §4.5) → файл в бэкапе, `partial` + `incomplete`; так же — warning `issue.system.registry_incomplete` в фазе экспортов.
- `write_reg_values` пишет сразу в контейнер через сериализатор `sk_system::reg_values_file` (SPEC-06 §4.1). Временная папка для `reg.exe` — параметр фазы: она существует. Обычный путь длиннее MAX_PATH `reg.exe` не принимает, поэтому путь короткий либо расширенный (`\\?\`).

Фаза файлов, уточнения (T-10-07):
- **Исключения** — как в `measure`: если корень находки покрыт исключением по полному пути (`explicit_root`, SPEC-03 §4.5), обход идёт с `excludes_names_only`, иначе с `excludes`. Лимитов глубины и числа записей у обхода в бэкапе нет.
- **Порядок** категорий — SPEC-09 §4.8; при равенстве — порядок отчёта.
- **Дедуп:** файл достаётся находке с самым глубоким корнем, которая его выбирает и чей обход его действительно запишет (с учётом её фильтра исключений; пустые папки записывают только находки без `include`); при равных корнях — той, у которой задан `include`, затем более ранней. Находка, все файлы которой сохранены в других находках, — `complete` с 0 файлов.
- **Статусы находок:** нет файлов, нет корня или нет файла `Target::File` → `skipped` + `errors[not_found]`; сохранено не всё → `partial`; не сохранено ничего → `failed`, но если причина только в cloud-only — `partial` (FR-10-15).
- **Ссылки:** только запись в манифесте; ссылка на папку записывается независимо от `include`, к ссылке на файл `include` применяется. `link_target`: абсолютный путь и путь от корня диска (`\Users\…`) хранятся как шаблон; относительный — как есть, но если он выходит за корень находки, то тоже как шаблон. Имя пользователя в `link_target` не попадает: если оно осталось после преобразования, применяется `sk_core::privacy::redact`. Если ссылка — сам корень находки, `archive_path` = `files/<id>`, находка `skipped` + `not_found`. Неизвестный reparse-тег дополнительно даёт `errors[io]`.
- **Записи `dir`** — только для действительно пустых папок и только при пустом `include`.
- **Коллизия имён** после экранирования → `errors[name_invalid]`, второй файл не сохраняется.
- **`source`** = шаблон корня + относительный путь; `{` и `}` в именах пишутся как `%7B` и `%7D`, иначе шаблон не разбирается. Настоящее имя остаётся в `archive_path`.
- **`entries.jsonl`:** для `dir` — внутри `.partial`; для `zip` `.partial` — файл, поэтому журнал лежит рядом: `<name>.zip.partial.entries.jsonl`. Он удаляется вместе с `.partial` или после финализации.

Контейнер пишется через внутренний (`pub(crate)`) трейт `ArchiveSink` (`ZipSink`/`DirSink`): ошибка чтения источника — запись откатывается, бэкап продолжается; ошибка записи — остановка; отмена проверяется в цикле копирования каждые 8 МиБ. Детали (T-10-04):
- zip: zip64-заголовок локальной записи, если ожидаемый размер ≥ 2 ГиБ (запас на рост файла при чтении); флаг EFS у не-ASCII имён (ASCII-имена одинаковы в UTF-8 и CP437); DOS-время — локальное (при ошибке — UTC); атрибуты — MS-DOS external attributes; в NTFS extra field atime = mtime; при `compression_level = 0` всё `Stored`.
- `dir`: время — через `File::set_times` (mtime, ctime), атрибуты — `sk_core::fs::set_attributes` (SPEC-02 §3.7); запись без атрибутов получает `NORMAL` (снимается `ARCHIVE`, который Windows ставит новым файлам). Существующий файл назначения не перезаписывается.

### 4.4 manifest.json v1

```jsonc
{
  "format": "savekeeper-backup",
  "schema_version": 1,
  "status": "complete",                 // complete | complete_with_issues | incomplete | verify_failed
  "backup_id": "7b1c1f4e-...-uuid",
  "scan_id": "a1b2...-uuid",            // из ScanReport
  "app_version": "0.1.0+g1a2b3c4",
  "created_at": "2026-09-28T14:30:12Z",
  "finished_at": "2026-09-28T14:41:57Z",
  "container": { "format": "zip", "encrypted": false, "compression_level": 6 },
  "environment": {                      // EnvironmentSnapshot (SPEC-02 §6), обезличенный
    "os": { "product": "Windows 11 Pro", "display_version": "24H2", "build": "26100.2033", "arch": "x86_64", "ui_language": "ru-RU" },
    "machine_name": "DESKTOP-01",
    "known_folders": { "DOCUMENTS": "{ONEDRIVE}\\Документы", "SAVED_GAMES": "{HOME}\\Saved Games" },
    "drives": [{ "letter": "D", "kind": "fixed", "fs": "NTFS", "label": "Data", "volume_serial": 305419896 }],
    "launchers": [{ "id": "steam", "root": "{PROGRAMFILES_X86}\\Steam", "game_count": 12 }],
    "is_elevated": false
  },
  "findings": [                         // снапшот выбранных Finding (SPEC-02 §2.1), без resolved-путей
    {
      "id": "3fa2c9e01b7d44aa",
      "title": "ELDEN RING — сохранения",
      "category": "game_save",
      "app": { "id": "elden-ring", "name": "ELDEN RING", "kind": "game", "source_ids": { "steam": "1245620" } },
      "target": { "kind": "file_set", "root": "{APPDATA}\\EldenRing", "include": [], "exclude": [] },
      "sensitivity": "none",
      "archive_dir": "files/3fa2c9e01b7d44aa",
      "stats": { "total_bytes": 28311552, "file_count": 4 },
      "status": "complete"              // complete | partial (есть locked/errors) | failed | skipped
    },
    {
      "id": "5c1e0a9d3b2f7e61",
      "title": "PuTTY — сессии",
      "category": "app_config",
      "target": { "kind": "registry", "hive": "hkcu", "key": "Software\\SimonTatham\\PuTTY", "recursive": true },
      "archive_path": "registry/5c1e0a9d3b2f7e61.reg",
      "size": 4312,                     // размер и blake3 файла .reg (только registry)
      "blake3": "77ac…64hex",
      "status": "complete"
    }
  ],
  "entries": [                          // один объект на файл; порядок = порядок записи
    {
      "finding_id": "3fa2c9e01b7d44aa",
      "kind": "file",                   // file | dir (пустая папка) | symlink
      "source": "{APPDATA}\\EldenRing\\76561198000000000\\ER0000.sl2",
      "archive_path": "files/3fa2c9e01b7d44aa/76561198000000000/ER0000.sl2",
      "original_name": null,            // заполняется, если имя экранировано
      "size": 28311552,
      "mtime": "2026-09-27T22:10:04.123Z",
      "ctime": "2025-03-01T10:00:00Z",
      "attributes": ["archive"],        // readonly | hidden | system | archive
      "blake3": "b3f1…64hex",
      "flags": []                       // changed_during_read | non_utf8_path | name_escaped
    }
  ],
  "exports": [
    {
      "finding_id": "e0c47a1f9b8d2233",
      "exporter_id": "winget",
      "params": {},
      "files": [{ "archive_path": "system/winget/winget.json", "size": 18211, "blake3": "…" }],
      "status": "complete",             // complete | failed | elevation_denied | unavailable
      "elevated": false
    }
  ],
  "locked": [                           // не удалось прочитать из-за блокировки
    { "finding_id": "…", "source": "{LOCALAPPDATA}\\Google\\Chrome\\User Data\\Default\\History",
      "processes": [{ "name": "chrome.exe", "pid": 1234, "app_name": "Google Chrome" }] }
  ],
  "errors": [
    { "finding_id": "…", "source": "{HOME}\\…", "code": "access_denied", "message": "Access is denied. (os error 5)" }
  ],
  "totals": { "files": 18234, "bytes": 3221225472, "archive_bytes": 1987654321, "locked": 1, "errors": 1 },
  "verification": { "performed": true, "ok": true, "checked_files": 18234, "mismatches": [] }
}
```

- Для `manifest.json` генерируется JSON Schema (`schemars`) в `specs/schemas/backup-manifest-v1.schema.json`. Этот файл — контракт для SPEC-13.
- `source` всегда `PathTemplate` (SPEC-02 §3). Абсолютные пути с именем пользователя в манифест не попадают.
- Для `Target::Registry` в `ManifestFinding` заполняются `archive_path`, `size` и `blake3` файла `.reg` (необязательные поля; нет файла — нет полей). Верификация проверяет их наравне с `entries` и `exports.files`; в `totals.files` и `totals.bytes` файл учитывается.
- `exports[].files[]` имеет необязательное поле `original_name` (как в `entries`): заполняется, если имя экранировано (§4.2).
- `totals.archive_bytes` — размер контейнера до записи `manifest.json`.
- `verification.mismatches` — не больше 1000, число остальных — в `errors[io]`. `expected_blake3 = null` — лишняя запись, дубль имени или нет пустой папки; пустой `archive_path` — оглавление zip.
- Коды ошибок (`code`): `access_denied`, `not_found`, `locked`, `io`, `path_too_long`, `name_invalid`, `export_failed`, `incomplete`, `elevation_denied`, `cloud_only`, `cancelled`.
- Типы в Rust: `BackupManifest`, `ManifestFinding`, `ManifestEntry`, `ManifestExport`, `LockedEntry`, `ManifestError`, `Verification` — `serde` + `specta`.
- Большие манифесты (≥ 100 тыс. записей) пишутся потоково: записи `entries` накапливаются во временном файле JSON Lines (`.partial/entries.jsonl`) и при финализации склеиваются в итоговый JSON без загрузки в память.

### 4.5 Заблокированные файлы и Restart Manager

```rust
// sk-backup::lockers — безопасная обёртка над sk_core::win::restart_manager (SPEC-02 §3.8)
pub fn find_lockers(paths: &[PathBuf]) -> Result<Vec<(PathBuf, Vec<LockingProcess>)>, RmError>;
pub struct LockingProcess { pub pid: u32, pub name: String, pub app_name: String, pub app_type: RmAppType }
```
- FFI — только в `sk-core::win` (SPEC-00 §7.1); вне Windows — заглушка с пустыми списками.
- `RmGetList` возвращает процессы на всю сессию, без привязки к файлам. Поэтому сначала одна RM-сессия на батч до 64 путей; если процессы есть, для каждого пути батча открывается своя сессия. `RmGetList` вызывается повторно при `ERROR_MORE_DATA`.
- Уточнения (T-10-06): результат — по элементу на каждый путь, в том же порядке; пустой список — процессы не найдены или путь слишком длинный для Restart Manager (SPEC-02 §3.8). Передаются только файлы, не папки. `RmError` — структура с `source: io::Error`.
- Процессы группируются по приложению. UI показывает: «Закройте Google Chrome (3 файла) и нажмите "Повторить"».
- SaveKeeper **никогда** не завершает чужие процессы сам (без `RmShutdown`).
- Частые случаи (для подсказок в i18n): браузеры (профиль), Steam (`config/*.vdf`), Discord, Outlook (`.ost/.pst`), запущенные игры.

### 4.6 Оценка размера и места
- `total_bytes` — сумма `TargetStats.total_bytes` выбранных находок (уже без дублей вложенности). Если `stats == None`, находка считается «неизвестного размера» и получает предупреждение.
- Коэффициенты сжатия для `estimated_archive_bytes`: `GameSave 0.6`, `AppConfig 0.3`, `AppData 0.7`, `UserFiles 0.95`, `DevEnvironment 0.5`, прочие `0.8`. Это грубая оценка для UI.
- Свободное место: `GetDiskFreeSpaceExW(parent_dir)` → `free_bytes`. Для zip требуется `free ≥ estimated_archive_bytes × 1.1 + 50 МиБ`; для `dir` — `total_bytes × 1.05 + 50 МиБ`. С шифрованием: так как .age пишется потоком из zip.partial, нужно место на **оба** файла одновременно — `× 2` (открытый вопрос §9: потоковое шифрование без промежуточного zip).
- ФС: `GetVolumeInformationW` → имя ФС. `FAT32`: проверка FR-10-04 по `largest_file_bytes` (если скан его знает) и по `estimated_archive_bytes`.
- `TargetInsideSource`: если `parent_dir` лежит внутри корня какой-либо выбранной `FileSet`, это блокер (иначе бэкап попадёт сам в себя).
- `TargetOnSystemDrive`: предупреждение «Бэкап на системном диске будет уничтожен при переустановке с форматированием».
- Уточнения реализации (T-10-03):
  - Сведения о томе — `sk_core::fs::volume_info` (SPEC-02 §3.6). Ошибка запроса тома для существующей папки → `Err(BackupError::Target)`. Отсутствующая папка → блокер `NotWritable`, `free_bytes = 0`, `fs_kind = Other("")`, проверки места и ФС не выполняются. Право записи проверяется созданием и удалением пустого `.savekeeper-write-test-<pid>-<n>.tmp` в `parent_dir`.
  - Неизвестная ФС → `FsKind::Other("")`; сетевой том → `Network` (без проверки FAT32).
  - `compression_level = 0` → коэффициент 1.0 для всех категорий. С шифрованием место: `(архив × 1.1 + 50 МиБ) × 2`.
  - `Registry`/`SystemExport` без `stats` считаются как 1 МиБ и 1 файл без `UnknownSize`; `FileSet`/`File` без `stats` → `UnknownSize`, размер 0.
  - Дубли вложенности: выбранная находка с тегом `nested`, входящая в `children` другой выбранной, не считается; альтернативы (`alternative`) считаются. Неизвестные `id` выбора игнорируются.
  - `Sensitive{count}` — выбранные с `Sensitivity::High` или категорией `Credentials`, только без шифрования. `RequiresElevation` — только если `environment.is_elevated == false`. `LargeSelection` — `total_bytes ≥ 100 ГиБ`; `HugeFile` — `largest_file_bytes` (для `Target::File` — `total_bytes`) > 50 ГиБ.
  - `StalePartial`: в `parent_dir` файлы `*.zip.partial`, `*.zip.age.partial`, папки `*.partial` и временные папки `*.tmp[-N].partial` (после аварии в них могут остаться ключи Wi-Fi), по имени. Признаки папок — в уточнениях T-10-16. Остатки в data-dir `estimate` не видит, их проверяет sk-engine (T-10-14).
  - Порядок блокеров: `EncryptWithDir`, `NotWritable`, `TargetInsideSource`, `InsufficientSpace`, `FsLimit` (файл, затем архив). Порядок предупреждений: `TargetOnSystemDrive`, `StalePartial`, `Sensitive`, `RequiresElevation`, `UnknownSize`, `HugeFile`, `LargeSelection`, `ExclusionsChanged` (T-10-17).
- `EstimateWarning::ExclusionsChanged` (T-10-17): `exclude_digest` отчёта (SPEC-02 §6) есть и не равен отпечатку текущего конфига. Бэкап применяет текущие исключения, поэтому часть выбранных файлов может в него не попасть. Добавляет `BackupJob::estimate`, последним в списке. У старых отчётов отпечатка нет, предупреждения тоже.
- Уточнения (T-10-16):
  - `estimate_size` — те же формулы, что в `estimate`, но без назначения. `estimate` вызывает её же, чтобы числа совпадали.
  - `EstimateWarning::TargetOnSystemDisk` — `system_disk && !system`. В порядке предупреждений — после `TargetOnSystemDrive`.
  - `StalePartial { path, modified: Option<OffsetDateTime>, bytes: Option<u64> }`. Для папок `bytes = None`: обход мог бы быть долгим.
  - `remove_stale_partial` перед удалением заново проверяет путь правилами `stale_partials`, не следует по ссылкам и удаляет также `<name>.zip.partial.entries.jsonl`. Не подходит под правила → ошибка, ничего не удалено.
  - Папка `*.partial` — наш остаток, только если выполнены оба условия, иначе она чужая: не показывается и не удаляется.
    1. На верхнем уровне нет ничего, кроме папок `files`, `registry`, `system`, `logs` и файлов `manifest.json`, `entries.jsonl`, `report.html`, `README.txt` (и `desktop.ini`, `Thumbs.db` от Проводника). Ссылка на месте любого из этих имён — папка чужая.
    2. Есть файл `entries.jsonl` или `manifest.json` бэкапа SaveKeeper: он начинается с `{"format":"savekeeper-backup",` и заканчивается `}`, как его пишет сессия; обрезанный или переформатированный не считается. Манифест, который есть только в облаке, не читается (чтение скачало бы его), поэтому без `entries.jsonl` такая папка не показывается. Одних папок `files`, `registry`, `system` недостаточно.
  - Папка `*.tmp[-N].partial` — наш остаток, если в ней есть хотя бы одна папка `exports[-N]` или файл `<16 hex>[-N].reg` и нет ничего другого, кроме тех же файлов Проводника, либо подходит под правило для `*.partial`: бэкап может называться `x.tmp`.
  - Чтобы прерванную уборку можно было узнать и повторить, `abort` и `remove_stale_partial` удаляют в папке `manifest.json` и `entries.jsonl` последними. У zip журнал удаляется раньше архива, иначе на него ничто не укажет. Не удалился журнал — архив тоже остаётся.
  - Путь — абсолютный, без `.`, `..`, потоков и имён устройств. Облачный плейсхолдер — не ссылка, удаляется как обычный файл. Ссылки внутри папки удаляются, их цели — нет. Вложенные папки удаляет только `std::fs::remove_dir_all`: свой обход по путям мог бы уйти по ссылке, подставленной во время удаления. Поэтому внутри одной вложенной папки удаление останавливается на первой ошибке, остаток виден в списке и удаляется повторно. Перед каждым удалением на верхнем уровне программа по открытому дескриптору проверяет, что папку остатка не подменили ссылкой, иначе останавливается с ошибкой. Ограничение: между проверкой и удалением остаётся короткое окно; воспользоваться им может только программа с правом записи в эту папку, и только для записей с теми же именами.
  - `pub struct StalePartial { path, modified, bytes }` возвращает и `stale_partials`. Путь не подходит под правила или не существует → `BackupError::NotStalePartial { path }`. Занятый файл или неполное удаление → `Cleanup { paths, cause: None }`, где `paths` — что осталось.
  - Файлы идущего бэкапа на Windows не удаляются, пока сессия держит их открытыми; на время шифрования она держит и `.zip.partial`. Между закрытием архива и переименованием защиты нет, поэтому UI ещё проверяет `busy`.

### 4.7 Шифрование
- Крейт `age` (rage), получатель `age::scrypt::Recipient` с фиксированным work factor 18 (N = 2^18, 256 МиБ), не зависящим от машины (T-10-12). Подбор библиотеки по скорости ПК не используется: он требует 1 ГиБ и больше, а файл с быстрого ПК может не открыться на слабом. Проверка принимает файлы с фактором до 22.
- Поток: `zip.partial` (после верификации) → `age` writer → `<name>.zip.age.partial` → rename. Затем `zip.partial` удаляется с перезаписью? **Нет**: безопасное удаление на SSD не гарантировано. Честно предупреждаем в UI, что незашифрованная копия временно была на диске (см. §9).
- Порядок (T-10-12): `zip.partial` готов и проверен → `<name>.zip.age.partial` пишется потоком и сбрасывается на диск → файл открывается заново, расшифровывается потоком, и blake3 содержимого сравнивается с `zip.partial` → `rename_new` в итоговое имя → удаляется `zip.partial`. Проверка расшифровкой выполняется всегда, и при `verify = false`: иначе удалялась бы единственная заведомо хорошая копия.
- Ошибка шифрования или проверки: `.age.partial` удаляется, готовый `zip.partial` сохраняется, его путь возвращается в ошибке вместе с тем, что он не зашифрован. Отмена — по `keep_partial_on_cancel`, как обычно. Не удалось удалить `zip.partial` после успеха — `BackupError::Cleanup` не возвращается: бэкап готов, путь оставшейся копии отдаётся в `BackupResult`.
- Проверенный `.zip.age.partial` не удалось переименовать → `BackupError::Rename`, остаются оба файла.
- `container.encrypted = true` в `manifest.json` — только при `complete` и `complete_with_issues`. При `verify_failed` шифрование не выполняется, `encrypted = false`. Манифест пишется до шифрования, поэтому в `.zip.partial`, оставшемся после `NotEncrypted` или отмены, тоже стоит `true`; читатель определяет шифрование по самому файлу, а не по этому полю.
- Пароль короче 8 символов → ошибка до создания файлов, в sk-backup, а не только в UI.
- Пароль: минимум 8 символов, UI требует подтверждения. Пароль не логируется и не сохраняется (`secrecy::SecretString`, zeroize).
- **Рядом** с `.zip.age` в открытом виде кладётся только `<name>.README.txt`: без списка файлов, с инструкцией «как расшифровать» (`age -d` или SaveKeeper). Имя файла в тексте инструкции обобщённое. `report.html` содержит сведения о файлах, поэтому остаётся только внутри архива.

### 4.8 report.html
- Генерируется шаблонизатором `askama` (компилируемые шаблоны, `templates/report.html` в крейте), инлайн CSS, поддержка тёмной темы через `prefers-color-scheme`.
- Разделы:
  1. Сводка: машина, дата, объём, статус, зашифрован ли.
  2. Сохранено: таблица по категориям → находки (название, приложение, размер, число файлов, путь-шаблон).
  3. Требует внимания: заблокированные (с процессами), ошибки, экспорты, не выполненные из-за прав.
  4. Не выбрано, но найдено: находки с `default_selected=true`, которые пользователь снял (чтобы он осознанно это видел).
  5. **Чек-лист ручных действий перед переустановкой** (статический + условный):
     - [ ] Ключи восстановления BitLocker (если `manage-bde -status` показывает шифрование — детект SPEC-06; ссылка «account.microsoft.com/devices/recoverykey» текстом).
     - [ ] Лицензии и ключи ПО (Office, JetBrains, Adobe, игры вне лаунчеров) — войти в аккаунты и деактивировать активации там, где количество ограничено.
     - [ ] 2FA: коды восстановления, перенос аутентификатора (Google Authenticator / MS Authenticator) — **не** хранятся на этом ПК.
     - [ ] Синхронизация браузеров включена (Chrome/Edge/Firefox), пароли в облаке или экспортированы в менеджер паролей.
     - [ ] Облачные сохранения игр: Steam Cloud синхронизирован (игры закрыты).
     - [ ] Выйти из Windows Insider / отвязать лицензию Windows от учётной записи Microsoft (цифровая лицензия).
     - [ ] Проверить, что бэкап открывается на другом устройстве.
     - [ ] Драйверы: скачать сетевой драйвер заранее (если экспорт драйверов не выполнен).
  6. Технические детали: версия, `scan_id`, `backup_id`, верификация.
- Все пользовательские строки экранируются (HTML escape). Язык отчёта совпадает с языком UI.
- Уточнения (T-10-13):
  - Таблица — не больше 500 строк, дальше «и ещё N»; для списков, которые есть в манифесте, — со ссылкой на `manifest.json`.
  - «Не выбрано» — без находок, вложенных в выбранные.
  - Пункт BitLocker показывается всегда, с условной формулировкой («если диск зашифрован или вы не уверены»). Пункт о драйверах — если экспорт `drivers` не `complete`. Отвязывать лицензию Windows — только при смене владельца ПК: привязка помогает активации после переустановки.
  - Названия, категории и тексты issue берутся из `app/src/i18n` (`include_str!`, SPEC-11 §4.7); собственные тексты отчёта — типизированная таблица ru/en в `sk-backup`.

## 5. Ошибки и граничные случаи

| Ситуация | Поведение |
|---|---|
| Файл удалён между сканом и бэкапом | `errors[code=not_found]`, находка `partial`, бэкап продолжается. |
| Файл только в облаке (cloud-only) | Не открывается (FR-10-15): `errors[code=cloud_only]`, находка `partial`, бэкап продолжается. |
| Путь > 260 символов | Всегда `sk-core::path::to_extended`. В zip пишется относительный путь (без ограничений). В `dir` целевой путь тоже расширенный. |
| Access denied | `errors[code=access_denied]`. Если находка `requires_elevation`, в UI подсказка «перезапустить с правами администратора» (SPEC-14 §4.5 — для файлов не делаем хелпер в MVP). |
| Диск назначения заполнился во время записи | `ERROR_DISK_FULL` → остановка, `status: incomplete`, `.partial` сохраняется для диагностики, если `keep_partial_on_cancel`, иначе удаляется; после начала завершения контейнера сохраняется всегда (§4.3). Сообщение с требуемым объёмом. Если манифест уже не поместился, сохранённый `.partial` остаётся с журналом `entries.jsonl`. |
| Не удалось переименовать готовый `.partial` | `BackupError::Rename`, `.partial` не удаляется. |
| Назначение — съёмный диск, извлечён | IO-ошибка при записи → как выше, `BackupError::TargetLost`. |
| Отмена во время экспорта | `cancel` передаётся в `ExportRunner`, дочерний процесс завершается (`TerminateProcess` через job object SPEC-06), затем выход. |
| Уже существует итоговое имя | Добавить суффикс ` (2)`, ` (3)`… Никогда не перезаписываем существующий бэкап. |
| Найден старый `.partial` | `estimate` добавляет `warning: StalePartial{path}`. UI предлагает удалить (`remove_stale_partial`, SPEC-11 §4.14). Автоудаления нет. |
| Файл изменился во время чтения (игра пишет сейв) | Флаг `changed_during_read`, в отчёте рекомендация закрыть игру и повторить. |
| Разреженные или огромные файлы (VHDX, pagefile) | Сюда не должны попадать (SPEC-09), но на всякий случай: файл > 50 ГиБ требует явного подтверждения в UI (`EstimateWarning::HugeFile`). |
| Имя файла с символами, запрещёнными в zip-читателях | Экранирование §4.2, `original_name`. |
| Выбранная находка не имеет ни одного файла | `status: skipped`, `errors[code=not_found]`. |
| Верификация не прошла | `status: verify_failed`, UI предлагает повторить бэкап. `.partial` оставляется с меткой. |

## 6. Тестирование

- **Unit (кроссплатформенно):**
  - экранирование имён (`CON`, `a.`, `b `, `aux.txt`) и `original_name`;
  - сборка манифеста, JSON-снапшот (`insta`), валидация против JSON Schema;
  - `estimate`: блокеры (место, FAT32, target внутри source, encrypt+dir);
  - дедупликация вложенных находок.
- **Интеграционные (кроссплатформенно, `Environment::fake` + fixtures SPEC-12):**
  - бэкап фикстуры в zip и dir → распаковка → сравнение деревьев и blake3;
  - zip открывается крейтом `zip` и системным `tar.exe` Windows (`System32`, есть в Windows 10/11) для проверки совместимости;
  - файл 5 ГиБ (sparse на Linux, `#[ignore]` по умолчанию) → zip64;
  - отмена на 50%: `.partial` удалён / сохранён согласно опции;
  - повреждение записи → верификация ловит;
  - шифрование → расшифровка `age` → идентичный zip.
- **Windows-only (`#[cfg(windows)]`):**
  - файл, открытый другим процессом с `FILE_SHARE_NONE` → попадает в `locked`, `find_lockers` возвращает PID тестового процесса;
  - файл, открытый с `FILE_SHARE_READ|WRITE` (как делают игры) → читается успешно;
  - путь длиной 400 символов;
  - `reg export` тестового ключа `HKCU\Software\SaveKeeperTest` → `.reg` UTF-16LE с BOM;
  - атрибуты и mtime сохраняются в `dir`;
  - открытие zip через Shell (`Shell.Application` COM, `#[ignore]`, ручной прогон).
- `ExportRunner` — мок в тестах `sk-backup`.

## 7. Задачи

- [x] **T-10-01** — Типы `BackupRequest/Options/Target/Estimate/Result`, `BackupManifest` и дочерние + serde/specta + JSON Schema (`schemars`) в `specs/schemas/`. *Зависит:* T-02-01. *Готово, когда:* insta-снапшот схемы и примера §4.4.
- [x] **T-10-02** — Экранирование имён и построение `archive_path`. *Готово, когда:* unit-тесты §6.
- [x] **T-10-03** — `estimate()`: размер, коэффициенты, свободное место, тип ФС, блокеры и предупреждения. *Зависит:* T-10-01. *Готово, когда:* unit-тесты блокеров, Windows-тест `GetDiskFreeSpaceExW`.
- [x] **T-10-04** — Абстракция `ArchiveSink` с реализациями `ZipSink` (deflate/stored по расширению, zip64, UTF-8, extra fields времени) и `DirSink` (SetFileTime, атрибуты). *Готово, когда:* round-trip тест для обоих.
- [x] **T-10-05** — Открытие исходных файлов с шарингом и ретраями (FR-10-05), `HashingReader` (blake3 tee), проверка `changed_during_read`. *Зависит:* T-10-04.
- [x] **T-10-06** — Restart Manager: `sk-core::win::restart_manager` (SPEC-02 §3.8) и `sk-backup::lockers::find_lockers` + заглушка для не-Windows. *Готово, когда:* Windows-тест с блокирующим дочерним процессом.
- [x] **T-10-07** — Фаза файлов: ленивое перечисление через `FsScanner::walk` (SPEC-03), порядок по категории и score, дедуп, проверка отмены, `entries.jsonl`. *Зависит:* T-10-05, SPEC-03 T-03-xx (walk).
- [x] **T-10-08** — Фаза реестра: `reg.exe export` + `write_reg_values` для нерекурсивного случая. *Готово, когда:* Windows-тест.
- [x] **T-10-09** — Фаза экспортов через `ExportRunner`, экспорты с `elevated_task` через `ElevationBroker` (SPEC-14). Перед `checklist` (выполняется последним) заполняет его `params` по выбранным находкам (SPEC-06 §4.7): `credentials`, `browsers`, `unpushed_repos`, `cloud_only_files`. *Зависит:* SPEC-06 §4.1, SPEC-14 T-14-05.
- [x] **T-10-10** — `BackupSession`: `begin/retry_locked/finalize/abort`, атомарность `.partial` → rename, суффиксы имён, `StalePartial`. *Зависит:* T-10-07..09.
- [x] **T-10-11** — Верификация (повторное чтение zip/dir, сравнение blake3). *Зависит:* T-10-10.
- [x] **T-10-12** — Шифрование age (потоковое) + файл-инструкция рядом. *Зависит:* T-10-11.
- [x] **T-10-13** — `report.html` (askama, i18n ru/en, чек-лист §4.8) + `README.txt`. *Зависит:* T-10-01. *Готово, когда:* снапшот HTML для фикстуры; HTML проходит валидатор (`html5ever` parse без ошибок).
- [x] **T-10-14** — `sk-engine::BackupJob::run` + прогресс `BackupProgress` с троттлингом + CLI `backup` (SPEC-01 §4.9) + `logs/backup.log` в контейнере (§4.1, §4.2). *Зависит:* T-10-10..13. *Готово, когда:* интеграционный тест полного цикла на фикстуре.
- [x] **T-10-15** — Этапы `BackupPhaseStarted` и `KeepAwake` в сессии, название этапа в CLI. *Зависит:* T-10-14, T-02-13. *Готово, когда:* тест порядка событий для zip, dir, без проверки, с шифрованием и с «Повторить»; после `Finish` отмена не действует.
- [x] **T-10-16** — `estimate_size`, `TargetOnSystemDisk`, поля `StalePartial`, `remove_stale_partial`. *Зависит:* T-10-14, T-02-13. *Готово, когда:* `estimate` и `estimate_size` дают одинаковые числа; тест: посторонние `.partial`, ссылки и чужие папки не удаляются.
- [x] **T-10-17** — `EstimateWarning::ExclusionsChanged`, показ в CLI `backup`. *Зависит:* T-10-14, T-02-15.

## 8. Критерии приёмки

- [x] Бэкап фикстуры SPEC-12 в zip и dir: все файлы на месте, blake3 совпадают, `verification.ok = true`.
- [ ] Zip открывается Проводником Windows 10 22H2 и Windows 11 (ручная проверка), 7-Zip и крейтом `zip`.
- [ ] Заблокированный файл не останавливает бэкап, отображается с процессом-блокировщиком, «Повторить» после закрытия процесса дописывает его.
- [ ] Отмена на любом этапе: за ≤ 1 с, без итогового файла под финальным именем.
- [ ] На FAT32-флешке с файлом > 4 ГиБ в выборке запуск zip блокируется с понятным сообщением.
- [ ] Зашифрованный бэкап расшифровывается утилитой `age -d` с тем же паролем.
- [x] Ни один исходный файл не изменён (проверка: mtime/size/blake3 фикстуры до и после).

## 9. Открытые вопросы

- Формат `dir`: перед переименованием на диск принудительно сбрасывается только `manifest.json`, а не каждый файл. После отключения питания папка с итоговым именем может содержать недописанные файлы. Сброс каждого файла заметно замедлит запись на флешку; решить по замерам.
- (Не в MVP; решение T-10-12: шифрование после верификации, §4.7. Верификация дописывает манифест в готовый zip, поэтому на лету шифровать нельзя.) Потоковое шифрование без промежуточного незашифрованного zip. Для этого верифицировать нужно через расшифровку: `zip → age` потоком, затем `age -d → zip reader` для проверки. Предложение: реализовать в T-10-12 как основной путь, если `zip::ZipWriter` над `age` writer работает (ZipWriter требует `Seek`; age stream не seekable → нужен `zip` streaming mode без seek, `ZipWriter::new_stream`). Исследовать.
- Нужен ли в SPEC-06 метод оценки размера экспорта (`SystemExporter::estimate_bytes`) для точного `estimate`? Предложение к SPEC-06.
- Предложение к SPEC-02: добавить в `TargetStats` поле `largest_file_bytes: Option<u64>` (заполняет SPEC-03 в фазе Measure) — нужно для проверки FAT32 (FR-10-04) без повторного обхода.
- ~~Предложение к SPEC-02 `EnvironmentSnapshot`: явно зафиксировать поля (`os`, `machine_name`, `known_folders` как шаблоны, `launchers`) — манифест бэкапа их использует и SPEC-13 на них опирается.~~ **Принято:** поля, `OsInfo`, `DriveSnapshot`, `LauncherSnapshot` зафиксированы в SPEC-02 §3.3, §6.
- Хранить ли в бэкапе копию `ScanReport` целиком (`scan-report.json`)? Полезно для диагностики и SPEC-19 (сравнение сканов), стоит ~мегабайты. Предварительно: да, обезличенную.
