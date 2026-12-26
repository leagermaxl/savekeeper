# SPEC-07: Эвристики

| Поле | Значение |
|---|---|
| ID | SPEC-07 |
| Статус | in-progress |
| Фаза | P2 |
| Крейт(ы) | `sk-heuristics` |
| Зависит от | SPEC-01, SPEC-02, SPEC-03, SPEC-04, SPEC-05 |
| Используется в | SPEC-08, SPEC-09, SPEC-11 |
| Последнее изменение | 2026-12-26 (T-07-17: §4.1 — уточнения `progress`: что считается, когда сообщается, `current`); 2026-12-26 (T-07-15: §4.1 — `RootsWalkCache::with_drives`; §4.3.1, §5 — системный диск, стандартные папки на пропущенных дисках, предупреждения); 2026-12-25 (T-07-14: §4.1 — `HeuristicContext::ignored` и уточнения `scan.ignored_templates`; §5 — неверный и нерезолвящийся шаблон); 2026-12-25 (§4.1: смысл `progress`, новая T-07-17 — SPEC-11 §4.18); 2026-12-25 (§4.5: правило T-07-16 и для папки, добавленной вручную); 2026-12-25 (§4.1: `evaluate_folder`, `FolderEvaluation` — SPEC-09 T-09-11); 2026-12-25 (§4.5: настройки рядом с кэшем не считаются мусором — T-07-16, пробел найден в SPEC-12 T-12-07; §9: кэш-подпапки с другими именами); 2026-12-25 (FR-07-11, §4.3.1, T-07-15: выбор дисков, USB не обходятся по умолчанию — SPEC-11 §4.15); 2026-12-25 (FR-07-10 и T-07-14: `scan.ignored_templates` — SPEC-11 §4.13); 2026-10-17 (T-07-12: §6 — уточнения Windows-теста и бенчмарка H-USR: дерево и его раскладка, переменные, память, критерий, пропуск Known Folder); 2026-10-17 (T-07-13: уточнения `exclude` над подпапками находок §4.5 — порог 1 МиБ, глобальные исключения, источники подпапок H-USR/H-UNK, какие находки не трогаются, связь с `claimed` и остатком, ценные файлы, стандартные папки, `enabled.junk`; критерий T-07-13); 2026-10-17 (T-07-11: reason `heuristic.git.unchecked` для непроверенной рабочей копии или непрочитанного сабмодуля §4.4, ключ в T-07-11); 2026-10-17 (T-07-10: уточнения дочерней находки `git-bundle` §4.4.4 — когда создаётся, поля, тег `alternative`, `children`, без проверки `git.exe` при скане; ключ `heuristic.git.bundle` в T-07-11; §9 — экспортёр принят в SPEC-06); 2026-10-17 (T-07-09 fix: непрочитанный сабмодуль — внешний репозиторий unsaved, §4.4); 2026-10-17 (T-07-09: уточнения H-GIT §4.4 — поиск и обход `{HOME}`, `parent`, приоритет строк, теги, сабмодули, вложенные репозитории, список тяжёлых каталогов, ключи `heuristic.git.*`, `heuristic.git_failed`, `heuristic.git_truncated`; §7 T-07-11); 2026-10-10 (T-07-08: уточнения H-USR §4.3.3 — доминирование, H-JUNK при спуске, стандартные папки, ключи `heuristic.usr.*`; §7 T-07-13; §9); 2026-10-10 (T-07-07: `HeuristicContext.roots_walk`/`RootsWalkCache` §4.1, уточнения корней и исключений обхода §4.3.1, агрегатов §4.3.3); 2026-10-10 (T-07-06: уточнения H-WEB §4.6 — кандидаты, include всей папки, exclude, `Sync Data`, учётные данные через `notes_key`, ключи `heuristic.web.*`/`heuristic.title.app_data`; §6); 2026-10-10 (T-07-05: `HeuristicContext.excludes` §4.1, уточнения зон §4.2.1, UWP §4.2.3, частичного покрытия и `installed` §4.2.4, `heuristic.read_failed` §5); 2026-10-10 (T-07-04: `classify_by_markers_with` §4.1, уточнения правил §4.7); 2026-10-10 (T-07-03: `junk_verdict_with_siblings` §4.1/§4.5, приоритет строк, определение игровой библиотеки и игнор широких корней §4.5, ключи `heuristic.junk.*`); 2026-10-10 (T-07-02: форматы `vendors.txt` §4.2.2 и `extensions.yaml` §4.3.2, issue `heuristic.data_invalid` §5); 2026-10-01 (`HeuristicsConfig` — в `sk-core::config`) |

## 1. Цель

Найти то, что не покрыли детерминированные коллекторы (правила SPEC-04, игры SPEC-05,
система SPEC-06): неизвестные папки программ в `AppData`, пользовательские файлы вне
стандартных мест, git-репозитории с несохранёнными изменениями, профили Electron/Chromium.
Отдельно нужно распознать мусор и переустанавливаемое, чтобы не предлагать его по умолчанию.
Всё, что эвристики не смогли уверенно классифицировать, уходит в LLM (SPEC-08) как
`Category::Unknown` вместе с `FolderSummary`.

## 2. Область

### 2.1 Входит
- **H-UNK**: неизвестные top-level папки в зонах поиска (§4.2).
- **H-USR**: пользовательские файлы вне стандартных мест (§4.3).
- **H-GIT**: git-репозитории и их состояние (§4.4).
- **H-JUNK**: детектор мусора и переустанавливаемого (§4.5).
- **H-WEB**: Electron/Chromium-профили: что важно, а что кэш (§4.6).
- Предварительная классификация по маркерам с confidence (§4.7).

### 2.2 Не входит
- Вычисление `FolderSummary` и маркеров (SPEC-03 §4.1, `summarize`).
- Классификация LLM (SPEC-08).
- Итоговый score и выбор по умолчанию (SPEC-09).
- Сверка с NSRL (SPEC-16, backlog).

## 3. Требования

### 3.1 Функциональные
- **FR-07-01** — Реализован как `PostCollector` (SPEC-01 §4.3) с `id = "heuristics"`, работает после `rules`, `games`, `system` и учитывает `PriorResults::claimed`.
- **FR-07-02** — Каждая top-level папка в зонах §4.2, не покрытая `claimed`, даёт ровно одну находку: классифицированную (`confidence ≥ 0.6`) или `Unknown`.
- **FR-07-03** — Каждая находка содержит `Evidence { source: Heuristic { heuristic_id }, .. }` с ключом i18n и аргументами (P3).
- **FR-07-04** — Пользовательские файлы группируются в «папки-кандидаты», а не в находки на каждый файл (§4.3.3).
- **FR-07-05** — Git-репозитории с незакоммиченными изменениями, незапушенными коммитами, stash или без remote получают тег `git-unsaved` и высокий приоритет. Чистые репозитории с remote помечаются тегом `git-clean` (reinstallable через `git clone`).
- **FR-07-06** — Для git-репозиториев с тяжёлыми игнорируемыми каталогами (`node_modules`, `target`, `.venv` …) находка содержит `exclude` для них. Дополнительно предлагается альтернатива `git bundle` (§4.4.4).
- **FR-07-07** — Мусор (`Cache`) и переустанавливаемое (`Reinstallable`) выдаются как находки (чтобы пользователь видел, что они учтены), но с явным evidence «почему не нужно».
- **FR-07-08** — Список находок `Unknown` и соответствующих `FolderSummary` передаётся в `ScanReport::unknown_summaries` и в фазу `Classify`.
- **FR-07-09** — Все эвристики можно отключить по отдельности через конфиг (§4.9).
- **FR-07-10** — Папки из `scan.ignored_templates` и всё внутри них эвристики пропускают: не создают находок и сводок. На правила, игры и системные экспорты список не влияет.
- **FR-07-11** — Пользователь может задать диски для обхода H-USR и H-GIT. Системный диск обходится всегда.

### 3.2 Нефункциональные
- **NFR-07-01** — H-UNK + H-WEB + H-JUNK на типичном профиле (≈ 300 папок в AppData) ≤ 10 с на SSD.
- **NFR-07-02** — H-USR на диске 1 ТБ / 2 млн файлов ≤ 90 с (параллельный обход SPEC-03), память ≤ 300 МБ.
- **NFR-07-03** — H-GIT: ≤ 500 мс на репозиторий среднего размера. Общий лимит 200 репозиториев, дальше они помечаются как `truncated`.
- **NFR-07-04** — Детерминизм: одинаковая ФС даёт одинаковые находки в одинаковом порядке.
- **NFR-07-05** — Только чтение (P1). В частности, gix открывается в режиме, который не пишет в `.git` (без обновления index stat-кэша).

## 4. Дизайн

### 4.1 Публичный API

