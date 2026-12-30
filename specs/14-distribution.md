# SPEC-14: Дистрибуция, портативная сборка и повышение прав

| Поле | Значение |
|---|---|
| ID | SPEC-14 |
| Статус | in-progress |
| Фаза | P3 |
| Крейт(ы) | `app/src-tauri`, `sk-core::win::elevation`, `xtask` (dist), `.github/workflows/release.yml` |
| Зависит от | SPEC-00, SPEC-01, SPEC-06, SPEC-11, SPEC-12 |
| Используется в | SPEC-10 (экспорты с правами), SPEC-13 (драйверы) |
| Последнее изменение | 2026-12-29 (§4.7: `cargo xtask licenses` вместо `about.hbs`, тексты в `third_party/`, устаревшая страница — T-14-08); 2026-12-29 (§4.1: минимальный размер окна — SPEC-11 T-11-17); 2026-12-29 (NFR-14-01, §4.8, §8, §9: лимит `savekeeper.exe` 30 МБ вместо 25, решение пользователя); 2026-12-29 (§4.8: скорость стадий скана с новым профилем); 2026-12-29 (§4.1: профиль release; §4.8: уточнения размера, способ измерения без `cargo bloat`; §9: размер exe — T-14-16); 2026-12-27 (T-14-16: уменьшить `savekeeper.exe`; T-14-09 зависит от неё); 2026-12-27 (§4.7, §4.8: уточнения `xtask dist`; §9: размер exe — T-14-07); 2026-12-27 (§4.11: уточнения иконки — T-14-14); 2026-12-27 (§4.4: уточнения записи о панике — T-14-15); 2026-12-26 (T-14-15: паника пишется в лог); 2026-12-26 (§4.3–§4.5: уточнения режимов, проверки WebView2, диалогов и лога окна — T-14-03); 2026-12-26 (§4.2: уточнения манифеста, VERSIONINFO и проверки `mt.exe` — T-14-02); 2026-12-26 (§4.1: уточнения окна, папки WebView и CRT — T-14-01); 2026-12-26 (§5: уточнения детекта запуска из zip — T-14-06); 2026-12-26 (FR-14-10, §4.11: иконка, значок окна под масштаб экрана; T-14-14); 2026-12-26 (T-14-03: `logging::init` — SPEC-11 T-11-03); 2026-12-26 (§4.1: версия без поля `version`, фича `custom-protocol` — SPEC-11 T-11-01); 2026-12-25 (§4.6: `repository`; §4.10: кнопка проверки — в «О программе»; T-14-08, T-14-10 — SPEC-11 §4.19); 2026-12-25 (T-14-10: настройка на вкладке «Общие», зависит от T-11-14 — SPEC-11 §4.16); 2026-12-25 (§4.5.3: код выхода хелпера и запрет запуска задачи при гибели вызывающего — T-14-13); 2026-12-25 (§4.6: место `build.rs`, когда он перезапускается, сборка без git, `with_date()`, `AppInfo`, что меняет `xtask bump` — T-14-04); 2026-12-25 (§4.7: место и кодировка `README.txt`, имена `<arch>`, адрес релизов; §4.9: где публикуются хэши — T-14-12); 2026-12-25 (§5, T-14-06: `DataDirWarning`, текст предупреждения — SPEC-11 §4.15); 2026-12-24 (§4.5: проверка вызывающего и папок, выгрузка через админскую папку, `exit_code`, `Cancelled`, формат канала, сторож, лог хелпера, `Timeout`; §5 — T-14-05); 2026-12-24 (§4.5: `helper_main` в `sk-core`, режим `--elevated-helper` также у `savekeeper-cli.exe` — T-14-05); 2026-10-01 (лицензия манифеста, лицензия проекта MIT) |

## 1. Цель

Поставлять SaveKeeper как **один портативный exe** (принцип P5): его можно запустить с
флешки на любой Windows 10 22H2+/11 без установки. Здесь описаны сборка, Windows-манифест
приложения, проверка WebView2, механизм точечного повышения прав для отдельных экспортов,
версионирование, релизный pipeline, лицензии третьих сторон, подпись кода и уведомления
об обновлениях.

## 2. Область

### 2.1 Входит
- Конфигурация Tauri для сборки без инсталлятора.
- Windows application manifest (`longPathAware`, `asInvoker`, DPI, `supportedOS`).
- Проверка WebView2 до создания окна.
- Elevation-хелпер: тот же exe в режиме `--elevated-helper`.
- Версионирование (semver + git hash), `app_info`.
- Релизы GitHub Actions: x86_64 и aarch64, zip с exe и лицензиями.
- Лицензии третьих сторон (`cargo-about`, npm), атрибуция манифеста Ludusavi.
- Подпись кода (опционально), SmartScreen.
- Размер exe, проверка обновлений (опционально, только уведомление).

### 2.2 Не входит
- MSI/NSIS-инсталлятор, автообновление с заменой exe, Microsoft Store, winget-пакет самого SaveKeeper (бэклог).
- CLI-дистрибуция: `savekeeper-cli.exe` кладётся в релизный zip как дополнительный файл, отдельной упаковки нет.

## 3. Требования

### 3.1 Функциональные
- **FR-14-01** — Релизный артефакт: `SaveKeeper-<version>-windows-<arch>.zip`, внутри `savekeeper.exe`, `savekeeper-cli.exe`, `LICENSE`, `THIRD_PARTY_LICENSES.html`, `README.txt`. Установка не требуется, при первом запуске рядом создаются конфиг и `savekeeper-data/` (SPEC-01 §4.8).
- **FR-14-02** — Exe запускается с `asInvoker` (без UAC при старте).
- **FR-14-03** — Если WebView2 Runtime не найден, до создания окна показывается нативный `MessageBoxW` (ru/en по языку ОС) с объяснением и ссылкой (текстом + кнопка «Открыть страницу загрузки» через `ShellExecuteW`) на Evergreen Bootstrapper: `https://go.microsoft.com/fwlink/p/?LinkId=2124703`. Также предлагается использовать `savekeeper-cli.exe`.
- **FR-14-04** — Операции, требующие прав администратора (экспорт драйверов SPEC-06, восстановление драйверов SPEC-13), выполняются **только** через elevation-хелпер (§4.5) по одной задаче на запрос UAC. Основной процесс остаётся непривилегированным.
- **FR-14-05** — Хелпер выполняет только задачи из закрытого whitelist (§4.5.3) с валидированными параметрами. Любая другая задача отклоняется.
- **FR-14-06** — Версия: `CARGO_PKG_VERSION` + короткий git hash + дата сборки, видна в «О программе», `--version` CLI, `manifest.json` (`app_version`, SPEC-10), логах, `VERSIONINFO`-ресурсе exe (свойства файла в Проводнике).
- **FR-14-07** — Проверка обновлений (опционально, **выключена** по умолчанию, `config.updates.check = false`): раз в 7 дней GET `https://api.github.com/repos/<owner>/savekeeper/releases/latest`, сравнение semver, баннер «Доступна версия X» со ссылкой. Без скачивания и замены exe.
- **FR-14-08** — В «О программе» и `THIRD_PARTY_LICENSES.html` указана атрибуция манифеста Ludusavi (mtkennerly/ludusavi-manifest, лицензия MIT; данные PCGamingWiki — CC BY-NC-SA 3.0, см. §9) и всех зависимостей.
- **FR-14-09** — Релизная сборка не содержит фич `e2e`, `replay`, devtools (проверка в release job).
- **FR-14-10** — У `savekeeper.exe` и `savekeeper-cli.exe` одна иконка: жёлудь (§4.11). В заголовке окна и на панели задач Windows получает слой, нарисованный для текущего масштаба экрана, а не сжатый большой.

### 3.2 Нефункциональные
- **NFR-14-01** — Размер `savekeeper.exe` ≤ 30 МБ (x86_64, с встроенным фронтом и правилами, без встроенного манифеста Ludusavi, §4.8).
- **NFR-14-02** — Холодный запуск с USB 2.0 флешки ≤ 4 с до окна.
- **NFR-14-03** — Воспроизводимость: сборка из тега в CI с `--locked`, фиксированный toolchain (`rust-toolchain.toml`), pnpm lockfile.
- **NFR-14-04** — Зависимость от VC++ Redistributable отсутствует: статическая CRT (`-C target-feature=+crt-static` для `*-windows-msvc`).

