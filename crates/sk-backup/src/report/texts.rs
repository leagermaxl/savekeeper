//! The texts of `report.html` that no other part of the program has. A field that is
//! missing in one language does not compile. `{{name}}` is replaced by a value.

use crate::{BackupStatus, ErrorCode, FindingStatus};

/// The texts of one language.
pub(super) struct Texts {
    pub html_lang: &'static str,
    pub title: &'static str,
    pub yes: &'static str,
    pub no: &'static str,
    /// After the first rows of a list that is complete in the manifest.
    pub more_in_manifest: &'static str,
    /// The same for a list that is not in the manifest.
    pub more: &'static str,

    pub summary: &'static str,
    pub computer: &'static str,
    pub created: &'static str,
    pub volume: &'static str,
    pub volume_value: &'static str,
    pub result: &'static str,
    pub result_complete: &'static str,
    pub result_attention: &'static str,
    pub encryption: &'static str,
    pub encrypted: &'static str,
    pub not_encrypted: &'static str,
    pub check: &'static str,
    pub check_pending: &'static str,
    pub check_off: &'static str,

    pub saved: &'static str,
    pub saved_hint: &'static str,
    pub saved_nothing: &'static str,
    pub category_total: &'static str,
    pub name: &'static str,
    pub app: &'static str,
    pub size: &'static str,
    pub files: &'static str,
    pub source: &'static str,
    pub in_backup: &'static str,
    pub state: &'static str,
    pub state_complete: &'static str,
    pub state_partial: &'static str,
    pub state_elsewhere: &'static str,

    pub attention: &'static str,
    pub attention_nothing: &'static str,
    pub not_saved: &'static str,
    pub not_saved_hint: &'static str,
    pub reason: &'static str,
    pub reason_skipped: &'static str,
    pub reason_failed: &'static str,
    pub locked: &'static str,
    pub locked_hint: &'static str,
    pub programs: &'static str,
    pub programs_unknown: &'static str,
    pub denied: &'static str,
    pub denied_hint: &'static str,
    pub cloud: &'static str,
    pub cloud_hint: &'static str,
    pub changed: &'static str,
    pub changed_hint: &'static str,
    pub warnings: &'static str,
    pub warning: &'static str,
    pub errors: &'static str,
    pub message: &'static str,
    pub whole_backup: &'static str,

    pub not_selected: &'static str,
    pub not_selected_hint: &'static str,
    pub not_selected_nothing: &'static str,
    pub category: &'static str,

    pub checklist: &'static str,
    pub checklist_hint: &'static str,
    pub checklist_file: &'static str,
    pub bitlocker: &'static str,
    pub licenses: &'static str,
    pub two_factor: &'static str,
    pub browsers: &'static str,
    pub cloud_saves: &'static str,
    pub windows: &'static str,
    pub other_device: &'static str,
    pub drivers: &'static str,

    pub technical: &'static str,
    pub version: &'static str,
    pub format: &'static str,
    pub format_zip: &'static str,
    pub format_dir: &'static str,
    pub verification: &'static str,

    /// Units of sizes from bytes on, 1024 of each make the next one.
    pub units: [&'static str; 5],
    pub decimal_separator: char,
    pub group_separator: char,

    access_denied: &'static str,
    not_found: &'static str,
    in_use: &'static str,
    io: &'static str,
    path_too_long: &'static str,
    name_invalid: &'static str,
    export_failed: &'static str,
    incomplete: &'static str,
    elevation_denied: &'static str,
    cancelled: &'static str,
    cloud_only: &'static str,
}

impl Texts {
    /// What an error code means.
    pub fn error(&self, code: ErrorCode) -> &'static str {
        match code {
            ErrorCode::AccessDenied => self.access_denied,
            ErrorCode::NotFound => self.not_found,
            ErrorCode::Locked => self.in_use,
            ErrorCode::Io => self.io,
            ErrorCode::PathTooLong => self.path_too_long,
            ErrorCode::NameInvalid => self.name_invalid,
            ErrorCode::ExportFailed => self.export_failed,
            ErrorCode::Incomplete => self.incomplete,
            ErrorCode::ElevationDenied => self.elevation_denied,
            ErrorCode::Cancelled => self.cancelled,
            ErrorCode::CloudOnly => self.cloud_only,
        }
    }

