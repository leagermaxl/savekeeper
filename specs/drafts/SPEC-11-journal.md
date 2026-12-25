# Черновик правок: экран «Журнал»

| Поле | Значение |
|---|---|
| Статус | утверждён 2026-12-25 и перенесён в SPEC-01, SPEC-02, SPEC-10, SPEC-11 и SPEC-12, решения 1–4 приняты по предложениям. Источник истины — эти спеки, здесь история решения |
| Меняет | SPEC-11 §3.1, §4.1–§4.3, §4.5, §4.6, §4.13, §4.14, §4.16, новый §4.17, §5–§8; SPEC-01 §4.4, §7; SPEC-02 §4.2, §8, §9; SPEC-10 §4.1; SPEC-12 §4 (`i18n-check`) |
| Дата | 2026-12-25 |
| Основание | Бриф экрана, подтверждён 2026-12-25 вместе с дополнениями |

## Уже решено в брифе

- Экран для обычного человека, который увидел «Предупреждения скана: 3» или ошибку. За несколько секунд он понимает, что могло не попасть в бэкап и что с этим делать.
- Одна колонка, три раздела: «Могло не сохраниться», «Стоит знать», «Мелкие заметки» (свёрнут). Таблицы, фильтров, поиска и хвоста лога нет.
- Раздел зависит от вида сообщения, а не от его уровня.
- В записи: что случилось, что это значит и не больше одной кнопки. Технический текст и пути раскрываются.
- Отчёт об ошибке копируется после показа точного текста. Сама программа ничего не отправляет.
- «Предупреждения скана: N» считает только первые два раздела. В «Настройках» → «Данные» появляется «Открыть журнал». Добавляются 8 недостающих текстов.

## Что нужно решить

| № | Вопрос | Предложение | Альтернатива |
|---|---|---|---|
| 1 | Предупреждения экспорта (например, «пароль Wi-Fi не сохранён») сейчас есть только в `report.html`. В итоге бэкапа их не видно, вывод может быть «Бэкап готов и проверен» | Добавить в итог строку «Предупреждения бэкапа: N» со ссылкой в Журнал. Вывод итога не меняется | Оставить только в `report.html` |
| 2 | Папка, которая оказалась ссылкой (`issue.scan.reparse_root`), имеет уровень Info, но её содержимое по этой находке не сохраняется | Показывать в «Могло не сохраниться» | «Мелкие заметки»: меньше ложных тревог, но потеря останется незамеченной |
| 3 | Кроме кнопок из брифа, полезны ещё две | «Открыть отчёт» у несохранённых файлов бэкапа и «Настройки поиска» у неработающих исключений | Только кнопки из брифа, здесь — одно объяснение |
| 4 | «Повторить скан» заменит результаты, а отметки пользователя останутся в прошлом скане | Если отметки менялись вручную, спросить подтверждение. То же для «Сканировать заново» на «Результатах» и «Бэкапе» | Запускать сразу |

---

## Правка 1. Требования (SPEC-11 §3.1)

**FR-11-01:** вместо «Журнал (issues/логи)» — «Журнал (что могло не сохраниться и ошибки)».

**Добавить:**

- **FR-11-30** — Журнал показывает сообщения открытого скана, бэкапов и ошибки действий с момента запуска. Они разделены по последствиям для пользователя: «Могло не сохраниться», «Стоит знать», «Мелкие заметки» (§4.17). Одинаковые сообщения объединены.
- **FR-11-31** — Текст для отчёта об ошибке копируется только по нажатию и только после показа. Программа никуда его не отправляет. Всё, что показывает и копирует Журнал, очищено от имён пользователя и компьютера, адресов почты и ключей.

---

## Правка 2. Макет (SPEC-11 §4.5)

Строку «**Журнал** — таблица `ScanIssue` с фильтром по severity и источнику + хвост лога.» заменить на:

**Журнал** (поведение — §4.17)
```
┌──────────────────────────────────────────────────────────────────┐
│ [Назад]  Журнал                                                  │
│          Скан от 25 декабря, 12:04                               │
├──────────────────────────────────────────────────────────────────┤
│  Могло не сохраниться                                            │
│                                                                  │
│  Не удалось прочитать папки                         14 сообщений │
│  Файлы из них могут не попасть в бэкап. Проверьте, нет ли там    │
│  нужного, и скопируйте его сами.                                 │
│  ▸ Подробности                                                   │
│  ──────────────────────────────────────────────────────────────  │
│  Диск не подключён                                               │
│  Данные с него не найдены. Подключите диск и повторите скан.     │
│  ▸ Подробности                                 [Повторить скан]  │
│                                                                  │
│  Стоит знать                                                     │
│                                                                  │
│  ИИ разобрал не все папки                                        │
│  Они остались в «Не распознано». Решите по ним сами.             │
│  ▸ Подробности                                    [Настройки ИИ] │
│                                                                  │
│  ▸ Мелкие заметки: 5                                             │
│                                                                  │
│  [Скопировать для отчёта об ошибке…]                             │
└──────────────────────────────────────────────────────────────────┘
```