## 4. Дизайн

### 4.1 Конфигурация сборки Tauri

`app/src-tauri/tauri.conf.json` (фрагмент):
```jsonc
{
  "productName": "SaveKeeper",
  "identifier": "org.savekeeper.app",
  "build": { "frontendDist": "../dist", "beforeBuildCommand": "pnpm build" },
  "bundle": { "active": false },                        // без инсталлятора — используем target/release/savekeeper.exe
  "app": {
    "windows": [{ "title": "SaveKeeper", "width": 1200, "height": 780, "minWidth": 940, "minHeight": 450 }],
    "security": { "csp": "<см. SPEC-11 §4.8>" },
    "withGlobalTauri": false
  }
}
```
- Уточнения (T-11-01): поле `version` не задаётся — Tauri принимает в нём только SemVer или путь к `package.json`, а без него берёт версию крейта, то есть версию workspace. Без фичи `tauri/custom-protocol` собранный exe открывает адрес dev-сервера, а не встроенный фронтенд, поэтому релиз собирается с фичей `custom-protocol` крейта `savekeeper-app` (= `tauri/custom-protocol`), её добавляет T-14-07.
- Сборка: `cargo xtask dist --target x86_64-pc-windows-msvc` = `pnpm -C app build` → `cargo build -p savekeeper-app -p sk-cli --release --locked --features savekeeper-app/custom-protocol --target <t>` → упаковка zip (§4.7).
- Профиль release (`Cargo.toml`): `lto = "fat"`, `codegen-units = 1`, `opt-level = "s"` (для крейтов, где важна скорость, — `opt-level = 3`, список и причина — §4.8), `strip = "symbols"`, `panic = "abort"` **не** используем (нужен `catch_unwind` для изоляции коллекторов, SPEC-01 §5).
- `.cargo/config.toml`: `[target.'cfg(all(windows, target_env = "msvc"))'] rustflags = ["-C", "target-feature=+crt-static"]`.
- WebView2 data folder (кэш WebView) по умолчанию лежит в `%LOCALAPPDATA%\org.savekeeper.app\EBWebView`. Для портативности переопределяется в `savekeeper-data/webview/` через `WebviewWindowBuilder::data_directory` (если папка exe записываема, иначе дефолт).

Уточнения (T-14-01):
- `data_directory` нельзя задать абсолютным путём в `tauri.conf.json`, поэтому у окна стоит `"create": false`, а создаёт его `window::prepare` (в `setup`) по этому же описанию.
- «Папка exe записываема» — это `DataDir::portable`: отдельной проверки нет. Запуск из zip, папка только для чтения и отсутствие папки данных дают дефолт `%LOCALAPPDATA%\org.savekeeper.app`. Дефолт берётся и тогда, когда `savekeeper-data/webview/` не удалось создать (`warn` в лог): из-за кэша программа не должна остаться без окна.
- `tauri-build` по умолчанию (`build.windows.staticVCRuntime = true`) сам компонует `savekeeper.exe` со статическим VC runtime и динамическим UCRT (`api-ms-win-crt-*.dll`). UCRT — часть Windows 10/11, поэтому NFR-14-04 выполняется; умолчание не меняется. В `savekeeper-cli.exe` статическая вся CRT.
- Переменная `RUSTFLAGS` заменяет `rustflags` из `.cargo/config.toml` целиком, поэтому в CI и релизе её не задавать. Что флаг действует, проверяет тест `the_crt_is_static`.

### 4.2 Windows application manifest

`app/src-tauri/windows/savekeeper.exe.manifest`, встраивается через `tauri-build` (`WindowsAttributes::app_manifest`) или `embed-resource`. Тот же манифест (без DPI-секции) используется для `savekeeper-cli.exe`.
```xml
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="SaveKeeper" version="0.1.0.0"/>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application> <!-- Windows 10/11 -->
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
      <activeCodePage xmlns="http://schemas.microsoft.com/SMI/2019/WindowsSettings">UTF-8</activeCodePage>
    </windowsSettings>
  </application>
  <dependency><dependentAssembly>
    <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
  </dependentAssembly></dependency>
</assembly>
```
- `longPathAware` работает, только если в системе включён `LongPathsEnabled`. Поэтому код всё равно использует `\\?\` (SPEC-02 §5). Манифест здесь — страховка для сторонних API.
- `VERSIONINFO` (FileVersion, ProductVersion, CompanyName, FileDescription, LegalCopyright) генерируется `tauri-build`/`winres` из версии workspace.

Уточнения (T-14-02):
- Файл манифеста один. Вместо номера в нём стоит `@VERSION@`: build-скрипты обоих exe подставляют `MAJOR.MINOR.PATCH.0` из версии workspace, поэтому `xtask bump` его не меняет (у пререлиза номер его релиза). Скрипт `savekeeper-cli.exe` убирает строку `dpiAwareness`. Общий код скриптов — `app/src-tauri/windows/resources.rs`; ресурсы CLI собирает `tauri-winres` — крейт, на котором построен `tauri-build`.
- Числовые `FILEVERSION`/`PRODUCTVERSION` — те же четыре числа. Тексты `FileVersion` и `ProductVersion` — как `version::with_date()`: `0.1.0+g1a2b3c4d (2026-12-26)`, так в свойствах файла видны хэш и дата (FR-14-06). Скрипты перезапускаются при смене коммита; в инкрементальной сборке `.dirty` и дата могут отличаться от `--version` (§4.6).
- `CompanyName` — `Max Lyubchenko`, `LegalCopyright` — как в `LICENSE`, `ProductName` — `SaveKeeper`, `FileDescription` — `SaveKeeper` и `SaveKeeper command line`, `OriginalFilename` — имя exe. Для окна издатель и copyright заданы в `bundle` файла `tauri.conf.json`.
- `activeCodePage` меняет и `GetACP()`, и `GetOEMCP()` нашего процесса, но не консольных программ, которые он запускает. Их вывод декодируется по системной OEM-кодировке из реестра (SPEC-06 §4.6).
- Проверка `mt.exe` — тесты `exe_resources` крейтов `savekeeper-app` и `sk-cli`: извлекают манифест собранного exe, проверяют его (`-validate_manifest`) и поля VERSIONINFO. Их запускает `cargo test` в CI на Windows и локально; отдельного шага в `ci.yml` нет. `mt.exe` берётся из новейшего установленного Windows SDK, без него тест падает, а не пропускается. Release job (§6) повторяет проверку на релизных exe.

### 4.3 Проверка WebView2
- В `main()` до `tauri::Builder`: `webview2_com::Microsoft::Web::WebView2::Win32::GetAvailableCoreWebView2BrowserVersionString(None)`. Ошибка или пустая строка — WebView2 нет (FR-14-03).
- Дополнительно проверяется минимальная версия (≥ 110). Если старее, предупреждение в MessageBox с продолжением запуска.
- Аргументы командной строки обрабатываются **до** проверки WebView2: `--elevated-helper` (§4.5) и `--version` не требуют WebView.

### 4.4 Точка входа

```rust
// app/src-tauri/src/main.rs
fn main() -> ExitCode {
    let args = Args::parse_lenient();                 // не падает на неизвестных аргументах WebView2
    match args.mode {
        Mode::Version => { println!("{}", version::full()); ExitCode::SUCCESS }
        Mode::ElevatedHelper { task_file, pipe } => elevation::helper_main(task_file, pipe), // без окна
        Mode::Gui => {
            // до проверки: папка данных, язык Windows, logging::init (уточнения T-14-03)
            match webview2::ensure_available() {          // ничего не показывает
                Ok(Webview::Current) => {}
                Ok(Webview::Old { version }) => webview2::show_old_dialog(&version, lang),
                Err(_) => { webview2::show_missing_dialog(lang); return ExitCode::from(1); }
            }
            app::run()                                    // возвращает код: App::run_return
        }
    }
}
```
В release `#![windows_subsystem = "windows"]` (нет консоли). Хелпер ничего не пишет в консоль, только в свой лог и в канал.

