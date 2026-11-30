//! Two UI languages: English (default) and German.
//!
//! Every user-facing text is written in place as `t("English", "Deutsch")`, or with
//! `tf!("{} pages", "{} Seiten", n)` when it needs values (positional `{}` only).

use std::sync::atomic::{AtomicBool, Ordering};

static GERMAN: AtomicBool = AtomicBool::new(false);

/// Config value for the language: "en" (default) or "de".
pub fn set_language(code: &str) {
    GERMAN.store(code.eq_ignore_ascii_case("de"), Ordering::Relaxed);
}

pub fn is_german() -> bool {
    GERMAN.load(Ordering::Relaxed)
}

pub fn t(en: &'static str, de: &'static str) -> &'static str {
    if is_german() {
        de
    } else {
        en
    }
}

/// `format!` in the current language.
#[macro_export]
macro_rules! tf {
    ($en:literal, $de:literal $(, $arg:expr)* $(,)?) => {
        if $crate::i18n::is_german() {
            format!($de $(, $arg)*)
        } else {
            format!($en $(, $arg)*)
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_language() {
        set_language("de");
        assert_eq!(t("Pages", "Seiten"), "Seiten");
        assert_eq!(tf!("{} pages", "{} Seiten", 3), "3 Seiten");
        set_language("en");
        assert_eq!(t("Pages", "Seiten"), "Pages");
        assert_eq!(tf!("{} pages", "{} Seiten", 3), "3 pages");
    }
}