Раскрытые подробности:
```
  ▾ Подробности
    {HOME}\Documents\Old     Нет доступа к папке, её содержимое       Показать в
                             не проверено                             результатах
    D:\Archive\2019          Не удалось прочитать подпапки: 3
    и ещё 12
```

---

## Правка 3. Поведение (SPEC-11, новый §4.17)

### 4.17 Журнал

**Вход и выход**

| Откуда | Что открывается |
|---|---|
| «Предупреждения скана: N» на «Результатах» | Начало экрана |
| «Предупреждения: N (показать)» во время скана | Начало экрана, скан продолжается |
| «Открыть журнал» после неудачного скана | Начало экрана, сверху причина |
| «Предупреждения бэкапа: N» в итоге (решение 1) | Первая запись бэкапа |
| «Подробнее» в тосте | Запись об этой ошибке |
| «Открыть журнал» в «Настройках» → «Данные» | Начало экрана |

- «Назад» и Esc возвращают на предыдущий экран. Прокрутка, фильтры и фокус на нём сохраняются. Если открыт просмотр текста отчёта, Esc закрывает только его.
- При открытии фокус на заголовке, а из тоста — на заголовке нужной записи. Она прокручивается в видимую область, свёрнутый раздел при этом раскрывается.
- Журнал ничего не меняет: записи нельзя удалить или отметить прочитанными.

**Источники**

| `JournalOrigin` | Что входит | Сколько хранится |
|---|---|---|
| `Scan` | `issues` открытого отчёта. Во время скана — его `Event::Issue`. После неудачного скана — то, что он успел сообщить | Пока открыт отчёт. Сообщения неудачного скана — до следующего скана или открытия отчёта |
| `Backup` | `Event::Issue` бэкапа, несохранённые находки (`not_saved_total`), ошибка `Failed` | До закрытия программы |
| `Action` | Ошибки команд | До закрытия программы |

- `Backup` и `Action` вместе — до 500 последних сообщений, старые вытесняются. Предупреждения отчёта в этот предел не входят.
- Отменённый скан сообщений не оставляет: возвращаются сообщения открытого отчёта.
- Буфер хранится на стороне Rust и переживает перезагрузку WebView. На диск он не пишется, поэтому после перезапуска остаются только сообщения открытого скана.
- Истории прошлых запусков нет. Для неё есть логи (§4.16).

**Какие ошибки команд попадают в Журнал.** Все, кроме ожидаемых отказов. Отказ объясняется рядом с полем или кнопкой:
`busy`, `cancelled`, `not_pending`, `not_waiting`, `nothing_to_scan`, `passphrase_required`, `huge_file_not_confirmed`, `bad_glob`, `glob_matches_all`, `bad_endpoint`, `empty_value`, `folder_unreadable`, `folder_not_allowed`, `not_unknown`, `config_read_only`.

У записанной ошибки `CmdError.journal_id` указывает на запись. Тост показывает «Подробнее», только если `journal_id` есть.

**Виды записей.** Вид (`JournalKind`) определяется по `message_key`. У вида свои заголовок и пояснение, а существующий текст сообщения показывается в «Подробностях».

*Могло не сохраниться*