Уточнения (T-14-03) к §4.3 и §4.4:
- Версию WebView2 даёт `tauri::webview_version()`: внутри та же `GetAvailableCoreWebView2BrowserVersionString(None)`, но без `unsafe` в `app/`. Версия, которая не начинается с числа, считается подходящей. На других ОС проверки нет.
- Диалоги — `sk_core::win::dialog` (`message`, `question`, `open_page`). У `MessageBoxW` не бывает кнопок со своим текстом, поэтому вместо кнопки «Открыть страницу загрузки» текст кончается вопросом «Открыть страницу загрузки?» с кнопками «Да» и «Нет». `TaskDialogIndirect` не используется: без манифеста с Common-Controls 6 exe с ним (например, тестовый) не запускается. Страницу открывает `ShellExecuteExW` с `SEE_MASK_NOASYNC`: программа сразу завершается, а `ShellExecuteW` этого не допускает. `open_page` принимает только `https://`.
- Старая версия (< 110) — диалог с кнопкой «ОК» и адресом в тексте, затем запуск продолжается. Русский текст — для языка Windows `ru`, для остальных английский. Оба диалога называют `savekeeper-cli.exe`.
- `--elevated-helper` в любом месте командной строки окна (в том числе `--elevated-helper=…`) — всегда режим хелпера. Всё, кроме точной формы, которую пишет брокер, — отказ с кодом 3 без окна, в том числе лишние аргументы WebView2: процесс может иметь права администратора. Разбор общий для обоих exe — `HelperRequest` (§4.5). `--version` тоже ищется среди всех аргументов, но хелпер важнее. Остальные аргументы игнорируются.
- `--version` пишет `version::full()` в stdout. У релизного `savekeeper.exe` нет консоли, поэтому вывод виден только при перенаправлении (`savekeeper.exe --version | more`, проверка в release job), а в самой консоли ничего не появится: к чужой консоли программа не подключается. Для людей — `savekeeper-cli.exe --version`, свойства файла и «О программе».
- Лог окна открывается до проверки WebView2, поэтому её результат в нём есть. Папка данных ищется один раз за запуск: лог, `AppState` и `app_info` берут один ответ. Для обезличивания лога и языка диалогов служит `Environment::detect_user()` (SPEC-02 §3.3): полный `detect()` опрашивает диски, а уснувший диск отвечает через несколько секунд (NFR-01-01). Нет папки данных, неверный `SK_LOG` или другая ошибка лога — программа работает без лога.
- `App::run` завершает процесс сам, и последние строки лога теряются, поэтому используется `App::run_return`. Ошибка запуска или создания окна пишется в лог, код выхода не 0.

Уточнения (T-14-15):
- Обработчик паники ставит `sk_core::logging::log_panics(logs_dir, env)`. Окно вызывает его сразу после успешного `logging::init`; без лога обработчика нет. Хелпер и CLI его не вызывают.
- Запись идёт мимо `tracing`: обработчик сам дописывает строку в тот же файл `savekeeper.YYYY-MM-DD.log` (дата в UTC). Писатель лога работает в отдельном потоке и может не успеть до завершения процесса, а паника может случиться внутри самого `tracing`, где вторая паника завершила бы программу аварийно. Поэтому `SK_LOG` на запись о панике не влияет.
- Формат: `<время UTC> ERROR panic: <текст> location=<файл>:<строка> thread=<имя>`, всегда одна строка: переводы строк и другие управляющие символы в тексте заменяются пробелами. Нет текста — `<no text>`, у потока нет имени — `<unnamed>`.
- Обезличивается вся строка: текст, место и имя потока. Кроме обычных путей заменяются и пути с удвоенными `\`: так их печатает `{:?}`, например в тексте `unwrap()`.

### 4.5 Elevation-хелпер

#### 4.5.1 Протокол
```mermaid
sequenceDiagram
  participant M as savekeeper.exe (обычные права)
  participant U as UAC
  participant H as savekeeper.exe --elevated-helper (админ)
  M->>M: создать task.json в savekeeper-data/elevation/<uuid>.json (ACL: только текущий пользователь)
  M->>M: создать именованный канал \\.\pipe\savekeeper-<uuid> (ACL: текущий пользователь SID + Administrators)
  M->>U: ShellExecuteExW(verb="runas", file=current_exe, params="--elevated-helper <task.json> --pipe <name>", SEE_MASK_NOCLOSEPROCESS)
  U-->>M: отказ → ERROR_CANCELLED → ElevationError::Denied
  U->>H: запуск
  H->>H: прочитать и валидировать task.json (§4.5.3), проверить nonce
  H->>M: pipe: {"type":"progress",...}* 
  H->>M: pipe: {"type":"result","ok":true,"files":[...]} 
  H-->>M: exit code 0..3 (уточнения T-14-05)
  M->>M: удалить task.json, проверить результат
```

#### 4.5.2 Формат задачи
```jsonc
{
  "schema_version": 1,
  "nonce": "b64-32-bytes",                 // случайный, повторяется хелпером в первом сообщении канала
  "created_at": "2026-09-28T14:31:00Z",    // хелпер отклоняет задачи старше 120 с
  "parent_pid": 4312,                      // хелпер проверяет, что родитель жив и это тот же exe (путь образа совпадает)
  "task": "export_drivers",
  "params": { "out_dir": "E:\\Backups\\SaveKeeper-...partial\\system\\drivers" }
}
```

#### 4.5.3 Whitelist задач
| `task` | Параметры и валидация | Действие | Спека |
|---|---|---|---|
| `export_drivers` | `out_dir`: абсолютный путь, существует, это папка, пустая, внутри папки `*.partial` или data-dir, без `..`; вызывающий сам может в неё писать | `pnputil /export-driver * "<staging>"`, затем копирование в `out_dir` с правами вызывающего (см. ниже) | SPEC-06 |
| `restore_drivers` | `dir`: абсолютный путь, `<бэкап>\system\drivers`, где в `<бэкап>` есть `manifest.json`, либо внутри data-dir; содержит `*.inf` (в том числе в подпапках) | `pnputil /add-driver "<dir>\*.inf" /subdirs /install` | SPEC-13 |
| `export_system_info` *(резерв)* | — | зарезервировано для экспортов SPEC-06 с `requires_elevation`, добавляется правкой этой таблицы | SPEC-06 |

- Каждый новый тип задачи добавляется **только** правкой этой таблицы и `enum ElevatedTask`. Произвольных команд, строк командной строки и путей к exe из задачи нет.
- Команды запускаются с абсолютными путями `{WINDIR}\System32\pnputil.exe` (не через PATH), с `CREATE_NO_WINDOW`, в job object (убивается при закрытии канала/отмене).
- Отмена: основной процесс пишет в канал `{"type":"cancel"}` или закрывает канал. Хелпер завершает дочерний процесс и выходит с кодом 2.

Уточнения (T-14-05):
- **Вызывающий** — процесс, который обслуживает канал (`GetNamedPipeServerProcessId`). Он должен совпасть с `parent_pid`, быть жив и иметь тот же образ exe. Data-dir вычисляется из пути exe и профиля вызывающего, а не берётся из файла задачи.
- **Пути:** ссылки, junction, UNC, сетевые диски, `\\?\` и `subst` запрещены; реальный путь открытого дескриптора равен заданному. Файл задачи, целевая папка и лог открываются под токеном вызывающего. Экспорт на сетевой диск идёт через data-dir (SPEC-10 T-10-09).
- **Выгрузка драйверов:** `pnputil` с правами администратора никогда не пишет в папку, доступную пользователю на запись, иначе подмена подпапки ссылкой даёт запись в произвольное место. `<staging>` = `<WINDIR>\Temp\savekeeper-<uuid>` (`GetSystemWindowsDirectoryW`), создаётся сразу с ACL «только Administrators и SYSTEM», без наследования; существующая папка → отказ. После `pnputil` файлы копируются в `out_dir` под токеном вызывающего, по ссылкам не следуя и не перезаписывая существующее. `<staging>` удаляется хелпером при успехе, ошибке и отмене; если удалить не удалось — запись в лог.
- **`restore_drivers`:** содержимое папки может менять пользователь; защита — проверка подписи драйверов самой Windows. Таймаут 30 мин. Успешные коды `pnputil`: 0, 259, 1641, 3010.
- **Канал:** один JSON-объект на строку; первое сообщение хелпера — `{"type":"hello","nonce":"…"}`; `progress` содержит `message`, `result` — `exit_code`. `--pipe` принимает имя без `\\.\pipe\`, его uuid совпадает с uuid файла задачи.
- **Сторож:** сразу после подключения к каналу хелпер запускает отдельный поток ОС, не зависящий от runtime. Он ждёт завершения вызывающего и общего срока, а во время задачи — ещё и отмены. Если после короткой отсрочки на обычную очистку процесс не вышел (например, открытие файла заблокировано чужим oplock или зависшим диском), сторож завершает дерево `pnputil`, пытается удалить `<staging>` и завершает процесс с кодом 2. Сам сторож не делает вызовов, которые могут зависнуть, без срока. Сроки: отсрочка 15 с, подготовка 60 с, задача — её собственный максимум + 60 с, удаление `<staging>` — до 10 с. Код 2 без результата и без отмены со стороны основного процесса → `ElevationError::Timeout`. `AlreadyElevatedBroker` работает без сторожа (он не должен завершать основной процесс): зависший поток бросается через 15 с после отмены или по сроку.
- Если срок подготовки уже истёк, задача не запускается: сторож не должен оборвать начатую установку драйвера.
- **Runtime вызывающего:** зависший `spawn_blocking` не даёт обычному завершению Tokio runtime закончиться, поэтому код, который вызывает брокеры (sk-cli, sk-engine, GUI), завершает runtime через `shutdown_background()`.
- **Лог хелпера** открывается под токеном вызывающего с `SECURITY_IDENTIFICATION`; до первой записи проверяется, что это обычный файл и его реальный путь равен заданному.
- **Коды выхода хелпера:** 0 — успех, 1 — ошибка, 2 — отменено, 3 — отказ (задача не прошла проверку).
- **Гибель вызывающего до запуска задачи (T-14-13)** — код 2, а не отказ: процесс, обслуживающий канал, уже завершился при его открытии или проверке либо завершился во время подготовки. Непосредственно перед запуском хелпер ещё раз проверяет сигнал остановки и что вызывающий жив; иначе задача не запускается. Если канала нет совсем, хелпер не знает, был ли вызывающий, и выходит с кодом 3 без записи в лог. До T-14-13 хелпер в первом случае выходил с кодом 3, а при гибели вызывающего во время чтения файла задачи всё же запускал её. Сбой теста `stuck_task_file_does_not_keep_the_helper` был ошибкой самого теста: очистка параллельного теста читала все файлы задач и прерывала чужой oplock, поэтому вызывающего завершали раньше, чем хелпер подключался к каналу (код 3, «нет канала»). Теперь тест ждёт в логе хелпера строку `the caller is checked` и удаляет только свой файл.

```rust
// sk-core::win::elevation
pub enum ElevatedTask { ExportDrivers { out_dir: PathBuf }, RestoreDrivers { dir: PathBuf } }