```rust
// sk-heuristics
pub struct HeuristicsCollector { cfg: HeuristicsConfig }

impl HeuristicsCollector {
    pub fn new(cfg: HeuristicsConfig) -> Self;
}

#[async_trait]
impl PostCollector for HeuristicsCollector {
    fn id(&self) -> &'static str { "heuristics" }
    async fn collect(&self, ctx: &CollectContext, prior: &PriorResults<'_>)
        -> Result<CollectOutput, CollectorError>;
}

/// Отдельные эвристики — внутренний трейт, публичен для тестов.
pub trait Heuristic: Send + Sync {
    fn id(&self) -> &'static str;                       // "h-unk", "h-usr", "h-git", "h-junk", "h-web"
    fn run(&self, hctx: &HeuristicContext) -> HeuristicOutput;  // синхронный, вызывается в spawn_blocking
}

pub struct HeuristicContext<'a> {
    pub env: &'a Environment,
    pub scanner: &'a dyn FsScanner,                    // SPEC-03 §4.1
    pub claimed: &'a PathSet,
    pub ignored: &'a PathSet,                          // папки scan.ignored_templates (FR-07-10); они же с самого начала входят в claimed
    pub prior: &'a [Finding],
    pub cfg: &'a HeuristicsConfig,
    pub cancel: &'a CancellationToken,
    pub progress: &'a dyn Fn(u64, Option<&str>),
    pub excludes: &'a Arc<ExcludeSet>,                  // глобальные исключения скана (SPEC-03 §4.5): встроенные + scan.exclude_globs; при некорректных глобах — только встроенные (issue выдаёт фаза Measure)
    pub roots_walk: &'a RootsWalkCache,                 // общий обход корней §4.3.1 (OnceLock): выполняет первая эвристика, которой он нужен
}

pub struct RootsWalkCache;
impl RootsWalkCache { pub fn new(extra_roots: Vec<PathBuf>, max_depth: u32) -> Self; // Default: без доп. корней, глубина 32
    pub fn with_drives(self, drives: Option<Vec<char>>) -> Self; } // выбор дисков (FR-07-11); None — диски по умолчанию

pub struct HeuristicOutput {
    pub findings: Vec<Finding>,
    pub unknown: Vec<FolderSummary>,                    // для LLM
    pub claimed: Vec<PathBuf>,                          // чтобы следующие эвристики не дублировали
    pub issues: Vec<ScanIssue>,
}

/// Оценка одной папки, добавленной пользователем (SPEC-01 §4.4 `evaluate_single`): H-GIT → H-WEB → маркеры §4.7, без обхода чего-либо вне неё.
pub fn evaluate_folder(path: &Path, ctx: &CollectContext) -> Result<FolderEvaluation, FsError>;
pub struct FolderEvaluation { pub finding: Finding, pub summary: FolderSummary }

/// Классификация по маркерам (§4.7) с дефолтными порогами (§4.9); «сейчас» для правила 8 — текущее время UTC.
pub fn classify_by_markers(s: &FolderSummary, env: &Environment) -> MarkerVerdict;
/// То же с порогами `HeuristicsConfig::thresholds` и моментом `now`, от которого отсчитывается «недавно» (правило 8).
/// Чистая функция, покрыта таблицей тестов; H-UNK вызывает её с одним `now` на скан.
pub fn classify_by_markers_with(s: &FolderSummary, env: &Environment, thresholds: &HeuristicThresholds, now: OffsetDateTime) -> MarkerVerdict;

/// H-JUNK (§4.5) только по summary: строки «target рядом с Cargo.toml» и «bin/obj рядом с *.csproj» здесь не срабатывают.
pub fn junk_verdict(s: &FolderSummary, env: &Environment) -> Option<MarkerVerdict>;
/// То же, когда известен листинг родителя: `siblings` — имена остальных записей родительской папки.
pub fn junk_verdict_with_siblings<S: AsRef<str>>(s: &FolderSummary, env: &Environment, siblings: &[S]) -> Option<MarkerVerdict>;

pub struct MarkerVerdict {
    pub category: Category,
    pub confidence: f32,
    pub reason_key: &'static str,                       // "heuristic.config_like" ...
    pub include: Vec<String>,
    pub exclude: Vec<String>,
}
```

`progress(done, current)`: `done` — сколько файлов и папок проверила эта эвристика (кандидат H-UNK и H-WEB считается за одну папку). `HeuristicsCollector` складывает их, поэтому в `Event::Progress` число за фазу только растёт. `current` — папка, которую сейчас читает обход, а не его корень.

Уточнения (T-07-17):
- `done` за один запуск эвристики не уменьшается. Обход считает все полученные записи (файлы, папки, ссылки) всех корней подряд; отдельный обход `{HOME}` в H-GIT продолжает счёт общего обхода. Папка, попавшая в оба обхода, считается дважды.
- Кандидаты H-UNK и H-WEB, пропущенные без проверки (покрыты `claimed` или уже объяснены самой H-UNK, для H-WEB также пакеты Store и dot-файлы), в `done` не входят. Dot-файл в H-UNK считается за один файл.
- H-USR, получившая готовый обход из кэша, ничего не добавляет.
- Обход сообщает прогресс раз в 1024 записи и после каждого корня, если с прошлого сообщения были новые записи. `current` — шаблон пути папки, в которой лежит последняя полученная запись; это сам корень, только если запись лежит прямо в нём.

Порядок выполнения внутри коллектора: `h-git` → `h-web` → `h-junk` → `h-unk` → `h-usr`.
Каждая следующая эвристика получает `claimed`, расширенный результатами предыдущих.
Так git-репозиторий внутри `Documents` не станет ещё и «пользовательскими файлами», а
Electron-профиль не станет `Unknown`. `h-git` и `h-usr` делят один обход корней (§4.3.1),
результат обхода кэшируется в `HeuristicContext` через `RootsWalkCache` (`OnceLock`); issues обхода возвращаются только первому вызову.

Уточнения (T-07-14), `scan.ignored_templates`:
- Коллектор резолвит шаблоны и до первой эвристики добавляет папки в `claimed`, который видят эвристики; в `claimed_paths` результата они не попадают.
- Сравнение — по целым компонентам пути, без учёта регистра; `*` не глоб. Корректный шаблон действует как записан, даже если это корень диска или известная папка.
- Игнорируемая папка внутри другого кандидата уходит в его `exclude`. Сводка кандидата H-UNK строится без неё: она не влияет на категорию, `message_args`, сводку для LLM и порог остатка (10% / 1 МиБ, §4.2.4). Кандидат, в котором кроме неё ничего нет, находки не даёт. В UWP-пакете игнорируемые `wgs`, `LocalState`, `RoamingState` и `Settings` считаются отсутствующими. Так же считается папка, в которой файлы есть только внутри игнорируемых подпапок. H-WEB тоже не учитывает игнорируемые папки: ни в признаках профиля, ни в теге `browser-credentials` и чувствительности. Папка (кандидат или папка состояния UWP-пакета) считается пустой без игнорируемых, только если просмотрена полностью: при игнорируемой папке внутри сводка H-UNK строится без ограничения глубины, а `truncated` (нечитаемая подпапка, лимит записей) пустоту не доказывает. Кандидат `{PROGRAMDATA}` с игнорируемой папкой внутри и `truncated`-сводкой считается свежим. Если остаток просмотрен полностью и в нём только старые файлы, фильтр свежести §4.2.1 отбрасывает кандидата, даже когда в игнорируемой папке есть свежие.
- Репозиторий или сабмодуль в игнорируемой папке не анализируется и на состояние внешнего репозитория не влияет. Обычная игнорируемая папка внутри репозитория в его состоянии учитывается (размер, облачные файлы, незакоммиченные изменения): это свойства самого репозитория.
- `scan.extra_roots` внутри игнорируемой папки находок не даёт: список важнее.
- Общий обход §4.3.1 и перечисление вендорных папок и `Packages` в игнорируемые папки заходят, поэтому времени список не экономит, а ошибки чтения внутри них могут попасть в issues.
- К `evaluate_folder` список не применяется.

### 4.2 H-UNK: неизвестные папки

#### 4.2.1 Зоны поиска

| Зона | Глубина кандидата | Примечание |
|---|---|---|
| `{APPDATA}\*` | 1 | Для вендорных контейнеров (§4.2.2) — 2 |
| `{LOCALAPPDATA}\*` | 1 (вендоры — 2) | Исключения: `Temp`, `Microsoft\Windows\INetCache`, `CrashDumps`, `Packages` (отдельно, §4.2.3) |
| `{LOCALLOW}\*\*` | 2 | Unity: `Company\Product` |
| `{PROGRAMDATA}\*` | 1 | Только если есть файлы с mtime < 365 дней **и** не `HasExecutables` **и** папка не принадлежит `installed_programs` через InstallLocation. Иначе пропуск без находки. |
| `{DOCUMENTS}\*` | 1 | Папки программ в Documents (`My Games`, `Klei`, `Rockstar Games`, `Image-Line` …) |
| `{SAVED_GAMES}\*` | 1 | Почти всегда `GameSave`, confidence 0.7 при отсутствии правила |
| `{HOME}\.*` | 1 | dot-папки и dot-файлы (`.ssh`, `.gitconfig`, `.cargo`, `.aws`, `.kube`, `.docker` …), если не покрыты правилами |
| `{HOME}\*` (не Known Folders) | 1 | Нестандартные папки в корне профиля (`source`, `projects`, `Zomboid` …) |

Уточнения: кандидатами не считаются папки, исключённые глобально (SPEC-03 §4.5; отсюда же исключения `{LOCALAPPDATA}`: `Temp`, `Microsoft\Windows\INetCache`, `CrashDumps`), ссылки/junction, а также папки `{HOME}\*`, равные Known Folder или содержащие его (`{HOME}\AppData`, `{HOME}\OneDrive` с перенаправленными Documents). Корни облаков (`{HOME}\Dropbox`) — обычные кандидаты, тег `cloud-synced` по маркеру (§5). Вендорные контейнеры (§4.2.2) — только в `{APPDATA}` и `{LOCALAPPDATA}`. `{PROGRAMDATA}`: «есть файлы с mtime < 365 дней» = `summary.newest_mtime` моложе 365 дней. Dot-файлы `{HOME}\.*` (обычные файлы): < 10 МиБ — `Target::File`, `DevEnvironment`, confidence 0.65, `heuristic.dotfile`; иначе `Unknown` без summary (в LLM не отправляется); прочие файлы корня профиля не рассматриваются.

