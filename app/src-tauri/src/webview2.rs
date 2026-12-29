//! WebView2 is looked for before the window is created, and native dialogs tell about the
//! problems: without it there is no page to show them (SPEC-14 §4.3).

use sk_core::config::UiLanguage;
use sk_core::win::dialog::{self, Icon};

/// Evergreen Bootstrapper of Microsoft (SPEC-14 FR-14-03).
const DOWNLOAD: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";

/// The oldest version of WebView2 the page is made for.
const MIN_MAJOR: u32 = 110;

const TITLE: &str = "SaveKeeper";

/// WebView2 that can open the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Webview {
    /// New enough, or its version is not a number.
    Current,
    /// Older than 110: the window may look or work wrong.
    Old {
        /// Its version.
        version: String,
    },
}

/// There is no WebView2, so there can be no window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Missing {
    /// For the log.
    pub reason: String,
}

/// Language of the native dialogs: the page and its texts are not there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    /// Russian.
    Ru,
    /// English, for every other language of Windows.
    En,
}

impl Lang {
    /// From the language of Windows, e.g. `ru-RU`.
    pub fn new(ui_language: &str) -> Self {
        let language = ui_language.split(['-', '_']).next().unwrap_or_default();
        if language.eq_ignore_ascii_case("ru") {
            Self::Ru
        } else {
            Self::En
        }
    }

    /// The language of the settings; `windows` is the one of Windows.
    pub fn chosen(setting: UiLanguage, windows: Self) -> Self {
        match setting {
            UiLanguage::Auto => windows,
            UiLanguage::Ru => Self::Ru,
            UiLanguage::En => Self::En,
        }
    }
}

/// Looks for WebView2. Shows nothing.
pub fn ensure_available() -> Result<Webview, Missing> {
    if cfg!(windows) {
        judge(tauri::webview_version().map_err(|error| error.to_string()))
    } else {
        // Another web view with other versions (development only).
        Ok(Webview::Current)
    }
}

fn judge(found: Result<String, String>) -> Result<Webview, Missing> {
    let version = found.map_err(|reason| Missing { reason })?;
    if version.trim().is_empty() {
        let reason = "the version is empty".to_owned();
        return Err(Missing { reason });
    }
    // `109.0.1518.140`, preview versions end with a word.
    let major = version.split('.').next().map(str::parse::<u32>);
    match major {
        Some(Ok(major)) if major < MIN_MAJOR => Ok(Webview::Old { version }),
        _ => Ok(Webview::Current),
    }
}

/// Tells that the window cannot be opened, and opens the download page if the user wants.
pub fn show_missing_dialog(lang: Lang) {
    let shown = dialog::question(TITLE, &missing_text(lang), Icon::Error).and_then(|open| {
        if open {
            dialog::open_page(DOWNLOAD)
        } else {
            Ok(())
        }
    });
    if let Err(error) = shown {
        tracing::error!(%error, "the dialog about WebView2 failed");
    }
}

/// Warns that the window may work wrong.
pub fn show_old_dialog(version: &str, lang: Lang) {
    if let Err(error) = dialog::message(TITLE, &old_text(version, lang), Icon::Warning) {
        tracing::error!(%error, "the dialog about WebView2 failed");
    }
}

fn missing_text(lang: Lang) -> String {
    match lang {
        Lang::Ru => format!(
            "Не найден компонент Microsoft Edge WebView2 Runtime. Без него SaveKeeper не может \
             открыть окно.\n\n\
             Скачайте WebView2 с сайта Microsoft, установите его и запустите SaveKeeper снова:\n\
             {DOWNLOAD}\n\n\
             Без WebView2 работает версия для командной строки — savekeeper-cli.exe.\n\n\
             Открыть страницу загрузки?"
        ),
        Lang::En => format!(
            "Microsoft Edge WebView2 Runtime was not found. SaveKeeper cannot open its window \
             without it.\n\n\
             Download WebView2 from Microsoft, install it and start SaveKeeper again:\n\
             {DOWNLOAD}\n\n\
             The command-line version, savekeeper-cli.exe, works without WebView2.\n\n\
             Open the download page?"
        ),
    }
}

fn old_text(version: &str, lang: Lang) -> String {
    match lang {
        Lang::Ru => format!(
            "Установлена старая версия Microsoft Edge WebView2 Runtime: {version}. Для SaveKeeper \
             нужна версия {MIN_MAJOR} или новее.\n\n\
             Программа запустится, но окно может работать неправильно. Обновить WebView2 можно \
             здесь:\n\
             {DOWNLOAD}\n\n\
             Без WebView2 работает версия для командной строки — savekeeper-cli.exe."
        ),
        Lang::En => format!(
            "Microsoft Edge WebView2 Runtime is out of date: {version}. SaveKeeper needs version \
             {MIN_MAJOR} or later.\n\n\
             The program will start, but its window may not work correctly. You can update \
             WebView2 here:\n\
             {DOWNLOAD}\n\n\
             The command-line version, savekeeper-cli.exe, works without WebView2."
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_decides() {
        let judged = |version: &str| judge(Ok(version.to_owned()));
        for version in ["110.0.1587.40", "143.0.3650.96", "121.0.2277.4 beta", "x"] {
            assert_eq!(judged(version), Ok(Webview::Current), "{version}");
        }
        for version in ["109.0.1518.140", "94.0.992.31 dev"] {
            let old = Webview::Old {
                version: version.to_owned(),
            };
            assert_eq!(judged(version), Ok(old), "{version}");
        }
        for version in ["", " "] {
            assert!(judged(version).is_err(), "{version:?}");
        }
        let missing = judge(Err("not found".to_owned())).unwrap_err();
        assert_eq!(missing.reason, "not found");
    }

    /// The real check: WebView2 is on every computer that runs the tests.
    #[cfg(windows)]
    #[test]
    fn this_computer_has_webview2() {
        assert!(ensure_available().is_ok());
    }

    #[test]
    fn language_of_the_dialogs() {
        for (windows, lang) in [
            ("ru-RU", Lang::Ru),
            ("ru", Lang::Ru),
            ("en-US", Lang::En),
            ("uk-UA", Lang::En),
            ("rup-RO", Lang::En),
            ("", Lang::En),
        ] {
            assert_eq!(Lang::new(windows), lang, "{windows}");
        }
        for windows in [Lang::Ru, Lang::En] {
            assert_eq!(Lang::chosen(UiLanguage::Auto, windows), windows);
            assert_eq!(Lang::chosen(UiLanguage::Ru, windows), Lang::Ru);
            assert_eq!(Lang::chosen(UiLanguage::En, windows), Lang::En);
        }
    }

    #[test]
    fn texts_name_the_page_and_the_other_program() {
        for lang in [Lang::Ru, Lang::En] {
            let missing = missing_text(lang);
            let old = old_text("109.0.1518.140", lang);
            for text in [&missing, &old] {
                assert!(text.contains(DOWNLOAD), "{text}");
                assert!(text.contains("savekeeper-cli.exe"), "{text}");
                assert!(!text.contains("  "), "{text}");
                let russian = text.contains("Для") || text.contains("Без");
                assert_eq!(russian, lang == Lang::Ru, "{text}");
            }
            assert!(missing.ends_with('?'), "the buttons are Yes and No");
            assert!(old.contains("109.0.1518.140") && old.contains("110"));
        }
    }
}