#[async_trait]
pub trait ElevationBroker: Send + Sync {
    async fn run(&self, task: ElevatedTask, events: EventSink, cancel: CancellationToken) -> Result<ElevatedOutcome, ElevationError>;
}
pub enum ElevationError { Denied, Cancelled, HelperFailed { code: i32, message: String }, Timeout, Protocol(String), Unsupported }
pub struct ElevatedOutcome { pub exit_code: i32, pub stdout_tail: String, pub files: Vec<PathBuf> } // exit_code — код pnputil: `drivers_export_exit_code` (SPEC-06), 3010 → `reboot_required` (SPEC-13)

pub struct ShellRunasBroker { /* data_dir */ }       // реализация §4.5.1
pub struct AlreadyElevatedBroker;                     // если основной процесс уже с правами — выполняет задачу напрямую тем же кодом
```
- `helper_main` — в `sk-core::win::elevation`. Её вызывают оба exe: `savekeeper.exe` (§4.4, подключается в T-14-03) и `savekeeper-cli.exe` через скрытый, не показанный в `--help` режим `--elevated-helper <task.json> --pipe <name>`. `ShellRunasBroker` запускает `current_exe`, поэтому CLI-бэкап работает без GUI. Проверки §4.5.2–§4.5.3 одинаковы.
- Командную строку хелпера разбирает `HelperRequest::parse(args) -> Option<HelperRequest>` (`Run { task_file, pipe }` или `Malformed`), `run()` вызывает `helper_main` или возвращает код 3 (T-14-03).
- `sk-backup` (SPEC-10 T-10-09) и `sk-restore` (SPEC-13 T-13-07) получают `&dyn ElevationBroker`. В тестах — `MockBroker`.
- Если основной процесс уже запущен от администратора (`Environment.is_elevated`), используется `AlreadyElevatedBroker` без повторного UAC.

### 4.6 Версионирование
- SemVer в `[workspace.package] version` корневого `Cargo.toml`, единая для всех крейтов и `app/package.json` (синхронизирует `cargo xtask bump <version>`). `bump` меняет версию в корневом `Cargo.toml`, `Cargo.lock` (крейты workspace) и `app/package.json` (если он есть). Версия — строгий SemVer без `v` и без build-метаданных. `CHANGELOG.md` команда не трогает.
- `build.rs` в `sk-core` (модуль `sk_core::version`) выставляет `SK_GIT_HASH` (`git rev-parse --short=8 HEAD`, `unknown` без git), `SK_BUILD_DATE` (UTC, `YYYY-MM-DD`), `SK_DIRTY` (изменены отслеживаемые файлы).
- Скрипт перезапускается при смене коммита `HEAD` (в т.ч. в связанном worktree) и исходников `sk-core`, а не при каждой сборке. Поэтому в инкрементальной сборке дата и `SK_DIRTY` относятся к последнему запуску скрипта; релиз собирается с нуля, там они точные.
- Без git, без коммитов или если корень исходников не является корнем репозитория: `SK_GIT_HASH = unknown`, `version::full()` = `0.1.0+unknown`.
- `version::full()` = `0.1.0+g1a2b3c4d` (+ `.dirty`) — формат для `app_version` (SPEC-10 §4.4).
- `version::with_date()` = `0.1.0+g1a2b3c4d (2026-12-25)` — для `--version` и строки лога о запуске. `-V` и `app_version` — `version::full()`.
- `version::AppInfo { version, git_hash, build_date, data_dir, portable }` (`version` = `version::full()`) — часть ответа команды `app_info` (SPEC-11 §4.1); саму команду Tauri добавляет T-11-01.
- `repository` в `[workspace.package]` — адрес страницы проекта, из него строятся ссылки «О программе» (SPEC-11 §4.19). До публикации репозитория поле пустое.
- Теги: `v0.1.0`. Пререлизы: `v0.2.0-beta.1` (GitHub prerelease).
- `CHANGELOG.md` по Keep a Changelog. Раздел для версии обязателен перед тегом (проверка в release job).

### 4.7 Релизный pipeline

`.github/workflows/release.yml` (триггер: push тега `v*`):
```yaml
jobs:
  verify:        # windows-latest: полный ci.yml (reusable workflow) + проверка CHANGELOG + версия тега == версия Cargo.toml
  build:
    needs: verify
    strategy: { matrix: { target: [x86_64-pc-windows-msvc, aarch64-pc-windows-msvc] } }
    runs-on: windows-latest
    steps:
      - rustup target add ${{ matrix.target }}
      - pnpm -C app install --frozen-lockfile
      - cargo xtask dist --target ${{ matrix.target }}   # сборка + проверка отсутствия фич e2e/replay (cargo tree -e features)
      - cargo fetch --locked
      - cargo xtask licenses   # dist/THIRD_PARTY_LICENSES.html; нужен cargo-about 0.9.3
      - (опц.) подпись exe (§4.9)
      - сжать в SaveKeeper-${{ version }}-windows-${{ arch }}.zip, посчитать SHA256
      - smoke: запустить savekeeper-cli.exe --version и savekeeper-cli.exe env (только x86_64)
      - upload-artifact
  publish:
    needs: build
    steps: [download-artifacts, "gh release create $TAG --draft --notes-file <секция CHANGELOG> *.zip SHA256SUMS.txt"]