| Вид | Сообщения | Кнопка |
|---|---|---|
| `backup_failed` | `BackupResultDto` с `Failed` | — |
| `backup_not_saved` | `not_saved_total > 0` | Открыть отчёт (решение 3) |
| `search_failed` | `collector.failed`, `collector.panicked` | Повторить скан |
| `drive_missing` | `issue.scan.drive_missing`, `issue.games.steam_library_unavailable` с `reason = drive_missing` | Повторить скан |
| `folders_unread` | `issue.scan.dirs_unreadable`, `heuristic.access_denied`, `heuristic.read_failed` | Показать в результатах |
| `link_skipped` | `issue.scan.reparse_root` (решение 2) | Показать в результатах |
| `games_unread` | `issue.games.steam_libraryfolders_unreadable`, `issue.games.steam_appmanifest_unreadable`, `issue.games.launcher_file_unreadable`, `issue.games.steam_library_unavailable` с другими причинами | Повторить скан, если `reason = locked` |
| `app_folders_unread` | `issue.rules.from_json_too_large`, `issue.rules.from_json_unreadable`, `issue.rules.from_json_parse`, `issue.rules.from_json_empty`, `issue.rules.from_json_skipped` с `reason = missing` или `network` | — |
| `too_many` | `heuristic.usr_truncated`, `heuristic.git_truncated`, `issue.rules.glob_root_truncated`, `issue.rules.from_json_truncated` | — |
| `builtin_rules_broken` | `issue.rules.builtin_invalid` | — |
| `git_partial` | `heuristic.git_failed`, `issue.system.git_bundle_failed`, `issue.system.git_status_failed`, `issue.system.git_worktree_cloud_only` | Показать в результатах |
| `wifi_partial` | `issue.system.wifi_export_exit_code`, `issue.system.wifi_key_protected` | — |
| `windows_partial` | `issue.system.registry_export_failed`, `issue.system.registry_read_failed`, `issue.system.drivers_export_exit_code`, `issue.system.task_export_failed`, `issue.system.tasks_hidden_without_admin`, `issue.system.file_copy_failed`, `issue.system.folder_read_failed`, `issue.system.cloud_only` | — |
| `programs_partial` | `issue.system.winget_export_exit_code`, `issue.system.ps_module_not_copied` | — |

*Стоит знать*

| Вид | Сообщения | Кнопка |
|---|---|---|
| `action_failed` | `CmdError` | — |
| `ai_incomplete` | `llm.unreachable`, `llm.model_missing`, `llm.auth_failed`, `llm.no_api_key`, `llm.provider_failed`, `llm.phase_timeout`, `llm.limit_reached`, `llm.request_failed`, `llm.bad_json`, `llm.truncated`, `llm.refusal`, `llm.missing_result` | Настройки ИИ |
| `exclusions_off` | `issue.scan.bad_exclude_globs` | Настройки поиска (решение 3) |
| `report_not_kept` | `report.save_failed` | — |
| `size_unknown` | `measure.panicked`, `issue.scan.measure_failed` | — |
| `games_db_old` | `issue.games.manifest_offline`, `issue.games.manifest_invalid` | — |
| `rule_error` | `issue.rules.invalid_file`, `issue.rules.user_dir_unreadable`, `issue.rules.invalid_regex` | — |
| `bad_setting` | `scoring.bad_config` | — |

*Мелкие заметки*

| Вид | Сообщения |
|---|---|
| `ai_not_sent` | `llm.cloud_declined`, `llm.privacy_blocked` |
| `cache_reset` | `llm.cache_error`, `issue.games.manifest_cache_failed` |
| `already_shown` | `scoring.sensitive_selected`, `scoring.category_conflict` |
| `registry_skipped` | `issue.rules.registry_access_denied`, `issue.system.registry_key_missing`, `issue.games.registry_hklm_skipped` |
| `pc_info_partial` | `issue.system.activation_query_failed`, `issue.system.bitlocker_needs_admin`, `issue.system.bitlocker_query_failed`, `issue.system.winget_json_unreadable` |
| `rule_note` | `issue.rules.duplicate_id`, `issue.rules.from_json_skipped` с остальными причинами |
| `internal` | `scoring.bad_number`, `scoring.no_evidence` |

- Неизвестный ключ раздел получает по уровню: `Error` — «Могло не сохраниться», `Warning` — «Стоит знать», `Info` — «Мелкие заметки». Заголовком служит текст самого сообщения, пояснения и кнопки нет.
- Ключа нет даже в i18n → «Неизвестное сообщение», сам ключ — в подробностях.
- Полноту таблицы проверяет `xtask i18n-check` (правка 5): новое сообщение без вида не проходит CI.

**Объединение и порядок**
- Одна запись — это источник и вид. Сообщения одного вида из скана и из бэкапа дают две записи.
- `action_failed` и `backup_failed` объединяются, только если совпадают `code` и аргументы. Показывается время последнего раза.
- Неизвестные ключи объединяются по ключу.
- Число справа — «{{count}} сообщений», только если их больше одного.
- В подробностях до 100 строк, дальше «и ещё N». Одинаковые строки не повторяются.
- Порядок в разделе: сначала `Action` и `Backup` по времени, новые первыми, затем `Scan` в порядке таблицы. У записей с временем оно стоит под заголовком («сегодня в 14:20»), у записей бэкапа рядом слово «Бэкап».
- Экран открыт во время скана или бэкапа: новые записи появляются на своих местах, раскрытое остаётся раскрытым, фокус не сдвигается. `role="status"` объявляет только общее число, не чаще раза в 5 с.