    /// Why nothing of a finding is saved.
    pub fn reason(&self, status: FindingStatus) -> &'static str {
        match status {
            FindingStatus::Skipped => self.reason_skipped,
            _ => self.reason_failed,
        }
    }

    /// The result as far as it is known before the verification.
    pub fn result(&self, status: BackupStatus, attention: bool) -> &'static str {
        if status == BackupStatus::Complete && !attention {
            self.result_complete
        } else {
            self.result_attention
        }
    }
}

pub(super) const RU: Texts = Texts {
    html_lang: "ru",
    title: "Отчёт о бэкапе SaveKeeper",
    yes: "да",
    no: "нет",
    more_in_manifest: "И ещё {{count}}. Полный список — в файле manifest.json.",
    more: "И ещё {{count}}.",

    summary: "Сводка",
    computer: "Компьютер",
    created: "Дата",
    volume: "Объём",
    volume_value: "{{size}}, файлов: {{files}}",
    result: "Результат",
    result_complete: "Всё выбранное записано.",
    result_attention: "Бэкап записан, но есть замечания: см. раздел «Требует внимания».",
    encryption: "Шифрование",
    encrypted: "Включено: готовый бэкап — файл .zip.age, который открывается только с паролем. \
                Пока он создавался, на том же диске временно лежала незашифрованная копия. \
                SaveKeeper её удаляет, но специальные программы иногда могут восстановить \
                удалённые файлы. Если рядом остался файл .zip.partial, это незашифрованная \
                копия: удалите её, когда убедитесь, что бэкап открывается.",
    not_encrypted: "Нет: файлы бэкапа может прочитать любой, у кого есть к нему доступ.",
    check: "Проверка",
    check_pending: "Включена, но выполняется уже после записи этого отчёта, поэтому результата \
                    здесь нет: он в файле manifest.json (verification). Если имя бэкапа \
                    заканчивается на .partial, бэкап не завершён или не прошёл проверку.",
    check_off: "Отключена: записанные файлы не перечитывались.",

    saved: "Сохранено",
    saved_hint: "Папки Windows в путях заменены обозначениями: {HOME} — папка пользователя, \
                 {APPDATA} — AppData\\Roaming, {LOCALAPPDATA} — AppData\\Local, {DOCUMENTS} — \
                 «Документы».",
    saved_nothing: "Ничего не сохранено.",
    category_total: "{{size}}, файлов: {{files}}",
    name: "Название",
    app: "Программа",
    size: "Размер",
    files: "Файлов",
    source: "Где было",
    in_backup: "Где в бэкапе",
    state: "Состояние",
    state_complete: "сохранено",
    state_partial: "частично",
    state_elsewhere: "сохранено в составе других находок",

    attention: "Требует внимания",
    attention_nothing: "Замечаний нет.",
    not_saved: "Не сохранено",
    not_saved_hint: "Из этих находок не сохранено ничего. Подробности — в таблицах ниже.",
    reason: "Причина",
    reason_skipped: "нечего сохранять: данных нет или экспорт недоступен",
    reason_failed: "не удалось сохранить",
    locked: "Файлы, занятые другими программами",
    locked_hint: "Эти файлы не сохранены. Закройте программы, которые их держат, и сделайте \
                  бэкап ещё раз.",
    programs: "Чем занят",
    programs_unknown: "не удалось определить",
    denied: "Экспорты, не выполненные из-за прав",
    denied_hint: "Для них нужны права администратора. Сделайте бэкап ещё раз и подтвердите \
                  запрос Windows.",
    cloud: "Файлы, которые есть только в облаке",
    cloud_hint: "Не скачивались и не сохранены: {{files}}, общий размер {{size}}. Убедитесь, что \
                 они доступны в облаке, или сделайте их доступными на этом компьютере и \
                 повторите бэкап. Список файлов — в manifest.json.",
    changed: "Файлы, изменившиеся во время копирования",
    changed_hint: "Они сохранены, но копия может быть повреждена. Закройте игру или программу, \
                   которая в них пишет, и сделайте бэкап ещё раз.",
    warnings: "Предупреждения системных экспортов",
    warning: "Предупреждение",
    errors: "Ошибки",
    message: "Сообщение",
    whole_backup: "весь бэкап",

    not_selected: "Не выбрано, но найдено",
    not_selected_hint: "SaveKeeper предлагал это сохранить, но выбор был снят. В бэкапе этого нет.",
    not_selected_nothing: "Всё, что SaveKeeper предлагал сохранить, было выбрано.",
    category: "Категория",

    checklist: "Чек-лист перед переустановкой",
    checklist_hint: "Это не сохраняется файлами. Пройдите по списку до переустановки системы. \
                     Отметки в этом файле не запоминаются: список можно распечатать.",
    checklist_file: "Список с учётом программ этого компьютера — в файле бэкапа \
                     system/checklist/checklist.md.",
    bitlocker: "Ключи восстановления BitLocker: если диск зашифрован или вы в этом не уверены, \
                проверьте, что ключ есть в аккаунте Microsoft \
                (account.microsoft.com/devices/recoverykey), или сохраните его отдельно.",
    licenses: "Лицензии и ключи программ (Office, JetBrains, Adobe, игры вне лаунчеров): \
               проверьте, что можете войти в аккаунты, и деактивируйте лицензии там, где число \
               активаций ограничено.",
    two_factor: "Двухфакторная аутентификация: сохраните коды восстановления и перенесите \
                 аутентификатор (Google Authenticator, Microsoft Authenticator). Храните их не \
                 на этом компьютере.",
    browsers: "Браузеры: синхронизация включена (Chrome, Edge, Firefox), пароли есть в облаке \
               или экспортированы в менеджер паролей.",
    cloud_saves: "Облачные сохранения игр: игры закрыты, Steam Cloud и другие лаунчеры закончили \
                  синхронизацию.",
    windows: "Windows: выйдите из программы предварительной оценки (Windows Insider), если \
              участвуете в ней, и проверьте, как привязана цифровая лицензия к учётной записи \
              Microsoft. Если компьютер меняет владельца, отвяжите её.",
    other_device: "Бэкап открывается на другом устройстве.",
    drivers: "Драйверы: в этот бэкап они не экспортированы. Заранее скачайте драйвер сетевой \
              карты или Wi-Fi, иначе после переустановки может не быть интернета.",

    technical: "Технические детали",
    version: "Версия SaveKeeper",
    format: "Формат",
    format_zip: "zip-архив",
    format_dir: "папка",
    verification: "Проверка включена",

    units: ["Б", "КБ", "МБ", "ГБ", "ТБ"],
    decimal_separator: ',',
    group_separator: '\u{a0}',

    access_denied: "нет доступа",
    not_found: "не найдено",
    in_use: "занято другой программой",
    io: "ошибка чтения или записи",
    path_too_long: "слишком длинный путь",
    name_invalid: "недопустимое имя",
    export_failed: "экспорт не выполнен",
    incomplete: "сохранено не полностью",
    elevation_denied: "нет прав администратора",
    cancelled: "отменено",
    cloud_only: "есть только в облаке",
};