```
- Релиз создаётся как **draft**. Публикация вручную после ручного smoke на VM (чек-лист SPEC-12 §4.10, пп. 2 и 5).
- aarch64 собирается кросс-компиляцией на x86_64-раннере. Smoke только на x86_64, для ARM — ручная проверка при наличии устройства.
- `SHA256SUMS.txt` публикуется рядом, хэши дублируются в описании релиза.
- Исходник `README.txt` — `xtask/templates/README.txt` (сначала ru, затем en; UTF-8 с BOM, CRLF — закреплено в `.gitattributes`). `xtask dist` копирует его в zip без изменений.
- `<arch>` в имени zip — `x86_64` или `aarch64`. Страница релизов: `https://github.com/leagermaxl/savekeeper/releases`.

Уточнения (T-14-07):
- `xtask dist` состоит из двух шагов, потому что между ними создаются лицензии и подписываются exe. `cargo xtask dist --target <t>` проверяет фичи, собирает, кладёт оба exe в `dist/SaveKeeper-<version>-windows-<arch>/` и проверяет размер. `cargo xtask dist --target <t> --pack` упаковывает их, `LICENSE`, `README.txt` и `dist/THIRD_PARTY_LICENSES.html` в `dist/SaveKeeper-<version>-windows-<arch>.zip`. Порядок в release job: `dist` → `licenses` → подпись → `dist --pack` → SHA256.
- Если файла нет или он пуст, `--pack` завершается ошибкой и zip не создаёт. `--pack --incomplete` делает zip только для проверки: он всегда называется `…-incomplete.zip`, публиковать его нельзя. В нём может не быть `THIRD_PARTY_LICENSES.html`, а программы могут быть собраны из изменённых файлов или без git. Остальные проверки остаются.
- `--pack` принимает только программы из успешной сборки текущего коммита. В начале шага сборки, до проверок, в файл `dist/SaveKeeper-<version>-windows-<arch>.build` пишется `unfinished`, а после копирования и проверки размера — полный хэш `HEAD`, взятый в начале. Если `HEAD` за время сборки сменился, сборка завершается ошибкой. Если отметки нет, сборка не закончена или хэш другой, `--pack` завершается ошибкой, в том числе с `--incomplete`. Хэшей exe в отметке нет: подпись их меняет.
- Собирать без git или с изменёнными отслеживаемыми файлами можно, но это не релиз: в отметке стоит `no-git` или `<хэш> modified`, и `--pack` требует `--incomplete`. То же, если файлы изменены к моменту упаковки. Неотслеживаемые файлы не учитываются.
- В zip попадают только перечисленные файлы, а не всё содержимое папки: в ней могут лежать данные запущенной оттуда программы. `dist` ничего не удаляет, только заменяет свои файлы.
- Фичи проверяет `cargo tree` с теми же пакетами и фичами, что и сборка, до её начала: `e2e`, `replay`, `devtools` запрещены у любого крейта, `tauri/custom-protocol` обязательна.
- Если задана `RUSTFLAGS` или `CARGO_ENCODED_RUSTFLAGS` (даже пустая), шаг сборки завершается ошибкой (§4.1).

Уточнения (T-14-08):
- `cargo xtask licenses` собирает страницу без сети. Крейты — `cargo tree` для обеих платформ без build- и proc-macro-зависимостей, тексты — `cargo about --frozen --format json` (`about.toml`, список лицензий тот же, что в `deny.toml`). npm — `dependencies` из `app/node_modules` по `pnpm-lock.yaml`, плюс `tailwindcss` и `vite`, чей код попадает в сборку. `about.hbs` не нужен: HTML строит `xtask`.
- Нет текста или лицензия не из списка → ошибка, файл остаётся пустым. Крейты, в пакете которых нет текста, перечислены в `WITHOUT_TEXT`, на странице у них пометка. `0BSD` разрешена только для `tslib`.
- Тексты, которых нет ни в одном пакете, лежат в репозитории: `third_party/webview2/LICENSE.txt` (загрузчик WebView2 внутри `savekeeper.exe`), `third_party/ludusavi/LICENSE`, по желанию `third_party/licenses/<крейт>/LICENSE`. Без первых двух страница не создаётся.
- В странице записан хэш `Cargo.lock`, всех `Cargo.toml` workspace, `app/package.json`, `app/pnpm-lock.yaml`, `about.toml` и этих текстов (переводы строк приводятся к LF). `--pack` не принимает устаревшую страницу и страницу без блока Ludusavi/PCGamingWiki, в том числе с `--incomplete`.
- `WebView2LoaderStatic.lib` в `webview2-com-sys` 0.39.1 совпадает с файлом пакета `Microsoft.Web.WebView2` 1.0.3800.47 байт в байт (2026-12-30). `NOTICE.txt` того же пакета не показываем: он называет Antlr3 и StringTemplate4, их имён в загрузчике нет.
- Стандартный текст с пометкой остался у `cookie-factory`: файла лицензии нет ни в пакете, ни в его репозитории на этом коммите.
- Готовый нативный код (`.lib`, `.a`, `.obj`, `.o`, `.dll`, `.exe`, `.so`, `.dylib`) в пакетах крейтов — ошибка, пока он не внесён в проверенный список.

### 4.8 Размер exe и встроенные ресурсы
- Встраиваются: фронтенд (Tauri assets), `rules/` (SPEC-04, `include_dir!`), шаблоны отчёта (SPEC-10), i18n.
- **Не** встраивается: полный манифест Ludusavi (~20+ МБ YAML). Он скачивается при первом запуске в кэш (SPEC-05). Для офлайн-запуска в релизный zip **опционально** кладётся `savekeeper-data/cache/ludusavi-manifest.yaml` на дату сборки (решение SPEC-05; здесь — только механизм: `xtask dist --bundle-manifest`).
- Контроль размера: release job падает, если `savekeeper.exe` > 30 МБ (NFR-14-01), и печатает `cargo bloat --release --crates -n 20`.

Уточнения (T-14-07):
- 30 МБ = 30 × 1024 × 1024 байт. Размер проверяется после сборки и ещё раз в `--pack` (подпись его увеличивает). Слишком большой exe остаётся в папке `dist/…`, но в zip не попадает. `cargo bloat` запускает release job, `xtask dist` только подсказывает команду.
- `--bundle-manifest` указывается вместе с `--pack` и кладёт снапшот из `third_party/ludusavi/manifest.yaml` без скачивания. Время файла в zip — дата снапшота (`manifest.date`), поэтому при первом запуске с сетью программа ищет обновление.
- Снапшот манифеста встраивается в exe сжатым (SPEC-05 FR-05-11, около 1,8 МБ); слова «**не** встраивается» выше относятся к полному YAML.
- Первая сборка (2026-12-27, x86_64): `savekeeper.exe` — 30 518 272 байт (29,1 МБ), лимит NFR-14-01 превышен и без снапшота. Лимит не менялся, решение — §9.

Уточнения (T-14-16):
- Размер по крейтам измерен без `cargo bloat` (он не установлен): файл карты компоновщика. Переменная окружения `LINK=-MAP` передаёт `link.exe` ключ `/MAP`, не меняя флагов rustc, поэтому зависимости не пересобираются; карта — `target/<t>/release/deps/savekeeper.map`. Размер символа — расстояние до следующего, крейт берётся из имени символа (обобщённый код std отнесён к крейту, для типов которого он создан).
- Что занимает место до изменения (в этом пункте 1 МБ — миллион байт; 34 051 072 байта; с первой сборки exe вырос на 3,5 МБ): код — 24,5 МБ, данные `.rdata` — 8,5 МБ, из них таблицы раскрутки стека — 3,8 МБ, снапшот Ludusavi — 1,84 МБ, скрипт фронтенда — 0,21 МБ. Крупнейшие в коде: tauri — 2,3 МБ, tokio — 2,3 МБ, `savekeeper` — 1,9 МБ, `sk-core` — 1,4 МБ, serde — 1,1 МБ. Одного крупного виновника нет, поэтому уменьшать нужно весь код. В списках фич и повторных версий (`cargo tree -e features`, `-d`) заметного выигрыша не видно; отдельными сборками это не проверялось, зависимости и фичи не менялись.
- Профиль: `opt-level = "s"` для всех крейтов и `3` для хэширования, сжатия, шифрования, обхода папок, масок и регулярных выражений (`[profile.release.package.*]` в `Cargo.toml`). `lto`, `codegen-units`, `strip` и `panic` прежние.
- Варианты (2026-12-29, x86_64; изменение относительно прежнего профиля):