**Кнопки**

| Кнопка | Когда видна | Действие |
|---|---|---|
| Повторить скан | Нет активной задачи | Скан с параметрами последнего запуска, а если его в этом сеансе не было — со значениями по умолчанию (§4.15) |
| Показать в результатах | Отчёт открыт, и у записи ровно одна находка | «Результаты» с фокусом на находке. Поиск и фильтры сбрасываются, её группа раскрывается |
| Настройки ИИ, Настройки поиска | Нет скана и бэкапа (§4.16) | Нужная вкладка. «Назад» возвращает в Журнал |
| Открыть отчёт | `report.html` этого бэкапа записан | `open_path(Report)` |

- Если находок несколько, кнопки у записи нет, а «Показать в результатах» стоит у каждой строки подробностей.
- Находка для пути — та, чья папка совпадает с ним или содержит его; из нескольких берётся самая близкая. Сравнение без учёта регистра и по целым именам папок: `D:\Old` не содержит `D:\Older`. Находка внутри этого пути не подходит.
- «Повторить скан» при изменённых вручную отметках сначала показывает `ConfirmInline`: «Результаты заменит новый скан. Ваши отметки останутся в прошлом скане» и кнопки «Сканировать» и «Отмена» (решение 4). После неудачного скана вопроса нет.
- Кнопки с заливкой `accent` на экране нет, кроме «Повторить скан» в полосе неудачного скана.

**Состояния**

| Случай | Экран |
|---|---|
| Скан без сообщений, других записей нет | «Скан прошёл без проблем» |
| Есть только мелкие заметки | «Скан прошёл без проблем» и свёрнутый раздел |
| Скана ещё не было, записей нет | «Пока пусто. Здесь появятся сообщения скана, бэкапа и ошибки» |
| Скана ещё не было, есть ошибки действий | Только они |
| Скан идёт | Подзаголовок «Идёт скан», записи появляются по ходу |
| Скан не удался | Сверху полоса «Скан не завершён: {{reason}}» и «Повторить скан», ниже — сообщения этого скана |
| Открыт прошлый скан | Подзаголовок «Прошлый скан от {{date}}» |
| Журнал не загрузился | «Не удалось открыть журнал» и «Открыть логи» |

- Пустой раздел не показывается.
- «Скан прошёл без проблем» значит, что нет записей `Scan` в первых двух разделах. Слов «всё сохранено» и «всё найдено» на экране нет: программа знает только о том, что проверила.

**Скопировать для отчёта об ошибке**
- Кнопка открывает на месте, без модального окна, поле только для чтения с точным текстом. Под ним «В тексте есть названия папок. Проверьте его перед отправкой» и кнопки «Скопировать» и «Закрыть».
- Копируется ровно то, что показано. Успех: «Скопировано» (`role="status"`). Отказ буфера обмена: «Не удалось скопировать. Выделите текст и нажмите Ctrl+C», текст уже выделен.
- Состав:

```
SaveKeeper 0.3.0 (a1b2c3d, 2026-12-20), portable
Windows 10 Pro 19045
Scan: 2026-12-25 12:04, 1342 findings

[lost] folders_unread, scan, 14
  heuristic.access_denied | {HOME}\Documents\Old
  issue.scan.dirs_unreadable | D:\Archive\2019 | count=3
  +12 more
[know] action_failed, action, 1, 14:20
  config_save_failed | error=...
```

- Текст всегда на английском, с ключами и аргументами: его читает разработчик, на каком бы языке ни работала программа.
- Входят все разделы, включая свёрнутый. В одной записи до 20 строк, во всём тексте до 60 КБ, дальше `truncated`.

**Очистка текста**
- Всё, что попадает в `JournalDto`, проходит `MessageCleaner` (SPEC-02 §4.2, правка 5): аргументы, пути и ошибки команд. Это делает команда, а не фронт, поэтому на экране и в буфере обмена одно и то же.
- Свободный текст (`error`, `reason`) проходит `clean`. Пути, имена файлов, `rule_id`, `model` и остальные аргументы — `clean_names`: без правила «похоже на токен», иначе вместо длинного имени папки или модели осталось бы `<redacted>`.
- Поиск находки по пути выполняется до очистки.
- Пароль бэкапа и API-ключ в `CmdError` не попадают никогда: очистка их не заменяет (SPEC-08, SPEC-10).