#### 4.2.2 Вендорные контейнеры
Если имя top-level папки есть в списке вендоров (`Microsoft`, `Google`, `Adobe`, `JetBrains`,
`Mozilla`, `Autodesk`, `NVIDIA Corporation`, `Packages`, `Programs`, `Ubisoft`, `EpicGamesLauncher` …,
файл `crates/sk-heuristics/data/vendors.txt`), кандидатами становятся её дочерние папки.
Глубина при этом увеличивается на 1.

Формат `vendors.txt`: одно имя на строку, `#` начинает комментарий, пустые строки пропускаются; сравнение без учёта регистра, дубли и разделители пути запрещены.

#### 4.2.3 UWP / Microsoft Store (`{LOCALAPPDATA}\Packages\<PFN>`)
Для каждого пакета берутся только `LocalState`, `RoamingState`, `Settings`, `SystemAppData\wgs`
(сохранения Xbox/Game Pass). `LocalCache`, `TempState`, `AC` отправляются в exclude.
Пакеты `Microsoft.Windows.*` и `MicrosoftWindows.*` пропускаются. Категория: `GameSave`, если
найден `SystemAppData\wgs`, иначе `AppData` с confidence 0.5 (кандидат для LLM).
Уточнения: GameSave — confidence 0.8, `heuristic.uwp_saves`; AppData — `heuristic.uwp_package`. Include: `LocalState/**`, `RoamingState/**`, `Settings/**`, `SystemAppData/wgs/**`. Пакет без этих папок — claimed без находки.

#### 4.2.4 Алгоритм
```
for zone in zones:
  for cand in list_candidates(zone):                     // по §4.2.1-§4.2.3
    if claimed.covers(cand) or claimed.has_descendant(cand) and fully_covered(cand): continue
    if cancel: return
    summary = scanner.summarize(cand, limits.summary)     // SPEC-03 §4.1
    verdict = classify_by_markers(&summary, env)          // §4.7
    finding = make_finding(cand, verdict, summary)
    if verdict.confidence < cfg.unknown_threshold (0.6):
        finding.category = Unknown; out.unknown.push(summary)
    out.findings.push(finding); out.claimed.push(cand)
```
- `fully_covered`: если `claimed` содержит потомков кандидата, а их суммарный размер ≥ 90% размера
  кандидата (по summary), кандидат пропускается. Иначе создаётся находка на **остаток**
  с `exclude` = относительные пути покрытых потомков.
- `title`: имя папки (для `{LOCALLOW}` — `Company / Product`).
- `app`: `AppRef { id: slug(name), name, kind: Application, installed: match_installed(name) }`,
  где `match_installed` — нечёткое сравнение с `installed_programs.display_name/publisher`
  (нормализация + совпадение токенов ≥ 0.8 Jaccard). `installed`: `Some(true)` при совпадении, иначе `None` (промах нечёткого сравнения не доказывает удаление, SPEC-09).

Уточнения (T-07-05): порог остатка при частичном покрытии — §5 (≥ 10% или ≥ 1 МиБ, размеры покрытых потомков — через `summarize`/метаданные); если summary кандидата `truncated`, остаток не оценивается и находка на остаток создаётся всегда. `exclude` — относительные пути верхних покрытых потомков, разделитель `/`, глоб-символы экранируются. Пустая папка (правило 11 §4.7) находки не даёт, но заносится в `claimed` (объяснена для FR-07-02).

### 4.3 H-USR: пользовательские файлы вне стандартных мест

#### 4.3.1 Корни обхода
- `config.scan.extra_roots` + `ScanOptions::roots`.
- По умолчанию: корни всех `Fixed`-дисков (`DriveInfo`), кроме сетевых и съёмных (с T-07-15 — и кроме USB, уточнения ниже).
- **Исключаются** (помимо глобальных исключений SPEC-03): `{WINDIR}`, `{PROGRAMFILES}`,
  `{PROGRAMFILES_X86}`, `{PROGRAMDATA}`, `X:\$Recycle.Bin`, `X:\System Volume Information`,
  `X:\Recovery`, `X:\PerfLogs`, `X:\Windows.old`, `X:\MSOCache`, `X:\pagefile.sys` и т.п.,
  все библиотеки лаунчеров из `env.launchers` (`steamapps`, `Epic Games`, `GOG Games`, `XboxGames` …),
  папки `InstallLocation` из `installed_programs`, а также `{HOME}\AppData` (покрыто H-UNK).
- Стандартные пользовательские папки (`{DOCUMENTS}`, `{DESKTOP}`, `{PICTURES}`, `{MUSIC}`,
  `{VIDEOS}`, `{DOWNLOADS}`) **обходятся**, но находка на них создаётся одна — целая папка
  (правило SPEC-04 `user-folders` обычно уже её «заклеймило». Тогда H-USR ищет в них только
  git-репозитории и тяжёлые подпапки-мусор для exclude).

Уточнения (T-07-07): корни — `Fixed`-диски (при `usr.scan_all_fixed_drives = false` — только диск `{WINDIR}`) и `scan.extra_roots`; сетевые и съёмные диски — только явным корнем (с T-07-15 — и выбором по букве, см. ниже). `ScanOptions::max_depth` в коллекторы не попадает (`CollectContext` его не содержит, SPEC-01 §4.3), `ScanOptions::roots` — с T-07-15, глубина — `scan.max_depth`. Корни сортируются, дубликаты (без учёта регистра) удаляются. Вложенный корень отбрасывается, только если обход ближайшего объемлющего корня действительно в него войдёт (на пути нет пропускаемой папки §4.3.1, глобального исключения, `.git`, ссылки, нечитаемой папки, и глубина < `max_depth`); тогда он обходится в составе внешнего корня с его лимитом глубины. Иначе он обходится как самостоятельный явный корень, а внешний обход его пропускает: каждая папка учитывается один раз. Пропускаемая папка, заданная корнем явно, обходится; исключения под ней действуют, глобальные исключения по пути к корню — нет (SPEC-03 §4.5 `explicit_root`). Пропускаются также `{APPDATA}`, `{LOCALAPPDATA}`, `{LOCALLOW}` (их покрывает H-UNK); «библиотеки лаунчеров» — `LauncherInfo.root`, `install_dir` каждой игры и папка `steamapps` над ним; общий родитель игр (`Epic Games`, `GOG Games`) обходится. Неспецифичные пути лаунчеров и программ (корень диска, Known Folder или содержащая его папка) не исключаются (как в §4.5). Папки уровня диска (`$Recycle.Bin`, `System Volume Information` …) — глобальные исключения SPEC-03 §4.5. Корень-ссылка не обходится (Info `issue.scan.reparse_root`); корень — не папка или нечитаем — `heuristic.read_failed` / `heuristic.access_denied`; ошибки чтения папок — Warning `issue.scan.dirs_unreadable {count}` на корень; source у всех — `heuristics`; отсутствующий корень пропускается молча. `.git` не обходится: папка с `.git` (папка или файл) помечается как рабочая копия, с `HEAD` + `objects` + `refs` — как bare-репозиторий.

Уточнения (T-07-15), выбор дисков (`CollectContext.scope`, SPEC-01 §4.3):
- По умолчанию (`scope.drives = None`) — диски `Fixed`, у которых `bus != Usb` (SPEC-02 §3.3); при `Unknown` диск считается внутренним. `usr.scan_all_fixed_drives = false` по-прежнему оставляет только системный.
- `scope.drives = Some(..)` заменяет правило по умолчанию и `scan_all_fixed_drives`; системный диск добавляется всегда. Можно указать и `Removable`. Диска нет → `issue.scan.drive_missing` {drive}, Warning.
- К дискам добавляются `scan.extra_roots` и `scope.roots`, в том числе на снятых дисках: они заданы явно.
- До T-07-15 `ScanOptions::roots` до эвристик не доходил, и `--roots` в CLI на поиск не влиял.
- Коллекторы `rules`, `games` и `system` на `scope` не смотрят.
- Системный диск (диск `{WINDIR}`) обходится при любом типе и шине, даже если его нет в `env.drives`. Исключение: `env.drives` пуст и выбора нет — обходятся только явные корни.
- Регистр букв и повторы в `scope.drives` не важны; `Some([])` — только системный диск. Сетевой диск и CD обходятся, если их буква указана явно.
- `issue.scan.drive_missing` — один раз на диск, `drive` — буква без двоеточия, source `heuristics`. Выдаётся и тогда, когда выбранный диск исчез между определением окружения и обходом. Если H-USR и H-GIT выключены, обхода и предупреждения нет.
- Стандартная папка пользователя (`{DOCUMENTS}` и др.) на диске, который не обходится, не теряется молча:
  - диск `Fixed` или `Removable` не вошёл по правилу по умолчанию → папка обходится отдельным корнем, сам диск нет;
  - диск снят пользователем, `scan_all_fixed_drives = false` или диск другого типа (сетевой, CD) → папка не обходится, Warning `heuristic.folder_not_searched` {drive}, `path` — папка, по одному на папку;
  - предупреждения нет, если папку покрывает другой корень или `claimed` (в том числе `scan.ignored_templates`).