| Вариант | `savekeeper.exe`, байт | Обход папок | Сжатие в zip | Zip с шифрованием | Первый разбор базы игр |
|---|---|---|---|---|---|
| `3` для всех (было) | 34 051 072 | 0,83 с | 3,4 с | 4,5 с | 0,36 с |
| `2` для всех | 32 442 880 | +6 % | +1 % | +1 % | 0 % |
| `"s"` для всех | 24 887 296 | +7 % | +10 % | +26 % | +26 % |
| `"s"`, скоростные — `3` | 25 375 232 | +7…10 % | 0…+7 % | +9…11 % | +12…25 % |
| то же, ещё `sk-core`, `sk-backup`, `granit-parser` — `3`; окно, сеть, gix и сами программы — `"z"` | 24 988 160 | +2…3 % | +17 % | +20 % | +21…31 % |
| то же, но gix и сами программы — `"s"` | 26 468 864 (больше лимита) | +5 % | +2 % | +12 % | +22 % |
| **выбран:** `"s"`, скоростные и мелкие крейты шифрования — `3` | **25 377 792** | +6 % | +5 % | +9 % | +20 % |

- Как измерена скорость: `savekeeper-cli` тех же сборок на одной фикстуре (100 000 пустых файлов для обхода, `debug summarize`; 159 МБ для бэкапа с проверкой; база игр — `env` с пустым индексом), медианы 3–15 запусков, варианты чередуются. Для обхода и базы игр — время по часам, для сжатия и шифрования — процессорное: время по часам там зависит от диска. По часам выбранный вариант медленнее на 1 % (zip) и 5 % (zip с шифрованием). Хэширование при копировании в папку отдельно не различить: 0,2 с процессорного времени на 96 МБ, разница меньше разброса (измерено на варианте «`"s"`, скоростные — `3`»; уровень `blake3` у выбранного тот же). Сжатие и шифрование для `2`, `"s"` для всех и `"z"` измерены тремя запусками, пока на компьютере шли другие сборки, поэтому эти числа грубее. База игр разбирается один раз после её обновления, дальше читается индекс: это +0,07 с. Процессорного времени разбор берёт на 33 % больше (4,3 с вместо 3,2 с на всех ядрах), поэтому на ПК с малым числом ядер разница по часам будет больше.
- Стадии скана (2026-12-29, бенчмарки criterion на синтетических данных, выбранный профиль против `3` для всех, по два прохода поочерёдно; чужих сборок в это время не было). Все NFR выполнены:

| Стадия | Было | Стало | Разница | Предел |
|---|---|---|---|---|
| Разбор YAML 500 правил (один проход) | 16,9 мс | 23,1 мс | +36 % | — |
| Загрузка 500 правил целиком (первый запуск) | 17–19 мс | 17–18 мс | в пределах разброса | 50 мс (NFR-04-01) |
| Прогон 500 правил | 1,79 мс | 1,97 мс | +11 % | 1 с (NFR-04-01) |
| Первый разбор базы игр | 0,30 с | 0,37 с | +25 % | 3 с (NFR-05-01) |
| Загрузка базы игр из индекса | 64 мс | 68 мс | +7 % | — |
| Сборщик игр, 200 игр | 0,28 с | 0,30 с | +6 % | 5 с (NFR-05-02) |
| H-USR, 100 000 файлов | 0,87 с | 0,91 с | +5 % | 4,5 с (NFR-07-02) |
| Оценка 10 000 находок | 78 мс | 84 мс | +7 % | 100 мс (NFR-09-01) |

- Меньше всего запаса у NFR-09-01: первый запуск занял 90–91 мс из 100. Скан настоящего компьютера целиком не сравнивался. Прежние результаты бенчмарков в других спеках получены с `3`.
- Уровень самих программ (`savekeeper-app`, `sk-cli`) влияет и на чужой код при LTO: с `"z"` шифрование заняло примерно на 10 % больше процессорного времени, чем с `"s"`. Уровни у обеих программ должны быть одинаковыми, иначе замеры CLI не относятся к окну.
- Запас до лимита 25 МБ был 836 608 байт (3 %). После слияния с восстановлением (T-13-07, T-13-08) exe — 26 105 344 байта, запас 109 056 байт, а экраны восстановления ещё впереди. Поэтому пользователь поднял лимит до 30 МБ (31 457 280 байт); профиль сборки прежний.

### 4.9 Подпись кода и SmartScreen
- Без подписи SmartScreen показывает «Windows защитила ваш компьютер» для новых exe. Это ожидаемо для MVP. `README.txt` и страница релиза объясняют: «Подробнее → Выполнить в любом случае». Хэши публикуются только в `SHA256SUMS.txt` и описании релиза; `README.txt` объясняет, как сверить с ними SHA256 архива (`certutil -hashfile`).
- Варианты подписи (решение в §9): SignPath Foundation (бесплатно для OSS, подпись в CI), Azure Trusted Signing (платно, ~$10/мес, мгновенная репутация для организаций), классический OV-сертификат.
- Подпись встраивается шагом release job после сборки и **до** упаковки в zip. Подписываются оба exe.
- Антивирусные ложные срабатывания (портативный exe + `reg export`/`netsh` + UAC-хелпер): перед релизом прогнать артефакт через VirusTotal (вручную), при ложных срабатываниях отправить в Microsoft Defender WDSI.

### 4.10 Проверка обновлений (опционально)
- Реализована в `app/src-tauri` (`reqwest` + `rustls`, таймаут 5 с), единственный сетевой вызов вне `sk-llm`/`sk-games` (разрешено в SPEC-12 §4.6).
- Результат кэшируется в `savekeeper-data/cache/update-check.json` (`checked_at`, `latest`).
- Настройка «Проверять обновления» — на вкладке «Общие», выключена по умолчанию. Кнопка «Проверить обновления» и найденная версия — в «О программе» (SPEC-11 §4.19).
- В запросе нет никаких данных пользователя, кроме стандартного `User-Agent: SaveKeeper/<version>`.

### 4.11 Иконка

**Рисунок.** Жёлудь без подложки: шляпка `#12808C`, штрихи на ней `#DDF3F4`, орех `#FFBE45` с бликом `#FFDD8F` и тенью `#E0952A`. Рисунок один для светлой и тёмной темы Windows.

**Файлы** в `app/src-tauri/icons/`:

| Файл | Слои `icon.ico`, px | Особенности |
|---|---|---|
| `acorn-16.svg` | 16 | Сетка 16×16, без штрихов и блика |
| `acorn-20.svg` | 20 | Сетка 20×20, без штрихов и блика |
| `acorn-24.svg` | 24 | Сетка 24×24, без штрихов |
| `acorn-48.svg` | 32, 40, 48 | Два толстых штриха |
| `acorn-256.svg` | 64, 256 | Три штриха |
| `icon.ico` | все восемь | 32 бита с прозрачностью; слой 256 — PNG, остальные — BMP |

- `icon.ico` хранится в репозитории готовым. Сборка его не создаёт, новых зависимостей нет. Меняется SVG — в том же коммите меняется `icon.ico`.
- `tauri-build` встраивает `icons/icon.ico` в `savekeeper.exe` под номером `WINDOWS_APP_ICON_RESOURCE_ID`. Для `savekeeper-cli.exe` тот же файл встраивается вместе с `VERSIONINFO` (T-14-02).

**Значок окна.** Tauri 2.12 передаёт окну самый большой слой `icon.ico` и только как маленький значок (`ICON_SMALL`). Поэтому после создания окна, до его показа, приложение ставит значки само:

```rust
// sk-core::win::window_icon
/// Loads the icon of the exe in the sizes for the DPI of the window and sets both window icons.
/// Keep the result while the window lives: dropping it destroys the icons.
pub fn apply(hwnd: isize, resource_id: u16) -> Result<WindowIcons, WindowIconError>;
```