**Раскладка и доступность.** Колонка до 640 px, как в «Настройках». При 960×600 прокручивается только она. Разделы — `h2`, записи — `h3` в списке `ul`. «Подробности» и «Мелкие заметки» — кнопки с `aria-expanded`. В названии кнопки для чтения с экрана есть запись: «Повторить скан: диск не подключён». Разделы отличаются заголовком и порядком, а не только цветом. Иконка `warning` стоит лишь у заголовка первого раздела. Длинный путь сокращается в середине, целиком он виден в подсказке и копируется целиком.

**Тексты** — ключи `screen.journal.*`.

| Ключ | ru | en |
|---|---|---|
| `title` | Журнал | Journal |
| `section.lost` | Могло не сохраниться | May not be saved |
| `section.know` | Стоит знать | Good to know |
| `section.minor` | Мелкие заметки: {{count}} | Minor notes: {{count}} |
| `clean` | Скан прошёл без проблем | The scan ran without problems |
| `empty` | Пока пусто. Здесь появятся сообщения скана, бэкапа и ошибки | Nothing here yet. Messages from scans and backups, and errors, will appear here |
| `scan_failed` | Скан не завершён: {{reason}} | The scan did not finish: {{reason}} |
| `details` | Подробности | Details |
| `rescan` | Повторить скан | Scan again |
| `show_finding` | Показать в результатах | Show in results |
| `copy` | Скопировать для отчёта об ошибке… | Copy for a bug report… |
| `copy_hint` | В тексте есть названия папок. Проверьте его перед отправкой | The text contains folder names. Check it before you send it |

Виды — `screen.journal.kind.<вид>.title` и `.hint`:

| Вид | Заголовок ru / en | Пояснение ru / en |
|---|---|---|
| `backup_failed` | Бэкап не завершён / The backup was not completed | Не удаляйте исходные файлы, пока бэкап не будет готов / Don't delete the original files until a backup is ready |
| `backup_not_saved` | В бэкап попало не всё / Not everything was backed up | Находок с несохранёнными файлами: {{count}}. Список — в отчёте бэкапа / Findings with files that were not saved: {{count}}. The backup report lists them |
| `search_failed` | Часть поиска не сработала / Part of the search failed | В результатах может не хватать: {{what}} / Results may be missing: {{what}} |
| `drive_missing` | Диск не подключён / A drive is not connected | Данные с него не найдены. Подключите диск и повторите скан / Data on it was not found. Connect the drive and scan again |
| `folders_unread` | Не удалось прочитать папки / Some folders could not be read | Файлы из них могут не попасть в бэкап. Проверьте, нет ли там нужного, и скопируйте его сами / Files in them may not be backed up. Check them for anything you need and copy it yourself |
| `link_skipped` | Вместо папки — ссылка / A folder is a link | Содержимое по ссылке не сохраняется. Если оно нужно, добавьте на «Результатах» саму папку, на которую она ведёт / What the link points to is not saved. If you need it, add the target folder itself in Results |
| `games_unread` | Проверены не все игры / Not all games were checked | Сохранения некоторых игр могли не найтись. Поищите эти игры в результатах / Saves of some games may not have been found. Look for those games in the results |
| `app_folders_unread` | Не все папки программ найдены / Some app folders were not found | Программа могла хранить данные в другом месте. Если вы меняли в ней папку, добавьте её на «Результатах» / An app may keep its data elsewhere. If you changed its folder, add that folder in Results |
| `too_many` | Показано не всё найденное / Not everything found is shown | Совпадений слишком много. Если нужной папки нет в списке, добавьте её сами / There were too many matches. If a folder you need is not listed, add it yourself |
| `builtin_rules_broken` | Список известных программ не загрузился / The list of known apps did not load | Настройки многих программ не найдены. Скачайте SaveKeeper заново / Settings of many apps were not found. Download SaveKeeper again |
| `git_partial` | Git-репозиторий прочитан не полностью / A Git repository was not fully read | Незакоммиченные и неотправленные изменения могли не сохраниться. Выберите для бэкапа всю папку проекта / Uncommitted and unpushed changes may not be saved. Select the whole project folder for backup |
| `wifi_partial` | Сохранены не все пароли Wi-Fi / Not all Wi-Fi passwords were saved | Запишите пароли нужных сетей отдельно / Write down the passwords you need |
| `windows_partial` | Часть настроек Windows не сохранена / Some Windows settings were not saved | Посмотрите в подробностях, каких именно / See the details for which ones |
| `programs_partial` | Список программ неполный / The list of programs is incomplete | Проверьте его в отчёте бэкапа и допишите недостающее / Check it in the backup report and add what is missing |
| `ai_incomplete` | ИИ разобрал не все папки / AI did not analyze every folder | Они остались в «Не распознано». Решите по ним сами / They are still under “Unrecognized”. Decide on them yourself |
| `exclusions_off` | Ваши исключения не действуют / Your exclusions are not applied | В одном из них ошибка, поэтому искали везде / One of them has an error, so everything was searched |
| `report_not_kept` | Результаты скана не записаны на диск / Scan results were not saved to disk | Пока программа открыта, ими можно пользоваться. После перезапуска понадобится новый скан / You can use them while the app is open. After a restart you will need a new scan |
| `size_unknown` | Размер некоторых находок неизвестен / The size of some findings is unknown | В бэкап они попадут, но места может понадобиться больше / They will be backed up but may need more space |
| `games_db_old` | База игр не обновилась / The game database was not updated | Работает прежняя. Недавно вышедшие игры могли не найтись / The previous one is used. Recently released games may not have been found |
| `rule_error` | Ошибка в правиле поиска / A search rule has an error | Это правило пропущено, остальные работают / That rule was skipped, the others work |
| `bad_setting` | Неверный параметр в файле настроек / Invalid value in the settings file | Вместо него действует значение по умолчанию / The default value is used instead |
| `ai_not_sent` | Часть папок не отправлена в ИИ / Some folders were not sent to AI | Они остались в «Не распознано» / They are still under “Unrecognized” |
| `cache_reset` | Временные данные не прочитались / Temporary data could not be read | Программа создаст их заново / The app will create it again |
| `already_shown` | Замечания к находкам / Notes on findings | Они уже показаны на «Результатах» и «Бэкапе» / They are already shown in Results and Backup |
| `registry_skipped` | Пропущены разделы реестра / Some registry keys were skipped | Их нет, они недоступны или относятся ко всему компьютеру / They don't exist, can't be read or belong to the whole PC |
| `pc_info_partial` | Сведения о компьютере неполные / PC details are incomplete | На сохранённые файлы это не влияет / This does not affect saved files |
| `rule_note` | Замечания к правилам поиска / Notes on search rules | Скану они не помешали / They did not affect the scan |
| `internal` | Внутренние замечания / Internal notes | Пригодятся разработчику в отчёте об ошибке / Useful to the developer in a bug report |

