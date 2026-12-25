//! Language of the report; numbers, sizes and dates in it.

use sk_core::config::UiLanguage;
use sk_core::env::Environment;
use time::{OffsetDateTime, UtcOffset};

use super::texts::{Texts, EN, RU};

/// Longest text of a cell, in characters: output of a program may be of any length.
const MAX_CHARS: usize = 1000;

/// Language of the report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lang {
    Ru,
    En,
}

impl Lang {
    /// The language of the UI; `Auto` is Russian on a Russian Windows, else English.
    pub fn new(language: UiLanguage, env: &Environment) -> Self {
        let windows = env.os.ui_language.split(['-', '_']).next();
        match language {
            UiLanguage::Ru => Self::Ru,
            UiLanguage::En => Self::En,
            UiLanguage::Auto if windows.is_some_and(|l| l.eq_ignore_ascii_case("ru")) => Self::Ru,
            UiLanguage::Auto => Self::En,
        }
    }

    pub(super) fn texts(self) -> &'static Texts {
        match self {
            Self::Ru => &RU,
            Self::En => &EN,
        }
    }
}

/// `12,345`.
pub(super) fn number(n: u64, t: &Texts) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(t.group_separator);
        }
        out.push(digit);
    }
    out
}

/// `1.5 GB`: binary units, at most one decimal.
pub(super) fn size(bytes: u64, t: &Texts) -> String {
    // In tenths of the unit.
    let mut tenths = u128::from(bytes) * 10;
    let mut divisor = 1;
    let mut unit = t.units[0];
    for next in &t.units[1..] {
        if tenths < 1024 * 10 {
            break;
        }
        divisor *= 1024;
        unit = next;
        tenths = (u128::from(bytes) * 10 + divisor / 2) / divisor;
    }
    let whole = number(u64::try_from(tenths / 10).unwrap_or(u64::MAX), t);
    match tenths % 10 {
        0 => format!("{whole}\u{a0}{unit}"),
        tenth => format!("{whole}{}{tenth}\u{a0}{unit}", t.decimal_separator),
    }
}

/// `2026-09-28 17:30 (UTC+03:00)`.
pub(super) fn date(at: OffsetDateTime, offset: UtcOffset) -> String {
    let at = at.to_offset(offset);
    let (hours, minutes, _) = offset.as_hms();
    let sign = if offset.is_negative() { '-' } else { '+' };
    format!(
        "{}-{:02}-{:02} {:02}:{:02} (UTC{sign}{:02}:{:02})",
        at.year(),
        u8::from(at.month()),
        at.day(),
        at.hour(),
        at.minute(),
        hours.unsigned_abs(),
        minutes.unsigned_abs(),
    )
}

/// `text` for a cell: not longer than [`MAX_CHARS`] and without the characters that are not
/// allowed in HTML. The template escapes the rest.
pub(super) fn cell(text: &str) -> String {
    let allowed = |c: char| {
        let code = u32::from(c);
        let noncharacter = (0xfdd0..=0xfdef).contains(&code) || code & 0xfffe == 0xfffe;
        !noncharacter && (!c.is_control() || matches!(c, '\n' | '\t'))
    };
    let mut chars = text.chars().filter(|c| *c != '\r');
    let mut out: String = chars
        .by_ref()
        .take(MAX_CHARS)
        .map(|c| {
            if allowed(c) {
                c
            } else {
                char::REPLACEMENT_CHARACTER
            }
        })
        .collect();
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use time::macros::{datetime, offset};

    use super::*;

    #[test]
    fn language_follows_the_ui() {
        let mut env = Environment::fake(Path::new("/pc"));
        for (windows, lang) in [("ru-RU", Lang::Ru), ("RU", Lang::Ru), ("rue-X", Lang::En)] {
            env.os.ui_language = windows.to_owned();
            assert_eq!(Lang::new(UiLanguage::Auto, &env), lang);
            assert_eq!(Lang::new(UiLanguage::Ru, &env), Lang::Ru);
            assert_eq!(Lang::new(UiLanguage::En, &env), Lang::En);
        }
    }

    #[test]
    fn numbers_and_sizes() {
        for (n, text) in [
            (0, "0"),
            (999, "999"),
            (1000, "1,000"),
            (1_234_567, "1,234,567"),
        ] {
            assert_eq!(number(n, &EN), text);
        }
        for (bytes, text) in [
            (0, "0 B"),
            (1023, "1,023 B"),
            (1024, "1 KB"),
            (1536, "1.5 KB"),
            (1024 * 1024 - 1, "1 MB"),
            (3_221_225_472, "3 GB"),
            (u64::MAX, "16,777,216 TB"),
        ] {
            assert_eq!(size(bytes, &EN).replace('\u{a0}', " "), text);
        }
        assert_eq!(size(1_610_612_736, &RU), "1,5\u{a0}ГБ");
    }

    #[test]
    fn dates_are_local() {
        let at = datetime!(2026-09-28 22:30 UTC);
        assert_eq!(date(at, offset!(+3)), "2026-09-29 01:30 (UTC+03:00)");
        assert_eq!(date(at, offset!(-3:30)), "2026-09-28 19:00 (UTC-03:30)");
    }

    #[test]
    fn cells_are_short_and_have_no_control_characters() {
        assert_eq!(
            cell("a\r\nb\u{0}\u{1b}\u{85}\u{ffff}"),
            "a\nb\u{fffd}\u{fffd}\u{fffd}\u{fffd}"
        );
        assert_eq!(cell(&"я".repeat(1000)).chars().count(), 1000);
        assert!(cell(&"я".repeat(1001)).ends_with("я…"));
    }
}