- Размеры: `GetSystemMetricsForDpi` с `SM_CXSMICON` для `ICON_SMALL` и `SM_CXICON` для `ICON_BIG`, DPI — `GetDpiForWindow`.
- Загрузка: `LoadImageW` из ресурса exe, без `LR_SHARED`: с этим флагом Windows может вернуть уже загруженный слой другого размера.
- При `WindowEvent::ScaleFactorChanged` значки ставятся заново. Прежние освобождаются после того, как окно получило новые.
- Ошибка не мешает запуску: запись `warn` в лог, остаётся значок Tauri.

Уточнения (T-14-14):
- `apply` сначала загружает оба значка и только потом ставит их: при ошибке у окна остаются прежние. Приложение хранит `WindowIcons` в состоянии Tauri. Вне Windows `apply` возвращает `WindowIconError::Unsupported`.
- Путь к `icon.ico` обоим build-скриптам даёт `app/src-tauri/windows/resources.rs`; скрипты перезапускаются при его изменении.
- Слои `icon.ico` проверяет тест `icon` крейта `savekeeper-app` (dev-зависимость `ico` — её же использует Tauri), наличие всех слоёв в обоих exe — тесты `exe_resources`. Тест `window_icon` добавляет `icon.ico` в копию тестового exe и сравнивает значки окна со слоями попиксельно для 96, 120, 144 и 192 DPI.
- Размер значка на панели задач выбирает Windows. При маленьких кнопках и масштабе 100 % это слой 16 (проверено на снимке). Обычные кнопки и масштабы 125 и 150 % проверяются вручную.

## 5. Ошибки и граничные случаи

| Ситуация | Поведение |
|---|---|
| Нет WebView2 | FR-14-03, код выхода 1. CLI работает. |
| Запуск из zip без распаковки (Проводник открывает exe во временной папке) | Детект: путь exe внутри `%TEMP%\...\Temp1_*.zip` или папка не записываема → предупреждение на стартовом экране (`DataDirWarning`, тексты — SPEC-11 §4.15), data-dir fallback (SPEC-01 FR-01-05). |
| Запуск с сетевого диска или UNC | Работает, data-dir рядом, если есть права записи. Предупреждение о скорости. |
| UAC отклонён | `ElevationError::Denied` → экспорт `elevation_denied` (SPEC-10), бэкап продолжается. |
| UAC отключён политикой, пользователь не админ | `ShellExecuteExW` вернёт ошибку → `Unsupported`, в UI: «Требуются права администратора, попросите администратора или пропустите». |
| Обычный пользователь без прав администратора (UAC спросил бы другую учётную запись) | `Unsupported` без запроса UAC: другая учётная запись не прочитает файл задачи и папки пользователя. |
| Хелпер получил просроченную, чужую или невалидную задачу | Отказ, код 3, запись в лог хелпера `savekeeper-data/logs/elevated-*.log`. |
| Родительский процесс завершился во время работы хелпера | Хелпер детектирует разрыв канала → завершает дочерний процесс → выход. |
| Антивирус удалил или заблокировал exe | Вне контроля. README и FAQ описывают ситуацию, SHA256 для проверки. |
| ARM64-устройство с x64-сборкой | Работает через эмуляцию. Рекомендация — aarch64-сборка. |

Уточнения (T-14-06):
- Временная папка Проводника доступна для записи, но Windows её удаляет. Поэтому при запуске из zip `DataDir::locate` не проверяет запись и сразу берёт `%LOCALAPPDATA%\SaveKeeper` — и в окне, и в CLI (SPEC-01 §4.8.2).
- Запуск из zip — это папка exe внутри `%TEMP%` на любой глубине, если одна из папок между ними названа `Temp<число>_<имя>.zip` или, как в новых версиях Windows 11, `<GUID>_<имя>.zip.<суффикс>`. Регистр не важен, пути сравниваются после раскрытия коротких имён (`LONGNA~1`). Такое же имя вне `%TEMP%` — обычная папка.
- `InsideZip` важнее `NotWritable`. `NotWritable` — данные лежат в профиле (`portable = false`) не из-за zip. Папки данных нет совсем → только `InsideZip`, если запуск из zip: текст `NotWritable` обещал бы сохранить данные в профиле.
- Предупреждение определяется один раз при запуске и хранится в `AppState::data_dir_warning` (SPEC-11 §4.3).
- 7-Zip, WinRAR и другие архиваторы не распознаются: у их временных папок другие имена.

## 6. Тестирование

- **Unit:** валидация задач хелпера (пути вне разрешённых корней, `..`, относительные, просроченный `created_at`, неверный nonce, неизвестный `task`); парсинг аргументов (`--elevated-helper` с лишними аргументами WebView2); `version::full()`.
- **Windows-интеграционные:**
  - протокол канала: хелпер, запущенный **без** runas (тестовый режим `SK_ELEVATION_TEST=1` разрешает запуск без прав только для задачи-пустышки `noop`, собираемой под `cfg(test)`), обмен progress/result/cancel;
  - `ensure_available()` на раннере (WebView2 есть) → Ok;
  - манифест встроен: `mt.exe -inputresource:savekeeper.exe;#1 -out:m.xml` содержит `longPathAware` и `asInvoker` (шаг release job).
- **Manual (`#[ignore = "manual"]`, чек-лист релиза):** UAC-запрос и отказ; экспорт драйверов на VM; запуск на чистой Windows 10 22H2 без WebView2 (VM с удалённым Runtime) → диалог; запуск с FAT32-флешки; SmartScreen-поведение неподписанного exe.
- **Release job:** проверка размера, отсутствия фич `e2e`/`replay`, наличия `THIRD_PARTY_LICENSES.html`, `--version` совпадает с тегом.

## 7. Задачи