- Обход `{HOME}` в H-GIT (§4.4.1) и зоны AppData (H-UNK, H-WEB) от выбора дисков не зависят.

#### 4.3.2 Таблица расширений → вид контента

Файл `crates/sk-heuristics/data/extensions.yaml`, встраивается в бинарник. Формат: `groups: [{ kind, category, weight, extensions }]` — `kind` (`ContentKind`) и `category` (`Category`) в snake_case, `weight` ∈ [−1, 1], `extensions` — строчные, без точки (`[a-z0-9_-]+`). Каждый `ContentKind` ровно один раз, расширение — не более чем в одной группе. Валидация при старте; данные проверяются тестами T-07-02.

| Группа (`ContentKind`) | Расширения (фрагмент) | Категория | Вес |
|---|---|---|---|
| `document` | doc docx odt rtf pdf txt md xls xlsx ods csv ppt pptx odp one epub | UserFiles | 1.0 |
| `photo` | jpg jpeg png heic webp gif tif tiff bmp | UserFiles | 0.6 |
| `photo_raw` | cr2 cr3 nef arw dng orf rw2 raf srw pef | UserFiles | 1.0 |
| `video` | mp4 mov mkv avi m2ts mts | UserFiles | 0.4 |
| `audio` | mp3 flac wav m4a ogg aiff | UserFiles | 0.4 |
| `creative_project` | psd psb kra xcf clip ai indd afphoto afdesign blend c4d max ma mb ztl spp sbs aep prproj drp veg fcpbundle | UserFiles | 1.0 |
| `audio_project` | flp als ptx cpr rpp logicx song aup3 | UserFiles | 1.0 |
| `dev_project` | sln csproj vcxproj uproject unity godot | DevEnvironment | 0.9 |
| `code` | rs py js ts cs cpp c h go java kt swift lua gd | DevEnvironment | 0.5 |
| `credentials` | kdbx kdb pfx p12 pem key ppk gpg asc ovpn | Credentials | 1.0 |
| `ebook_mail` | pst ost mbox eml | UserFiles | 0.9 |
| `archive` | zip 7z rar tar gz | UserFiles | 0.2 |
| `vm_disk` | vhd vhdx vmdk vdi qcow2 | UserFiles | 0.3 (очень большие → предупреждение) |
| `binary` | exe dll msi sys cab | Reinstallable | −1.0 |

Неперечисленные расширения получают вес 0.

#### 4.3.3 Кластеризация в папки-кандидаты
Нужно, чтобы пользователь увидел `D:\Work\Clients` как одну находку, а не 12 000 файлов.

1. Однопроходный обход (`scanner.walk`) с агрегацией по директориям: для каждой директории считаются `user_weight = Σ(weight(ext) × min(size, 50 МБ)/1 МБ)`, `bytes`, `files`, `binary_bytes`, `newest_mtime`. Уточнения (T-07-07): МБ = 2^20 байт; файлы считаются по SPEC-03 §4.3 шаг 3 (ссылки не учитываются); вес применяется к суммам `min(size, 50 МиБ)` по группам в фиксированном порядке, поэтому результат не зависит от порядка обхода (NFR-07-04); файлы групп `credentials`/`ebook_mail` собираются при обходе для п. 5.
2. Агрегаты сворачиваются вверх по дереву (post-order), чтобы получить поддерево.
3. **Выбор кластера:** директория `D` становится кандидатом, если:
   - `subtree.user_weight ≥ cfg.usr.min_weight` (по умолчанию 20), **и**
   - `subtree.binary_bytes / subtree.bytes < 0.3`, **и**
   - ни один предок `D` (до корня обхода, не включая корень диска) не является кандидатом, **и**
   - «доминирование»: если среди не покрытых `claimed` детей `D` ровно один `C` с `C.user_weight ≥ 0.9 × D.user_weight`, `C` сам проходит пороги п. 3, а положительный вес остатка `D` без `C` (собственные файлы `D` и прочие дети; сумма вкладов групп с весом > 0) меньше `min_weight`, кандидатом вместо `D` становится `C`, и проверка повторяется для `C`. Иначе кандидат — `D`: спуск не теряет соседей `C`, которые могли бы стать кластером.