- У `action_failed` заголовок — `t(error.<code>)`, пояснения нет.
- `{{what}}` в `search_failed` — по `source`: `rules` — «настройки программ», `games` — «сохранения игр», `system` — «настройки Windows и список программ», `heuristics` — «ваши файлы и проекты». Другой источник → «В результатах может не хватать части данных».

**Недостающие тексты сообщений** (8 из брифа и `drive_missing`, который добавит T-07-15):

| Ключ | ru | en |
|---|---|---|
| `collector.failed` | Этап поиска завершился ошибкой: {{error}} | A search step failed: {{error}} |
| `collector.panicked` | Этап поиска аварийно остановился: {{error}} | A search step crashed: {{error}} |
| `measure.panicked` | Подсчёт размеров аварийно остановился: {{error}} | Measuring sizes crashed: {{error}} |
| `report.save_failed` | Не удалось записать результаты скана: {{error}} | Could not save the scan results: {{error}} |
| `issue.scan.bad_exclude_globs` | Исключения из настроек не разобраны и не действуют: {{error}} | The exclusions from settings could not be parsed and are not applied: {{error}} |
| `issue.scan.dirs_unreadable` | Не удалось прочитать подпапки: {{count}} | Subfolders that could not be read: {{count}} |
| `issue.scan.measure_failed` | Не удалось посчитать размер: {{error}} | Could not measure the size: {{error}} |
| `issue.scan.reparse_root` | Папка — ссылка на другое место, её содержимое пропущено | The folder is a link to another place, its contents were skipped |
| `issue.scan.drive_missing` | Диск {{drive}}: не подключён, поиск на нём пропущен | Drive {{drive}}: is not connected and was not searched |

---

## Правка 4. Команды и состояние (SPEC-11 §4.1–§4.3, §4.6)

**§4.1.** `CmdError` получает поле: `CmdError { code: String, message_key: String, args: BTreeMap<String,String>, journal_id: Option<String> }`.