- [x] **T-14-01** — Конфиг Tauri §4.1 (`bundle.active=false`, версия из workspace, WebView data dir в `savekeeper-data/webview`), release-профиль, `crt-static`. *Зависит:* T-11-01.
- [x] **T-14-02** — Windows manifest + VERSIONINFO для обоих exe. *Зависит:* T-14-01. *Готово, когда:* проверка `mt.exe` в CI.
- [x] **T-14-03** — Точка входа `main.rs` (режимы, `windows_subsystem`), проверка WebView2 + нативный диалог ru/en. Включая: `sk_core::logging::init` в режиме окна, до создания приложения. *Зависит:* T-14-01.
- [x] **T-14-04** — Версионирование: `build.rs` (git hash, дата), `version::full()`, `xtask bump`, `app_info`. *Зависит:* T-12-01.
- [x] **T-14-05** — Elevation: `ElevatedTask`, `ElevationBroker`, `ShellRunasBroker`, `AlreadyElevatedBroker`, `MockBroker`, `helper_main`, канал с ACL, nonce, job object, отмена. *Зависит:* T-02-05. *Готово, когда:* unit-тесты валидации и Windows-тест протокола с `noop`.
- [x] **T-14-06** — Детект запуска из zip/только-для-чтения папки: `DataDirWarning` (показывает T-11-06; совместно с SPEC-01 FR-01-05). *Зависит:* T-01-04, T-11-05.
- [x] **T-14-07** — `cargo xtask dist` (сборка, проверка фич, размер, упаковка zip, `--bundle-manifest`). *Зависит:* T-14-01..04.
- [x] **T-14-08** — `THIRD_PARTY_LICENSES.html`: `cargo-about` (`about.toml`, `cargo xtask licenses`) + npm-лицензии + атрибуция Ludusavi/PCGamingWiki. *Зависит:* T-14-07.
- [ ] **T-14-09** — `release.yml` (verify → build matrix → draft release, SHA256SUMS). *Зависит:* T-14-07, T-14-08, T-14-16, T-12-02.
- [ ] **T-14-10** — (опц.) проверка обновлений §4.10 + настройка в UI на вкладке «Общие» (SPEC-11 §4.16), кнопка и состояния SPEC-11 §4.19. *Зависит:* T-11-12, T-11-14.
- [ ] **T-14-11** — (опц.) подпись кода в CI после решения §9. *Зависит:* T-14-09.
- [x] **T-14-12** — `README.txt` для релиза (ru/en: запуск, SmartScreen, WebView2, где лежат данные, SHA256). *Зависит:* —.
- [x] **T-14-13** — Хелпер завершается с кодом 3 (отказ) вместо 2 (отмена), если вызывающий погиб в начале разговора. Тест `watchdog_tests::stuck_task_file_does_not_keep_the_helper` упал так один раз при полном прогоне под нагрузкой (2026-12-25: `left: Some(3)`, `right: Some(2)`), отдельно проходит. Предположение при заведении задачи (не подтвердилось, причина — §4.5.3): `check_caller` видит, что вызывающий уже завершился (`Refusal::Caller("it has ended")`), раньше, чем срабатывает `stop`; в тесте это возможно, если oplock на файле задачи прервал не хелпер, а другой процесс (например, антивирус), и `is_waited_for` сработал слишком рано. Сначала подтвердить причину: при падении тест показывает причину отказа из лога хелпера. Затем исправить: гибель вызывающего до запуска задачи — код 2, код 3 — только настоящий отказ (чужой вызывающий, неверный файл задачи или папка); если виноват только тест, ждать в нём именно хелпер. Проверки вызывающего не ослаблять. *Зависит:* T-14-05. *Готово, когда:* причина записана в §4.5.3; есть детерминированный тест «вызывающий завершился до `check_caller`» с кодом 2, тесты отказов по-прежнему дают 3; `watchdog_tests` проходят 20 раз подряд при параллельной нагрузке.
- [ ] **T-14-14** — Иконка §4.11: SVG и `icon.ico` из `specs/drafts/icon/` в `app/src-tauri/icons/` (вместо временной иконки), иконка для `savekeeper-cli.exe`, `sk-core::win::window_icon`, смена при другом масштабе. *Зависит:* T-11-01, T-14-02. *Готово, когда:* тест читает `icon.ico` и находит восемь слоёв §4.11, у каждого прозрачный угол; Windows-тест проверяет, что `apply` отдаёт окну значки нужных размеров; на снимках при масштабе 100, 125 и 150 % значок в заголовке и на панели задач совпадает со слоем своего размера. *Осталось (2026-12-27):* код и тесты готовы, нет снимков при 125 и 150 % и с обычными кнопками панели задач — ручная проверка.
- [x] **T-14-15** — Паника пишется в лог. В release-сборке у окна нет консоли, а обработчика паники нет, поэтому её текст теряется (найдено в T-14-03). Обработчик (`std::panic::set_hook`) ставится сразу после `logging::init` в режиме окна: одна запись уровня `error` с текстом, местом `файл:строка` и именем потока, затем вызывается прежний обработчик, поэтому вывод в stderr остаётся. Запись проходит то же обезличивание, что и весь лог (SPEC-01 §4.8.3), и к завершению процесса уже лежит в файле. Обработчик сам не паникует и не меняет ход паники: изоляция коллекторов через `catch_unwind` (SPEC-01 §5) и коды выхода прежние; перехваченная паника тоже попадает в лог. Хелпер (§4.5) и CLI задача не меняет. *Зависит:* T-14-03. *Готово, когда:* тест в отдельном процессе с временной папкой логов: паника в главном и в другом потоке → в файле есть текст, место и поток, а путь из `{HOME}` и имя пользователя обезличены; перехваченная паника не завершает программу.
- [x] **T-14-16** — Уменьшить `savekeeper.exe` до лимита NFR-14-01. Первая сборка T-14-07 (x86_64) дала 30 518 272 байта при лимите 26 214 400, из них около 21,8 МБ — код. Сначала измерить, что занимает место: по крейтам (`cargo bloat`; его установку согласовать с пользователем) и по встроенным данным (фронтенд, правила, снапшот Ludusavi — около 1,8 МБ). Затем сравнить варианты: `opt-level = "s"` или `2` для всех крейтов или только для тех, где скорость не важна; лишние фичи и дублирующиеся версии зависимостей. `lto`, `strip` и отказ от `panic = "abort"` (§4.1) остаются. Функции программы не убирать, проверку размера в `xtask dist` не ослаблять. Если выбран другой `opt-level`, скорость скана, хэширования и сжатия сравнить с прежней сборкой на одной фикстуре. *Зависит:* T-14-07. *Готово, когда:* в §4.8 записаны размеры и скорость до и после для каждого варианта; `cargo xtask dist` для x86_64 проходит проверку размера; §4.1 соответствует профилю в `Cargo.toml`. Если уложиться в лимит без заметной потери скорости нельзя, лимит меняет только пользователь: задача останавливается с цифрами и предложением.

## 8. Критерии приёмки

- [ ] Тег `v0.1.0` → draft-релиз с двумя zip и `SHA256SUMS.txt` без ручных шагов.
- [ ] Распакованный `savekeeper.exe` запускается без UAC на чистых Windows 10 22H2 и Windows 11 (VM), создаёт `savekeeper.config.json` и `savekeeper-data/` рядом и ничего не пишет в `%LOCALAPPDATA%` (кроме случая с незаписываемой папкой).
- [ ] Без WebView2 показывается понятный диалог. Процесс не падает с непонятной ошибкой.
- [ ] Экспорт драйверов запрашивает UAC ровно один раз. Отказ не ломает бэкап.
- [ ] Хелпер отклоняет задачу вне whitelist (тест) и задачу с путём вне разрешённых корней.
- [ ] `savekeeper.exe` ≤ 30 МБ.
- [ ] У обоих exe в Проводнике, в заголовке окна и на панели задач виден жёлудь, при масштабе 100 и 150 % он не размыт.

## 9. Открытые вопросы

- ~~Размер `savekeeper.exe` больше лимита NFR-14-01~~ **Решено (2026-12-29, T-14-16):** 25 377 792 байта при лимите 26 214 400, лимит не менялся (§4.8). Потеря скорости признана незаметной: +1…6 % по часам на обходе и бэкапе, +0,07 с на первом разборе базы игр, 5…11 % на стадиях скана. Запас 0,8 МБ, а за два дня работы над T-11 и T-06 exe вырос на 3,5 МБ, поэтому лимит может быть снова превышен. Так и вышло: 2026-12-29 пользователь поднял лимит до 30 МБ (§4.8).
- Подпись кода: SignPath Foundation (требует публичного OSS-репозитория и одобрения) или Azure Trusted Signing? Решение до v0.1.0 или осознанно выпускать неподписанный MVP.
- ~~Лицензирование манифеста Ludusavi~~ **Решено (2026-10-01):** проект некоммерческий, снапшот встраивается (SPEC-05 FR-05-11). Релизный job проверяет, что `THIRD_PARTY_LICENSES.html` содержит блок атрибуции PCGamingWiki/Ludusavi.
- ~~Лицензия самого SaveKeeper~~ **Решено (2026-10-01):** MIT. Файл `LICENSE` в корне репозитория и в релизном zip. Allow-лист `deny.toml` (SPEC-12 T-12-04) с MIT совместим. Для SignPath Foundation (бесплатная подпись open-source) MIT подходит.
- Предложение к SPEC-01 §4.8.2: добавить `updates: { check: false, interval_days: 7 }` в схему конфига.
- Предложение к SPEC-01 §4.2 / SPEC-02: модуль `sk-core::win::elevation` (трейт `ElevationBroker` и `ElevatedTask`) размещается в `sk-core`, чтобы `sk-backup` и `sk-restore` не зависели от `app/`. Реализация `ShellRunasBroker` там же (`cfg(windows)`).
- Предложение к SPEC-06: у экспортёров с `requires_elevation` описать, какую `ElevatedTask` они используют (сейчас только драйверы).
- Иконка и чужие знаки. 2026-12-26 жёлудь сравнили с иконками похожих программ. Ближе всего Acorn (бэкап для Windows на restic, коричневый реалистичный жёлудь) и Acorns (инвестиции, белый жёлудь на зелёном, знак зарегистрирован в США для финансовых программ). Рисунок и цвета у нас другие. Полного поиска по базам товарных знаков не было, его нужно сделать до публичного релиза. Белый жёлудь на зелёном не используем.