4. Корень диска (`D:\`) никогда не становится кандидатом. Вместо него кандидатами становятся его дети по тем же правилам.
5. Одиночные ценные файлы (`credentials`, `ebook_mail`) вне кластеров дают находку типа `File`.
6. Лимит: максимум `cfg.usr.max_candidates` (по умолчанию 200) кластеров на скан. Кластеры сортируются по `user_weight` desc, остальные попадают в issue `heuristic.usr_truncated`.

Категория кластера — категория доминирующей по весу группы (§4.3.2). Если доля `credentials` > 0,
`sensitivity = High` и добавляется тег `credentials-inside`. `evidence.message_args`
содержит топ-3 группы с количеством файлов («1 240 фото RAW, 36 проектов Photoshop»).

Уточнения (T-07-08): H-JUNK (`junk_verdict_with_siblings`, §4.5) проверяется для каждой рассматриваемой папки до порогов п. 3 и для каждого доминирующего ребёнка до спуска в него; `siblings` — имена остальных подпапок родителя (обход хранит только папки; `target`/`bin`/`obj` — условные глобальные исключения SPEC-03 §4.5). Сводка строится из агрегатов (путь, размер, число файлов, `newest_mtime`, без маркеров), поэтому строки 2, 4, 5 §4.5 здесь не срабатывают. В мусорную папку H-USR не спускается: если она проходит пороги п. 3, она даёт находку с вердиктом §4.5 (FR-07-07) без тега `credentials-inside`, а ценные файлы внутри (п. 5) получают свои находки и попадают в её `exclude`; иначе находки нет. Папка с весом положительных групп < `min_weight` не рассматривается вместе с поддеревом. Кандидатом никогда не становится папка, равная Known Folder или содержащая её (`C:\Users`, `{HOME}`): рассматриваются её дети. Стандартная папка §4.3.1, не покрытая `claimed` и с файлами, даёт одну находку на всю папку (`heuristic.usr.user_folder`, confidence 0.7, вне лимита п. 6), внутрь кластеры не ищутся. Покрытые `claimed` потомки вычитаются из агрегатов и попадают в `exclude` (как §4.2.4, без порога остатка). Находка кластера: `FileSet` всей папки, confidence 0.7, `heuristic.usr.cluster`, `app = None`, `message_args`: `files`, `bytes`, `group1..3` (kind из `extensions.yaml`), `group1..3_files`, `cloud_only_files` (если есть); категория — группа с наибольшим вкладом `weight × Σmin(size, 50 МиБ)` (> 0), иначе `UserFiles`; теги `credentials-inside`, `cloud-synced`, `huge` (> 50 ГиБ). Одиночный файл (п. 5): `Target::File`, категория его группы, confidence 0.9, `heuristic.usr.valuable_file`, `message_args`: `bytes`, `group`; ценные файлы кластеров, отброшенных лимитом, тоже получают такие находки. Лимит п. 6 считает и мусорные кластеры (при равном весе — порядок обхода); issue `heuristic.usr_truncated` — Warning, source `heuristics`, `{count, limit}`. Порядок выдачи: кластеры в порядке обхода, затем файлы по пути. Обход отменён или неполон — H-USR находок не даёт.

### 4.4 H-GIT: git-репозитории

#### 4.4.1 Поиск
- Во время обхода §4.3.1 **и** в `{HOME}` (без AppData, до глубины `cfg.git.max_depth = 6`)
  ищутся каталоги, содержащие `.git` (папку или файл-gitlink worktree).
- Спуск внутрь найденного репозитория не делается (сабмодули читаются через gix).
- Bare-репозитории (`HEAD` + `objects` + `refs` в каталоге) тоже распознаются.

#### 4.4.2 Анализ (gix, только чтение)

```rust
pub struct GitState {
    pub head_branch: Option<String>,
    pub detached: bool,
    pub remotes: Vec<String>,            // имена; URL обезличиваются (user:pass@ удаляется)
    pub dirty_files: u32,                // изменённые отслеживаемые
    pub untracked_files: u32,            // не игнорируемые неотслеживаемые (лимит подсчёта 10 000)
    pub unpushed_commits: u32,           // Σ по локальным веткам: ahead относительно upstream; ветка без upstream считается целиком (лимит 1000)
    pub local_only_branches: u32,        // ветки без upstream
    pub stash_entries: u32,              // refs/stash reflog
    pub has_lfs: bool,
    pub ignored_heavy_dirs: Vec<(String, u64)>, // игнорируемые каталоги > 50 МБ: node_modules, target, .venv, build, dist ...
    pub last_commit_time: Option<OffsetDateTime>,
}
```

Если gix не справился (повреждённый репозиторий, неподдерживаемое расширение), выдаётся
`ScanIssue::Warning` и находка без `GitState` с confidence 0.5.

#### 4.4.3 Классификация

| Условие | Тег | Категория | Confidence | Смысл для SPEC-09 |
|---|---|---|---|---|
| нет remotes | `git-no-remote` | DevEnvironment | 0.95 | незаменимо |
| `dirty + untracked + unpushed + stash > 0` | `git-unsaved` | DevEnvironment | 0.95 | незаменимо (частично) |
| всё запушено, чисто | `git-clean` | Reinstallable | 0.85 | можно `git clone` |

`evidence.message_args`: `dirty`, `untracked`, `unpushed`, `stash`, `branches`, `remote` (имя хоста без учётных данных).

Уточнения (T-07-09): репозитории ищутся в общем обходе §4.3.1; `{HOME}` обходится отдельно (до `git.max_depth`, без AppData), только если общий обход до него не дошёл; из этого обхода отбрасываются лишь репозитории, уже найденные общим обходом (и папки внутри его bare-репозиториев). `parent` репозитория — ближайший объемлющий репозиторий по результатам обоих обходов. Внутрь bare-репозитория поиск не идёт; папки из `claimed` пропускаются. Приоритет строк §4.4.3: нет remotes > unchecked > unsaved > clean; репозиторий без remotes получает оба тега `git-no-remote` и `git-unsaved` (`heuristic.git.no_remote`), unsaved — `heuristic.git.unsaved`, clean — `heuristic.git.clean`. Всегда тег `git`, а также `cloud-synced` (есть файлы только в облаке, `message_args.cloud_only_files`) и `huge` (> 50 ГиБ); `app = None`, `Target::FileSet { include: ["**"] }`. Рабочая копия с файлами только в облаке не проверяется (status не запускается, чтобы не скачивать файлы) и считается unsaved. Коммиты detached `HEAD`, которых нет ни в одной ветке, считаются незапушенными. `refs/stash` без reflog считается одной записью. Ошибка gix: находка `heuristic.git.failed` (confidence 0.5, DevEnvironment, без `GitState`) и `ScanIssue::Warning heuristic.git_failed {error}`, source `heuristics`, путь и текст ошибки обезличены. Сверх `git.max_repos` репозитории не читаются: находка `heuristic.git.not_analyzed` (confidence 0.5, DevEnvironment, тег `truncated`) и одна `ScanIssue::Warning heuristic.git_truncated {count, limit}`. Сабмодуль (gitlink по его пути в индексе внешнего репозитория) своей находки не даёт: его счётчики прибавляются к внешнему, тяжёлые каталоги — с префиксом пути сабмодуля; вложенные сабмодули сливаются от самых глубоких. Если сабмодуль не прочитан (ошибка gix или сверх `git.max_repos`), внешний репозиторий не считается clean: строка unsaved, как для рабочей копии с файлами только в облаке. Если рабочая копия не проверена (файлы только в облаке) или сабмодуль не прочитан, а у репозитория есть remotes, reason — `heuristic.git.unchecked` (тег `git-unsaved`, confidence и `message_args` те же, что у unsaved): состояние проверено не полностью, счётчики — то, что удалось найти. Внешний репозиторий получает `exclude` для вложенных репозиториев, не являющихся сабмодулями (в т.ч. вложенных в его сабмодули), и для потомков из `claimed`. `ignored_heavy_dirs` — игнорируемые каталоги > 50 МиБ с именем (без учёта регистра) из списка `node_modules`, `bower_components`, `.pnpm-store`, `target`, `.venv`/`.venv*`, `venv`, `build`, `dist`, `out`, `bin`, `obj`, `__pycache__`, `.gradle`, `.next`, `.nuxt`, `.svelte-kit`, `.parcel-cache`, `.turbo`, `.angular`, `.dart_tool`, `.tox`, `.mypy_cache`; остальные игнорируемые каталоги могут содержать данные пользователя и остаются в находке.

#### 4.4.4 Что сохранять
- `Target::FileSet { root: <repo>, include: ["**"], exclude: ignored_heavy_dirs }` — «рабочая копия без тяжёлых артефактов».
- Альтернатива для `git-unsaved`/`git-no-remote`: тег `git-bundle-available` и `Target::SystemExport { exporter_id: "git-bundle", params: { "repo": "<template>" } }` как **дочерняя находка** (не выбрана по умолчанию). Выполняет её `sk-backup` через `git bundle create <out> --all` плюс отдельно архив незакоммиченных файлов (`git stash create` без записи не подходит, поэтому просто копируются dirty и untracked файлы). Экспортёр `git-bundle` регистрируется в SPEC-06 (см. §9).

Уточнения (T-07-10): дочерняя находка `git-bundle` создаётся только для прочитанных репозиториев (включая bare) с тегом `git-unsaved` или `git-no-remote`; для `heuristic.git.failed`, `heuristic.git.not_analyzed` и слитых сабмодулей — нет. Тег `git-bundle-available` получает находка репозитория (UI показывает, что есть альтернатива); id дочерней добавляется в её `children`. Дочерняя: `Target::SystemExport { exporter_id: "git-bundle", params: { "repo": PathTemplate::from_path(repo).as_str() } }`, категория DevEnvironment, sensitivity Low (SPEC-06 §4.3), `app = AppRef { kind: System }` (как у находок `plan()`, SPEC-06 §4.1), `title` — как у репозитория, теги `git` и `alternative` (не выбирается по умолчанию, SPEC-09 §4.7 правило 1a; в `Totals` не учитывается, SPEC-09 §4.9), evidence `EvidenceSource::Heuristic { "h-git" }`, `message_key` `heuristic.git.bundle`, `message_args` и confidence — как у родителя. В выдаче идёт сразу после родителя. Наличие `git.exe` при скане не проверяется (результат не зависит от PATH машины): дочерняя предлагается всегда, без `git.exe` экспорт при бэкапе возвращает `NotAvailable` (SPEC-06 §4.3) и показывается как пропущенный (SPEC-10).

### 4.5 H-JUNK: мусор и переустанавливаемое

Работает над кандидатами H-UNK и H-USR (вызывается как функция `junk_verdict(&FolderSummary, &Environment) -> Option<MarkerVerdict>` до `classify_by_markers`) и
над подпапками уже найденных находок (генерирует `exclude`).

`FolderSummary` не содержит сведений о соседях папки, поэтому условия «рядом» (`Cargo.toml`, `*.csproj`) проверяются только в `junk_verdict_with_siblings`; H-USR и генерация `exclude` передают имена записей родителя. Имена сравниваются без учёта регистра с последними сегментами пути (шаблона и каждого его резолва) целиком.

| Признак | Результат | Confidence |
|---|---|---|
| Имя совпадает (без учёта регистра) с `cache`, `caches`, `cache2`, `gpucache`, `code cache`, `shadercache`, `dxcache`, `glcache`, `temp`, `tmp`, `crashdumps`, `crashpad`, `logs`, `log`, `blob_storage`, `service worker\cachestorage`, `webcache` | `Cache` | 0.9 |
| Маркер `CacheLike` без `ConfigLike` | `Cache` | 0.75 |
| Имя `node_modules`, `.venv`, `venv`, `__pycache__`, `target` (при наличии `Cargo.toml` рядом), `bin`/`obj` (при наличии `*.csproj`), `.gradle`, `.m2\repository`, `.nuget\packages`, `pip\cache` | `Cache` (restorable) | 0.95 |
| `HasExecutables` и путь внутри/равен `InstallLocation` установленной программы | `Reinstallable` | 0.9 |
| `HasExecutables`, нет `ConfigLike`/`SqliteFiles`, mtime всех файлов ≈ одинаковый (разброс < 1 час) | `Reinstallable` | 0.7 |
| Папка лаунчера или игровой библиотеки | `Reinstallable` | 0.95 |
| Имя совпадает с известным «скачиваемым контентом»: `Steam\steamapps\shadercache`, `NVIDIA\DXCache`, `Package Cache`, `Downloaded Installations`, `SquirrelTemp`, `*\Updates`, `*\update` | `Cache` | 0.9 |

Если совпало несколько строк, побеждает строка с наибольшим confidence, при равенстве — по порядку таблицы. «Папка лаунчера» — `LauncherInfo.root`; «игровая библиотека» — `install_dir` игры, папка с последними сегментами `steamapps\common` или общий родитель `install_dir` не менее двух разных известных игр (родитель единственной игры библиотекой не считается — в нём могут быть пользовательские файлы). Сравнение на равенство: подпапки (например `userdata`) под строку не попадают. `InstallLocation` и папки лаунчеров/игр без именованного компонента, а также равные известной папке или содержащие её (`C:\`, `C:\Users`, `{HOME}`, `{PROGRAMFILES}`, `{LOCALAPPDATA}` …), игнорируются.

Ключи причин (`reason_key`) по строкам таблицы: 1 — `heuristic.junk.cache_name`, 2 — `heuristic.junk.cache_like`, 3 — `heuristic.junk.restorable`, 4 — `heuristic.junk.installed_program`, 5 — `heuristic.junk.uniform_binaries`, 6 — `heuristic.junk.launcher`, 7 — `heuristic.junk.downloadable`.

Маленькие файлы-исключения, найденные внутри «мусора» (например `settings.json` в папке
`logs`), не спасают папку: сохранение конфигов — задача правил SPEC-04.

Уточнения (T-07-13), `exclude` над подпапками находок: подпапка находки попадает в `exclude`, если `junk_verdict_with_siblings` вернул для неё вердикт и её поддерево ≥ 1 МиБ; берутся только верхние такие подпапки, внутрь мусорной подпапки поиск не идёт; мелкий мусор остаётся в находке. Папки под глобальными исключениями SPEC-03 §4.5 (`node_modules`, `.venv*`, `__pycache__`, `target`+`Cargo.toml` …) в `exclude` не добавляются: Measure и бэкап их и так пропускают. Для H-USR подпапки и их агрегаты берутся из общего обхода §4.3.1, `siblings` — имена остальных подпапок родителя. Для H-UNK проверяются только прямые дети из `summary.top_children` (до 10 крупнейших) и только по строкам таблицы, зависящим от имени (1, 3, 6, 7); строки 2, 4, 5 требуют маркеров и не проверяются; `siblings` — имена из `top_children`; второго обхода нет (NFR-07-01). Не затрагиваются: находки, которые сами мусор (вердикт Cache/Reinstallable — H-UNK или мусорный кластер H-USR), находки `Unknown` без сводки, dot-файлы, UWP-пакеты (свой `exclude`, §4.2.3), находки H-WEB и H-GIT (свои таблицы `exclude`, §4.6, §4.4.3). Мусорные `exclude` не считаются покрытыми: не участвуют в проверке остатка (10% / 1 МиБ, §4.2.4, §5), не меняют агрегаты и пороги кластеров H-USR и не добавляются в `claimed`. Ценные файлы (§4.3.3 п. 5) внутри исключённой подпапки получают свою находку `heuristic.usr.valuable_file`, как внутри мусорного кластера (T-07-08); их пути в `exclude` не попадают. Стандартную папку, уже покрытую `claimed` (например правилом `user-folders` SPEC-04), H-USR не трогает: её `exclude` — дело SPEC-04; T-07-13 касается только стандартных папок, из которых находку делает сам H-USR. При `enabled.junk = false` эти `exclude` не строятся.

Уточнение (T-07-16), настройки рядом с кэшем: если строка 2 сработала для кандидата H-UNK, а его собственное имя не кэш-имя (строка 1), то до вердикта проверяется **остаток** — содержимое папки без прямых подпапок, которые мусор по имени (строки 1, 3, 6, 7). Остаток классифицируется по §4.7 отдельной сводкой с этими подпапками в исключениях (дополнительный `summarize` только для таких папок). Если получилась категория, отличная от `Cache`, `Reinstallable` и `Unknown`, находка получает её вместе с `reason_key` и confidence, а мусорные подпапки ≥ 1 МиБ уходят в `exclude` по правилам T-07-13. Иначе вердикт строки 2 остаётся прежним. Из остатка исключаются и потомки из `claimed`: у них свои находки. `message_args`, теги и сводка для LLM берутся из сводки остатка. Если в папке нет мусорных подпапок или кроме них и `claimed` ничего нет, второй `summarize` не выполняется. Ошибка чтения остатка оставляет вердикт строки 2, отмена прерывает эвристику. К вердикту остатка применяется обычный `unknown_threshold`: при меньшем confidence находка становится `Unknown` и уходит в LLM. Проверка остатка выполняется и при `enabled.junk = false`, но `exclude` тогда не строится. Правило о маленьких файлах-исключениях выше относится к самим мусорным папкам (`logs\settings.json`) и не меняется.

Для папки, добавленной вручную (`evaluate_folder`, §4.1), остаток проверяется так же, `claimed` при этом пуст. Если вердикт дал остаток, находка получает его категорию, `reason_key`, confidence, `message_args` и теги (в том числе `huge` — по размеру остатка), но сохраняется целиком, без `exclude`, поэтому её `stats` считаются по всей папке. `FolderEvaluation.summary` — тоже сводка всей папки, кроме случая, когда вердикт дал остаток, но находка стала `Unknown` из-за порога: тогда для LLM берётся сводка остатка, как в скане.

### 4.6 H-WEB: профили Electron/Chromium

Детект: маркер `ElectronApp` или `ChromiumProfile` (SPEC-02 §4.1).

| Подпапка / файл | Роль | Решение |
|---|---|---|
| `Local Storage`, `IndexedDB`, `Session Storage`, `databases` | данные приложения | include |
| `Preferences`, `Local State`, `settings.json`, `config.json`, `*.json` в корне | настройки | include |
| `Cookies`, `Login Data`, `Web Data`, `Network\Cookies` | учётные данные | include, `sensitivity = High`, тег `browser-credentials` (шифруются DPAPI, на другой машине не расшифруются, предупреждение `heuristic.dpapi_bound`) |
| `Cache`, `Code Cache`, `GPUCache`, `DawnCache`, `GrShaderCache`, `ShaderCache`, `Service Worker\CacheStorage`, `Crashpad`, `blob_storage`, `logs` | кэш | exclude |
| `extensions`, `Extensions` | переустанавливаемое | exclude, если рядом есть манифест синхронизации, иначе include |

Итог: одна находка на профиль с `include`/`exclude` из таблицы, категория `AppData`,
confidence 0.8. `title = "<AppName> — данные приложения"`. Полноценные браузеры (Chrome, Edge,
Firefox, Brave, Opera) покрываются правилами SPEC-04, и H-WEB их не трогает, так как они в `claimed`.

Уточнения (T-07-06): кандидаты — кандидаты H-UNK вида «папка» (§4.2.1–§4.2.2, включая `{PROGRAMDATA}` без фильтра свежести; UWP-пакеты и dot-файлы — нет), не покрытые `claimed`, и их подпапка `User Data` (не ссылка, не исключена глобально, не в `claimed`). Детект — по маркерам сводки глубины 2; `ChromiumProfile` важнее `ElectronApp`; `reason_key` — `heuristic.web.chromium` / `heuristic.web.electron`. Корень профиля — папка с маркером. Папка, все записи корня которой — кэш-строки таблицы, профилем не считается (остаётся H-UNK). `include` пуст (вся папка): строки «include» сохраняются вместе с данными вне таблицы (`sql\`, `attachments\`) — корень уходит в `claimed`, и невключённое не увидела бы ни одна эвристика. `exclude`: кэш-строки как `**/<имя>` (корень и любая глубина: `User Data\<профиль>`, `Partitions\<имя>`), затем `Extensions` при манифесте синхронизации, затем верхние потомки из `claimed` (относительные пути как в §4.2.4, без порога остатка). Манифест синхронизации — папка `Sync Data` рядом с `Extensions`; `Extensions`/`Sync Data` и учётные данные ищутся в корне профиля и в каждой его некэшевой подпапке. Учётные данные → `sensitivity = High`, тег `browser-credentials`, `notes_key = "heuristic.dpapi_bound"` (не ScanIssue). `title` = `<имя папки-кандидата> — heuristic.title.app_data` (суффикс GUID/хэш и −0.1 к confidence по §5), `message_args = { app }`, теги — из маркеров сводки. Ошибки чтения H-WEB сообщает только при выключенном H-UNK; нечитаемый кандидат не попадает в `claimed`. Если H-WEB взял `User Data`, H-UNK создаёт находку на остаток папки приложения по §4.2.4.

### 4.7 Классификация по маркерам

`classify_by_markers` — упорядоченный список правил, первое совпадение побеждает:

| # | Условие на `FolderSummary` | Категория | Confidence | reason_key |
|---|---|---|---|---|
| 1 | `junk_verdict` вернул Some | из §4.5 | из §4.5 | `heuristic.junk.*` |
| 2 | путь под `{SAVED_GAMES}` | GameSave | 0.7 | `heuristic.saved_games` |
| 3 | маркер `UnrealSaveGames` | GameSave | 0.8 | `heuristic.unreal_saves` |
| 4 | маркер `UnityGame` и есть файлы без расширения/`.dat`/`.sav`/`.json` | GameSave | 0.65 | `heuristic.unity_game` |
| 5 | расширения `.sav`, `.save`, `.sl2`, `.ess` > 20% файлов | GameSave | 0.75 | `heuristic.save_ext` |
| 6 | путь `{HOME}\.*` и `ConfigLike`, размер < 10 МБ | DevEnvironment | 0.65 | `heuristic.dotfolder` |
| 7 | `ConfigLike`, размер < 5 МБ, нет `HasExecutables` | AppConfig | 0.6 | `heuristic.config_like` |
| 8 | `SqliteFiles` и `newest_mtime` < 90 дней | AppData | 0.55 | `heuristic.sqlite_recent` |
| 9 | `DocumentHeavy` или `MediaHeavy` вне AppData | UserFiles | 0.7 | `heuristic.user_content` |
| 10 | `ProjectLike` | DevEnvironment | 0.7 | `heuristic.project_like` |
| 11 | `total_bytes == 0` или `file_count == 0` | Cache | 0.95 | `heuristic.empty` (находка **не создаётся**, только claimed) |
| 12 | иначе | Unknown | 0.0 | `heuristic.unknown` |

Пороги правил 5, 7 и 8 (`20%`, `5 МБ`, `90 дней`) вынесены в `HeuristicsConfig::thresholds` с дефолтами из таблицы; порог правила 6 (10 МБ) фиксирован. Уточнения: сравнения строгие, как в таблице; МБ = 2^20 байт. Правило 2 — путь равен `{SAVED_GAMES}` или лежит под ним (по резолвленному пути, а если папка неизвестна — по токену в начале шаблона). Правило 5 — доля по `ext_histogram` (top-15) от `file_count`. Правило 6 — прямой потомок `{HOME}`, имя начинается с точки. Правило 8 — `now − newest_mtime < sqlite_recent_days`; mtime в будущем считается недавним, без `newest_mtime` правило не срабатывает. Правило 9 — «AppData» = под `{APPDATA}`, `{LOCALAPPDATA}`, `{LOCALLOW}` или `{HOME}\AppData`. Правило 11 не срабатывает при `truncated = true`: обрезанная сводка не доказывает пустоту, папка уходит в правило 12.

### 4.8 Формирование Finding

```rust
fn make_finding(root: &Path, v: &MarkerVerdict, s: &FolderSummary, h: &'static str, env: &Environment) -> Finding {
    Finding {
        id: FindingId::for_target(&target),                // SPEC-02 §2.7
        target: Target::FileSet { root: PathTemplate::from_path(root, env), resolved: root.into(),
                                  include: v.include.clone(), exclude: v.exclude.clone() },
        category: v.category, app: guess_app(root, env),
        title: display_name(root),
        evidence: vec![Evidence { source: EvidenceSource::Heuristic { heuristic_id: h.into() },
                                  message_key: v.reason_key.into(), message_args: args_from(s), confidence: v.confidence }],
        stats: None,                                        // заполнит фаза Measure (summary уже содержит размер, но источник истины — Measure)
        sensitivity: sensitivity_for(v.category, s),
        score: None, default_selected: false, requires_elevation: false,
        tags: tags_from(s), children: vec![],
    }
}
```
Теги из маркеров: `CloudSynced` → `cloud-synced`, `GitRepo` → `git`, `UnityGame` → `unity`.

### 4.9 Конфигурация

Секция `heuristics` в `savekeeper.config.json` (SPEC-01 §4.8.2). Тип `HeuristicsConfig` определён в `sk-core::config` (SPEC-01 §4.8.2) и реэкспортируется из `sk-heuristics`; поля и дефолты ниже нормативны:
```jsonc
"heuristics": {
  "enabled": { "unk": true, "usr": true, "git": true, "junk": true, "web": true },
  "unknown_threshold": 0.6,
  "usr": { "min_weight": 20, "max_candidates": 200, "scan_all_fixed_drives": true },
  "git": { "max_depth": 6, "max_repos": 200 },
  "thresholds": { "save_ext_ratio": 0.2, "config_max_bytes": 5242880, "sqlite_recent_days": 90 }
}
```

## 5. Ошибки и граничные случаи

| Ситуация | Поведение |
|---|---|
| Нет доступа к папке-кандидату (ACL) | Находка `Unknown` с `stats.truncated = true`, `ScanIssue::Warning heuristic.access_denied`. В LLM не отправляется (нет summary). |
| Иная ошибка чтения кандидата | Как при ACL, но `ScanIssue::Warning heuristic.read_failed {error}`. Папка исчезла (NotFound) — пропуск. Нечитаемая зона — только issue (source `heuristics`). |
| Символьные ссылки и junction (`Application Data` → `AppData\Roaming`) | Не следуем (SPEC-03), кандидатом не считаем. |
| OneDrive Files On-Demand (плейсхолдеры) | SPEC-03 не читает содержимое плейсхолдеров. Кластер получает тег `cloud-synced`, а evidence поясняет, что файлы уже в облаке. |
| Огромный кандидат (> 50 ГБ) | Создаётся, тег `huge`, SPEC-09 не выберет его по умолчанию. |
| Репозиторий внутри другого репозитория (не сабмодуль) | Обе находки. Внешний получает `exclude` для внутреннего. |
| `.git` — файл (worktree / submodule gitlink) | Анализ через gix по gitdir. Если gitdir вне обхода, всё равно открываем. |
| Запись `scan.ignored_templates` — не шаблон или не абсолютный путь | `ScanIssue::Warning heuristic.bad_ignored_template {error}`, source `heuristics`, `path` — сама запись (обезличена). Запись пропускается, остальные действуют. |
| Шаблон из `scan.ignored_templates` корректен, но на этом ПК не резолвится (`{ONEDRIVE}` без OneDrive) | Пропускается без issue: конфиг мог приехать с другого ПК. |
| Выбранного диска нет или он исчез до обхода | Скан идёт без него, `ScanIssue::Warning issue.scan.drive_missing {drive}`. |
| Стандартная папка пользователя на диске, который не обходится (кроме случая §4.3.1, когда папка обходится отдельно) | `ScanIssue::Warning heuristic.folder_not_searched {drive}`, папка не обходится (§4.3.1, T-07-15). |
| Отмена | Эвристики проверяют токен на каждом кандидате / каждые 1000 записей обхода, возвращают частичный `HeuristicOutput`, пайплайн отдаёт `Cancelled`. |
| Кандидат уже в `claimed` частично (правило взяло `Foo\config`) | Находка на остаток с `exclude` (§4.2.4), если остаток ≥ 10% или ≥ 1 МБ. Иначе пропуск. |
| Встроенные `vendors.txt`/`extensions.yaml` не прошли валидацию (сломанная сборка, исключается тестами T-07-02) | `ScanIssue::Error heuristic.data_invalid {error}`, source `heuristics`; эвристики работают без этих данных. |
| Имя папки — GUID/хэш (`{3F2504E0-...}`, `a8f3c9...`) | Title получает суффикс `(неизвестно)`, confidence понижается на 0.1. Кандидат для LLM. |

## 6. Тестирование

- **Unit (кроссплатформенные)**, на `Environment::fake` + фикстурах `fixtures/fs/heuristics/*` (SPEC-12):
  - `classify_by_markers`: таблица ≥ 25 кейсов (по каждому правилу §4.7 + граничные пороги).
  - `junk_verdict`: все имена §4.5, регистронезависимость, `target` без `Cargo.toml` → не мусор.
  - Кластеризация §4.3.3: дерево `D:\Work\{ClientA,ClientB}\*.docx` → один кластер `D:\Work`. Дерево с доминирующим ребёнком → спуск. Корень диска → никогда. `max_candidates` → issue.
  - H-UNK: вендорный контейнер `Adobe\*` → кандидаты второго уровня. Частичное покрытие → exclude. UWP-пакет с `wgs` → GameSave.
  - H-WEB: Electron-фикстура → `include` пуст, `exclude` = кэш-строки таблицы; Chromium-фикстура (`User Data` с профилями, синхронизируемые расширения, учётные данные); вместе с H-UNK — без `Unknown` и без дублей.
  - Детерминизм: два прогона дают одинаковый JSON (insta-снапшот).
- **Git** (кроссплатформенно, репозитории создаются в tempdir через `gix`/`git` CLI в тесте): no-remote, dirty, untracked, unpushed, stash, clean, gitlink worktree, повреждённый HEAD → issue. Проверяется, что mtime файлов в `.git` не меняется после анализа (NFR-07-05).
- **Windows-only**: реальный `Environment::detect()` + скан `{LOCALAPPDATA}` без паник. Каждая top-level папка представлена ровно одной находкой или покрыта `claimed` (FR-07-02).
  Уточнения (T-07-12): `crates/sk-heuristics/tests/win_heuristics.rs`, `#![cfg(windows)]`, без `#[ignore]` (только чтение). `HeuristicsCollector` с `web` и `unk` (git/usr выключены), `RealFs`, `Environment::detect()`. Для каждой записи зоны `{LOCALAPPDATA}` по §4.2.1–§4.2.3 (вендоры и `Packages` раскрываются в детей) — не больше одной находки с этим корнем, и запись покрыта `claimed` или имеет claimed-потомков (остаток < порога §5). Пропускаются: глобальные исключения, ссылки, папки, равные Known Folder или содержащие его (как в H-UNK), `Microsoft.Windows.*`/`MicrosoftWindows.*` и записи, исчезнувшие за время прогона. Время прогона печатается для справки по NFR-07-01, без assert.
- **Бенчмарк** (`criterion`, ручной запуск): `cargo bench -p sk-heuristics --bench usr` (`crates/sk-heuristics/benches/usr.rs`), NFR-07-02. Переменные — как в SPEC-03 §6: `SK_BENCH_DIR` обязательна (без неё пропуск с сообщением; папка на `C:` запрещена), `SK_BENCH_FILES` — число файлов (по умолчанию 1 000 000 под `cargo bench`, 1 000 в тестовом режиме). Дерево постоянное: `SK_BENCH_DIR\usr-<N>` с маркером `usr-<N>.marker` рядом, маркер пишется последним; бенчмарк никогда ничего не удаляет и не перезаписывает. Форма — как у дерева SPEC-03 (по 10 подпапок, по 100 файлов в листе). Расширения файлов чередуются по группам §4.3.2 (document, photo, code, binary, без группы); почти все файлы пустые. Каждый сотый лист содержит один `.docx` размером 21 МиБ (через `set_len`, данные не пишутся). Чтобы кластеры опускались до листьев (§4.3.3 п. 3, доминирование), в каждой папке первого уровня (если уровней ≥ 2) лежит `bin.exe` размером 128 МиБ (через `set_len`): корень дерева и папки первого уровня — binary ≥ 30%. Лист с `k % 1000 == 500` дополнительно содержит `.exe` размером 10 МиБ (binary ≥ 30%, кластера нет). В листьях-кластерах `k % 1000 == 300`/`700` файлы начиная с 50-го лежат в мусорной подпапке `cache`/`logs` (в ней файл 2 МиБ; уходит в `exclude` кластера, T-07-13). Лист `k % 1000 == 905` содержит `.kdbx` размером 2 КиБ вне кластеров. Для 1 млн файлов ожидается 90 кластеров (меньше `max_candidates`) и 10 находок `File`; около 3,4 ГиБ на диске. Измеряется `HeuristicsCollector` только с `usr` (git/unk/web выключены, junk включён) на `RealFs`: `Environment::detect()` с пустым `drives`, `scan.extra_roots = [дерево]`. Бенчмарк печатает время одного прогона, число кластеров и пиковую память процесса-пробы: `PeakWorkingSet64` из `Get-Process` (как в бенчмарке SPEC-05), без вычета базовой линии и вердикт: бюджет NFR-07-02 масштабируется линейно по числу записей (1 млн файлов ≤ 45 с), память ≤ 300 МБ без масштабирования. Объём в байтах на время не влияет, прогон на 1 ТБ не нужен.

## 7. Задачи

- [x] **T-07-01** — Каркас `sk-heuristics`: `HeuristicsCollector`, трейт `Heuristic`, `HeuristicContext`, порядок выполнения и накопление `claimed`, реэкспорт `HeuristicsConfig` (тип и дефолты §4.9 реализуются в SPEC-01 T-01-04). *Зависит:* T-01-03, T-01-04. *Готово, когда:* коллектор с пустыми эвристиками встроен в `ScanPipeline` и проходит интеграционный тест.
- [x] **T-07-02** — Данные: `vendors.txt`, `extensions.yaml` + загрузчик (include_bytes, валидация при старте). *Готово, когда:* unit-тест: все группы парсятся, нет дублей расширений.
- [x] **T-07-03** — `junk_verdict` (§4.5). *Зависит:* T-07-01. *Готово, когда:* тесты §6.
- [x] **T-07-04** — `classify_by_markers` (§4.7) с конфигурируемыми порогами. *Зависит:* T-07-03, T-02-07. *Готово, когда:* таблица ≥ 25 кейсов зелёная.
- [x] **T-07-05** — H-UNK: зоны, вендоры, UWP, частичное покрытие, `make_finding`, сбор `unknown`. *Зависит:* T-07-04, SPEC-03 `summarize`. *Готово, когда:* тесты H-UNK + FR-07-02 на фикстуре.
- [x] **T-07-06** — H-WEB. *Зависит:* T-07-01. *Готово, когда:* тест на Electron- и Chromium-фикстуре.
- [x] **T-07-07** — Общий обход корней (§4.3.1) с исключениями и агрегацией по директориям. *Зависит:* SPEC-03 `walk`. *Готово, когда:* агрегаты совпадают с эталоном на фикстуре.
- [x] **T-07-08** — H-USR: кластеризация §4.3.3, одиночные ценные файлы, лимиты. *Зависит:* T-07-07, T-07-02.
- [x] **T-07-09** — H-GIT: поиск репозиториев, `GitState` через gix (только чтение), классификация §4.4.3, exclude тяжёлых каталогов. *Зависит:* T-07-07. *Готово, когда:* git-тесты §6 + проверка неизменности `.git`.
- [x] **T-07-10** — Дочерняя находка `git-bundle` (§4.4.4) + согласование экспортёра с SPEC-06. *Зависит:* T-07-09.
- [x] **T-07-11** — Ключи i18n `heuristic.*` (ru, en) в общем каталоге UI (SPEC-11), включая `heuristic.junk.*` (§4.5), `heuristic.data_invalid`, `heuristic.read_failed` (§5), `heuristic.dotfile` (§4.2.1), `heuristic.uwp_saves`, `heuristic.uwp_package` (§4.2.3), `heuristic.title.unrecognized` (суффикс заголовка для GUID/хэш-имён, §5), `heuristic.web.electron`, `heuristic.web.chromium`, `heuristic.title.app_data`, `heuristic.dpapi_bound` (§4.6), `heuristic.usr.cluster`, `heuristic.usr.user_folder`, `heuristic.usr.valuable_file`, `heuristic.usr_truncated {count, limit}` (§4.3.3), `heuristic.git.no_remote`, `heuristic.git.unsaved`, `heuristic.git.clean`, `heuristic.git.failed`, `heuristic.git.not_analyzed`, `heuristic.git_failed {error}`, `heuristic.git_truncated {count, limit}`, `heuristic.git.bundle`, `heuristic.git.unchecked` (§4.4). *Зависит:* T-07-04.
- [x] **T-07-12** — Windows-интеграционный тест и бенчмарк H-USR. *Зависит:* T-07-05, T-07-08.
- [x] **T-07-13** — H-JUNK над подпапками находок (§4.5, второй абзац; §4.3.1): тяжёлые подпапки-мусор внутри находок H-USR и H-UNK (в т.ч. стандартных папок) уходят в их `exclude`. *Зависит:* T-07-08. *Готово, когда:* тест: кластер и стандартная папка с `logs`/`cache`/`Temp` (≥ 1 МиБ) внутри → `exclude` содержит их, отдельных находок-дублей нет; `node_modules` внутри (глобальное исключение) — нет ни в `exclude`, ни отдельной находкой.
- [x] **T-07-14** — `scan.ignored_templates` в эвристиках (FR-07-10). *Зависит:* T-07-08, T-07-09. *Готово, когда:* игнорируемая папка не даёт находок H-UNK, H-WEB, H-USR и H-GIT, а правило внутри неё срабатывает. Ключ i18n `heuristic.bad_ignored_template` (ru, en).
- [x] **T-07-15** — `ScanScope`, `ScanOptions.drives`, диски по умолчанию без USB (FR-07-11). *Зависит:* T-07-07, T-02-13. *Готово, когда:* тесты: снятый диск не обходится, системный обходится всегда, USB — только по выбору, `--roots` из CLI доходит до обхода, отсутствующий диск даёт предупреждение. Ключи i18n `heuristic.folder_not_searched`, `issue.scan.drive_missing` (ru, en).
- [x] **T-07-16** — Настройки рядом с кэшем (§4.5, уточнение T-07-16) (до переименования — T-07-15, коммит `ea306a3`; номер T-07-15 занят выбором дисков): неизвестная программа с маленьким `prefs.json` и большей по размеру `Cache\` сейчас целиком получает `Cache`, и настройки не сохраняются. *Зависит:* T-07-08, T-07-13, T-12-07. *Готово, когда:* тесты: `prefs.json` + `Cache` → `AppConfig`, при `Cache` ≥ 1 МиБ она в `exclude`; папка только из кэша или логов и `logs` с `settings.json` внутри по-прежнему `Cache`; в `fixtures/expected/messy.findings.yaml` убран `known_gap` у `Media Player 01`, recall `messy` 10/10; NFR-07-01 соблюдён.
- [x] **T-07-17** — Прогресс эвристик: общее растущее число и текущая папка обхода (§4.1). *Зависит:* T-07-07. *Готово, когда:* тест: за фазу `done` не уменьшается при всех пяти эвристиках, `current` обхода лежит внутри корня и меняется.

## 8. Критерии приёмки

- [ ] FR-07-02: на эталонной Windows-машине каждая top-level папка зон §4.2.1 либо в `claimed`, либо даёт находку.
- [ ] На эталонной машине найдены все git-репозитории с незапушенными изменениями из вручную составленного списка.
- [ ] Ни одна папка `node_modules`/`Cache`/`GPUCache` не попадает в выбранное по умолчанию (проверяется совместно со SPEC-09).
- [ ] При выключенной LLM доля `Unknown` среди находок H-UNK ≤ 40% на эталонной машине (иначе нужно улучшать правила и маркеры).
- [ ] NFR-07-01..03 выполнены на эталонной машине.

## 9. Открытые вопросы

- ~~**Предложение к SPEC-01 §4.8.2:** добавить секцию `heuristics` (§4.9) в схему конфига.~~ **Принято:** секция есть в SPEC-01 §4.8.2, тип — в `sk-core::config`.
- ~~**Предложение к SPEC-06:** зарегистрировать экспортёр `git-bundle` (params: `repo`), который выполняется при бэкапе, требует `git.exe` в PATH, иначе использует gix-реализацию bundle (если появится).~~ **Принято:** SPEC-06 §4.3, строка `git-bundle`; gix-реализация bundle — не планируется.
- **Предложение к SPEC-03 §4.1:** в `summarize` нужен флаг `SummaryLimits::max_entries` и признак `truncated`, а для H-USR — `walk` с колбэком post-order или возможность агрегировать по директориям без хранения всех записей. Нужна ли в `FsScanner` функция `walk_dirs_aggregated`?
- **Предложение к SPEC-02 §4.1:** маркер `UwpPackage` для `{LOCALAPPDATA}\Packages\*` упростил бы §4.2.3.
- Нужно ли H-USR по умолчанию обходить **все** фиксированные диски? Это медленно на больших HDD. Альтернатива: только системный диск + явный выбор дисков в UI (SPEC-11). Предварительно — все Fixed, с возможностью снять галочку.
- Нужны ли в агрегатах общего обхода §4.3.1 маркеры (`CacheLike`, `ConfigLike`, `HasExecutables`) или имена файлов папки, чтобы для кандидатов H-USR срабатывали строки 2, 4, 5 §4.5 и «рядом с `Cargo.toml`/`*.csproj`»? Сейчас сводка строится из агрегатов без маркеров. Связано: H-USR не спускается в мусор по имени (`D:\Temp\Проект`), и пользовательские файлы там видны только как находка-мусор (FR-07-07) — достаточно ли этого?
- Нужна ли находка `FileSet { include: ["*"] }` на собственные файлы корня диска / `{HOME}` с весом ≥ `min_weight` (например `{HOME}\big.pdf`)? Сейчас такие файлы не покрываются.
- Считать ли мусорными для остатка (§4.5, T-07-16) и подпапки, имя которых подходит под regex `CacheLike` (SPEC-03), но не входит в строки §4.5 (`ImageCache`, `crashes`)? Сейчас настройки рядом с такой подпапкой или рядом с россыпью `*.log` без мусорной подпапки остаются в `Cache`.
- Хранить ли для кластеров H-USR список топ-файлов для UI-превью? Предварительно нет, UI запрашивает листинг лениво через IPC (SPEC-11).