Вместо `get_issues`:

```rust
async fn get_journal(state: State<'_, AppState>) -> Result<JournalDto, CmdError>;
```

```rust
pub struct JournalDto {
    pub scan: JournalScan,
    pub scan_attention: u32,               // записи Scan первых двух разделов: «Предупреждения скана: N»
    pub backup_attention: u32,             // то же для последнего бэкапа
    pub records: Vec<JournalRecordDto>,    // уже в порядке показа
}
pub enum JournalScan {
    None,
    Running { job: JobId },
    Failed { error: CmdError },
    Report { scan_id: Uuid, finished_at: OffsetDateTime, findings: u32, reopened: bool },
}
pub enum JournalSection { Lost, Know, Minor }
pub enum JournalOrigin { Scan, Backup, Action }
pub struct JournalRecordDto {
    pub id: String,                        // не меняется, пока запись есть: "scan:folders_unread", "action:17"
    pub section: JournalSection,
    pub origin: JournalOrigin,
    pub kind: Option<JournalKind>,         // None — неизвестный ключ
    pub source: Option<String>,            // для {{what}} в search_failed
    pub at: Option<OffsetDateTime>,        // для Backup и Action
    pub count: u32,
    pub details: Vec<JournalDetailDto>,    // до 100
    pub details_total: u32,
    pub action: Option<JournalAction>,
}
pub struct JournalDetailDto {
    pub message_key: String,
    pub args: BTreeMap<String, String>,    // очищены
    pub path: Option<String>,              // шаблон, очищен
    pub finding: Option<FindingId>,
}
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum JournalAction { Rescan, ShowFinding { id: FindingId }, Settings { tab: SettingsTab }, OpenReport { job: JobId } }
```

- Ошибки команд записывает общая обёртка, через которую проходит результат каждой команды. Она же заполняет `journal_id`. Аргументы команд в запись не попадают: среди них бывают пароль и ключ.
- `OpenTarget::Report` работает, пока хранится итог этого бэкапа. После следующего бэкапа `action` у старой записи пропадает.

**§4.2, добавить:** `sk://journal-changed { scan_attention, backup_attention }` — журнал изменился, не чаще двух раз в секунду. Фронт перечитывает `get_journal`, если экран открыт.

**§4.3, `AppState`, добавить:** `pub journal: Mutex<Journal>` (буфер на 500 сообщений и сообщения текущего или неудачного скана). Мост событий отдаёт ему `Event::Issue`.

**§4.6, `AppStore`:** вместо `returnTo: Screen`:

```ts
  openSettings(tab?: SettingsTab): void;
  openJournal(recordId?: string): void;
  back: Screen[];                 // путь назад для «Настроек» и «Журнала»
  goBack(): void;
```

- Одного `returnTo` не хватает: из «Результатов» можно открыть Журнал, а из него «Настройки».
- Если открываемый экран уже есть в `back`, путь обрезается до него. Поэтому переходы «Журнал → Настройки → Журнал» не накапливаются.
- `go()` на любой другой экран очищает `back`.

---

## Правка 5. Другие места и спеки

**SPEC-11 §4.13:** строку о предупреждениях заменить на «“Предупреждения скана: N” — `scan_attention` из `get_journal`, то есть записи скана в первых двух разделах Журнала (§4.17), ссылка в Журнал. При N = 0 скрыто». На экране прогресса то же число.

**SPEC-11 §4.14, итог, добавить** (решение 1): «“Предупреждения бэкапа: N” — `backup_attention`, ссылка в Журнал. При N = 0 скрыто. Вывод итога от этого числа не зависит».

**SPEC-11 §4.16, «Данные»:** строка «Журнал работы» — «Открыть журнал» и «Открыть логи».

**SPEC-01 §4.4, добавить модуль `sk_engine::journal`:** `JournalKind`, `JournalSection`, `classify(&ScanIssue) -> (JournalSection, Option<JournalKind>)`, поиск находки по пути и список известных ключей. Приложение хранит буфер и собирает из этого DTO. Таблица лежит в `sk-engine`, а не в `app/`, чтобы проверяться без Tauri и WebView.

**SPEC-02 §4.2, добавить:**