pub(super) const EN: Texts = Texts {
    html_lang: "en",
    title: "SaveKeeper backup report",
    yes: "yes",
    no: "no",
    more_in_manifest: "And {{count}} more. The full list is in the file manifest.json.",
    more: "And {{count}} more.",

    summary: "Summary",
    computer: "Computer",
    created: "Date",
    volume: "Volume",
    volume_value: "{{size}}, files: {{files}}",
    result: "Result",
    result_complete: "Everything selected is written.",
    result_attention: "The backup is written, but see the section “Needs attention”.",
    encryption: "Encryption",
    encrypted: "On: the finished backup is a .zip.age file that opens only with the passphrase. \
                While it was made, an unencrypted copy was on the same drive for a while. \
                SaveKeeper deletes it, but special programs can sometimes recover deleted \
                files. If there still is a .zip.partial file next to the backup, it is the \
                unencrypted copy: delete it once you have checked that the backup opens.",
    not_encrypted: "Off: anyone who has access to the backup can read its files.",
    check: "Verification",
    check_pending: "On, but it runs after this report is written, so the result is not here: it \
                    is in the file manifest.json (verification). If the name of the backup ends \
                    in .partial, the backup is not finished or did not pass the verification.",
    check_off: "Off: the written files were not read back.",

    saved: "Saved",
    saved_hint: "Windows folders in the paths are replaced by short names: {HOME} is the user \
                 folder, {APPDATA} is AppData\\Roaming, {LOCALAPPDATA} is AppData\\Local, \
                 {DOCUMENTS} is Documents.",
    saved_nothing: "Nothing is saved.",
    category_total: "{{size}}, files: {{files}}",
    name: "Name",
    app: "Program",
    size: "Size",
    files: "Files",
    source: "Where it was",
    in_backup: "Where in the backup",
    state: "State",
    state_complete: "saved",
    state_partial: "partly saved",
    state_elsewhere: "saved as a part of other findings",

    attention: "Needs attention",
    attention_nothing: "Nothing needs attention.",
    not_saved: "Not saved",
    not_saved_hint: "Nothing of these findings is saved. Details are in the tables below.",
    reason: "Reason",
    reason_skipped: "nothing to save: there is no data or the export is not available",
    reason_failed: "could not be saved",
    locked: "Files in use by other programs",
    locked_hint: "These files are not saved. Close the programs that hold them and make the \
                  backup again.",
    programs: "Used by",
    programs_unknown: "could not be determined",
    denied: "Exports not made for lack of rights",
    denied_hint: "They need administrator rights. Make the backup again and confirm the prompt \
                  of Windows.",
    cloud: "Files that are only in the cloud",
    cloud_hint: "Not downloaded and not saved: {{files}}, {{size}} in total. Check that they are \
                 available in the cloud, or make them available on this computer and repeat the \
                 backup. The files are listed in manifest.json.",
    changed: "Files that changed while they were copied",
    changed_hint: "They are saved, but the copy may be damaged. Close the game or program that \
                   writes to them and make the backup again.",
    warnings: "Warnings of system exports",
    warning: "Warning",
    errors: "Errors",
    message: "Message",
    whole_backup: "the whole backup",

    not_selected: "Found but not selected",
    not_selected_hint: "SaveKeeper suggested saving this, but it was deselected. It is not in the \
                        backup.",
    not_selected_nothing: "Everything SaveKeeper suggested saving was selected.",
    category: "Category",

    checklist: "Checklist before reinstalling",
    checklist_hint: "This is not saved as files. Go through the list before you reinstall the \
                     system. This file does not remember the marks: you can print the list.",
    checklist_file: "A list for the programs of this computer is in the file \
                     system/checklist/checklist.md of the backup.",
    bitlocker: "BitLocker recovery keys: if a drive is encrypted, or you are not sure, check \
                that the key is in your Microsoft account \
                (account.microsoft.com/devices/recoverykey), or save it separately.",
    licenses: "Licenses and keys of programs (Office, JetBrains, Adobe, games outside of \
               launchers): check that you can sign in to the accounts, and deactivate the \
               licenses that have a limited number of activations.",
    two_factor: "Two-factor authentication: save the recovery codes and move the authenticator \
                 (Google Authenticator, Microsoft Authenticator). Do not keep them on this \
                 computer.",
    browsers: "Browsers: synchronization is on (Chrome, Edge, Firefox), and the passwords are in \
               the cloud or exported to a password manager.",
    cloud_saves: "Cloud saves of games: the games are closed, and Steam Cloud and other \
                  launchers have finished synchronizing.",
    windows: "Windows: leave the Windows Insider program if you are in it, and check how the \
              digital license is linked to your Microsoft account. Unlink it if the computer \
              gets a new owner.",
    other_device: "The backup opens on another device.",
    drivers: "Drivers: they are not exported into this backup. Download the driver of the \
              network card or Wi-Fi in advance, or there may be no internet after the \
              reinstallation.",

    technical: "Technical details",
    version: "SaveKeeper version",
    format: "Format",
    format_zip: "zip archive",
    format_dir: "folder",
    verification: "Verification is on",

    units: ["B", "KB", "MB", "GB", "TB"],
    decimal_separator: '.',
    group_separator: ',',

    access_denied: "access denied",
    not_found: "not found",
    in_use: "used by another program",
    io: "read or write error",
    path_too_long: "the path is too long",
    name_invalid: "invalid name",
    export_failed: "the export failed",
    incomplete: "saved incompletely",
    elevation_denied: "no administrator rights",
    cancelled: "cancelled",
    cloud_only: "only in the cloud",
};