```rust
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

Порядок обязателен: сначала пути, потом имена. Сейчас этот код — приватный `Messages` в `sk-backup::session`. Он переносится в `sk-core::privacy` без изменения поведения.

**SPEC-10 §4.1:** общий шаг очистки `errors[].message` — `sk_core::privacy::MessageCleaner`.

**SPEC-12, `xtask i18n-check`, добавить:** каждый ключ, с которым создаётся `ScanIssue`, есть в таблице видов `sk_engine::journal`, и у каждого вида есть `title` и `hint` в ru и en.

---

## Правка 6. Ошибки, тесты, приёмка, задачи

**SPEC-11 §5.** Первую строку заменить на «Команда вернула `CmdError` | Тост с `t(error.<code>)`. Если есть `journal_id`, в нём ссылка “Подробнее” на запись в Журнале». Добавить:

| Ситуация | Поведение |
|---|---|
| Запись из тоста уже вытеснена | Журнал открывается с начала |
| Находки из записи в отчёте больше нет (её убрало «Игнорировать») | Кнопки «Показать в результатах» нет |
| Буфер обмена занят другой программой | «Не удалось скопировать», текст выделен |
| Очень много сообщений (больше 10 тыс.) | Объединение на стороне Rust, фронт получает не больше 100 строк на запись |

**SPEC-11 §6, добавить:**
- Rust: каждая строка трёх таблиц §4.17; `reason` меняет вид у Steam и `from_json_skipped`; неизвестный ключ по каждому уровню; объединение, предел 100 строк и 500 сообщений; ожидаемые отказы не записываются; `journal_id` указывает на существующую запись; отмена скана возвращает сообщения отчёта; имя пользователя, другой профиль, почта и ключ не попадают в `JournalDto`; пароль и API-ключ из аргументов команд не записываются; поиск находки: совпадение, родитель, ближайшая из двух, `D:\Old` и `D:\Older`, другой регистр;
- фронт: каждая строка таблицы состояний; фокус из тоста, в том числе на записи в свёрнутом разделе; Esc при открытом тексте отчёта; `back` при «Результаты → Журнал → Настройки → Журнал»; новые записи не сдвигают фокус; скопированный текст совпадает с показанным и не зависит от языка; кнопок «Повторить скан» и «Настройки» нет во время скана и бэкапа.

**SPEC-02 §8, добавить:** `MessageCleaner`: прежние тесты `sk-backup`; `clean_names` оставляет имя папки и модели длиннее 24 знаков, но убирает имя пользователя.

**SPEC-11 §8, добавить:**
- [ ] Папка без доступа видна в «Могло не сохраниться» с понятным пояснением, кодов и ключей без раскрытия «Подробностей» нет.
- [ ] «Предупреждения скана: N» совпадает с числом записей скана в первых двух разделах Журнала.
- [ ] Скопированный отчёт об ошибке не содержит имён пользователя и компьютера (проверка на профиле, имя папки которого отличается от имени учётной записи).

**Новые задачи:**

- [ ] **T-02-16** — `sk_core::privacy::MessageCleaner`, `clean_names`; `sk-backup` переходит на него. *Зависит:* T-02-04, T-10-10. *Готово, когда:* тесты очистки `sk-backup` проходят без изменения ожидаемых строк, тесты `clean_names` зелёные.
- [ ] **T-01-10** — `sk_engine::journal`: виды, разделы, поиск находки по пути; тексты сообщений из §4.17 (ru, en). *Зависит:* T-01-06. *Готово, когда:* тест проходит по каждой строке таблиц §4.17, у каждого ключа из них есть текст ru и en.
- [ ] **T-11-15** — Экран «Журнал»: `get_journal`, буфер, обёртка ошибок с `journal_id`, `sk://journal-changed`, §4.17, копирование для отчёта, путь назад, подтверждение перед новым сканом. Кнопки, ведущие на «Результаты» и «Настройки», подключают T-11-07 и T-11-14. *Зависит:* T-01-10, T-02-16, T-11-06.

**Изменить:**

| Задача | Что меняется |
|---|---|
| T-11-07 | «Предупреждения скана» берутся из `scan_attention`. *Зависит* также от T-11-15 |
| T-11-11 | Добавить «Предупреждения бэкапа» и записи бэкапа в Журнале. *Зависит* также от T-11-15 |
| T-11-12 | Убрать Journal: он в T-11-15 |
| T-11-13 | *Зависит* также от T-11-14 и T-11-15 |
| T-11-14 | Добавить «Открыть журнал». *Зависит* также от T-11-15 |
| T-12-09 (SPEC-12) | Проверка таблицы видов. *Зависит* также от T-01-10 |

SPEC-01, SPEC-02 и SPEC-12 уже в статусе `in-progress`, SPEC-11 остаётся `approved`.
