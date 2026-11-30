//! The interface's languages. English is written in the source, in place: `t("Scan")`, or
//! `tf!("{} pages", n)` when the text carries values (each `{}` takes the next one). Every
//! other language is a file `locales/<code>.toml` that maps the English text to its
//! translation; all of them are built into the app (build.rs). A text a language doesn't
//! have is shown in English. See TRANSLATING.md.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

// const LOCALES: &[(&str, &str)]: each file's code and content.
include!(concat!(env!("OUT_DIR"), "/locales.rs"));

/// The key in a language file that holds the language's own name ("Deutsch").
const NAME_KEY: &str = "_language";

struct Locale {
    code: &'static str,
    name: &'static str,
    texts: HashMap<&'static str, &'static str>,
}

/// Index into `locales()` plus one; 0 is English.
static CURRENT: AtomicUsize = AtomicUsize::new(0);

fn parse(code: &'static str, file: &str) -> Locale {
    let table: toml::Table = toml::from_str(file)
        .unwrap_or_else(|e| panic!("locales/{code}.toml is not valid TOML: {e}"));
    // Kept for the whole run, so texts can be handed out as `&'static str`.
    let keep = |s: &str| -> &'static str { Box::leak(s.to_owned().into_boxed_str()) };
    let mut name = code;
    let mut texts = HashMap::new();
    for (key, value) in &table {
        let Some(value) = value.as_str() else {
            continue;
        };
        if key == NAME_KEY {
            name = keep(value);
        } else {
            texts.insert(keep(key), keep(value));
        }
    }
    Locale { code, name, texts }
}

fn locales() -> &'static [Locale] {
    static PARSED: OnceLock<Vec<Locale>> = OnceLock::new();
    PARSED.get_or_init(|| {
        LOCALES
            .iter()
            .map(|(code, file)| parse(code, file))
            .collect()
    })
}

/// Every language the app has: its code (as stored in the config) and its own name.
pub fn languages() -> Vec<(&'static str, &'static str)> {
    std::iter::once(("en", "English"))
        .chain(locales().iter().map(|l| (l.code, l.name)))
        .collect()
}

/// Switches to the language with this code; English for a code the app doesn't have.
pub fn set_language(code: &str) {
    let index = locales()
        .iter()
        .position(|l| l.code.eq_ignore_ascii_case(code))
        .map_or(0, |i| i + 1);
    CURRENT.store(index, Ordering::Relaxed);
}

/// The text in the current language.
pub fn t(english: &'static str) -> &'static str {
    match CURRENT.load(Ordering::Relaxed) {
        0 => english,
        i => locales()[i - 1]
            .texts
            .get(english)
            .copied()
            .unwrap_or(english),
    }
}

/// `template` with each `{}` replaced by the next of `values`.
pub fn fill(template: &str, values: &[&dyn Display]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut values = values.iter();
    let mut rest = template;
    while let Some(at) = rest.find("{}") {
        out.push_str(&rest[..at]);
        match values.next() {
            Some(value) => out.push_str(&value.to_string()),
            None => out.push_str("{}"),
        }
        rest = &rest[at + 2..];
    }
    out.push_str(rest);
    out
}

/// A text with values in the current language: `tf!("Page {} of {}", 2, 7)`.
#[macro_export]
macro_rules! tf {
    ($english:literal $(, $value:expr)* $(,)?) => {
        $crate::i18n::fill(
            $crate::i18n::t($english),
            &[$(&$value as &dyn std::fmt::Display),*],
        )
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_language() {
        set_language("de");
        assert_eq!(t("Pages"), "Seiten");
        assert_eq!(tf!("Page {} of {}", 2, 7), "Seite 2 von 7");
        // A text no file has stays English.
        assert_eq!(t("not a text of the app"), "not a text of the app");
        set_language("xx");
        assert_eq!(t("Pages"), "Pages");
        set_language("en");
        assert_eq!(tf!("Page {} of {}", 2, 7), "Page 2 of 7");
        assert!(languages().contains(&("de", "Deutsch")));
        assert_eq!(languages()[0], ("en", "English"));
    }

    #[test]
    fn values_fill_the_placeholders_in_order() {
        assert_eq!(fill("{} of {}", &[&1, &"two"]), "1 of two");
        assert_eq!(fill("no values", &[]), "no values");
        assert_eq!(fill("{} and {}", &[&1]), "1 and {}");
    }

    /// The English texts in a Rust source: the first string literal of each `t(` and `tf!(`.
    fn texts_in(source: &str) -> Vec<String> {
        let bytes = source.as_bytes();
        let mut texts = Vec::new();
        for (start, call) in source
            .match_indices("t(")
            .chain(source.match_indices("tf!("))
        {
            let name_start = if call == "t(" { start } else { start + 2 };
            // `t` on its own, not the end of another name (`get(`, `set(`).
            let before = source[..name_start.min(start)].chars().next_back();
            if call == "t(" && before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '!') {
                continue;
            }
            if call == "tf!(" && before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                continue;
            }
            let mut i = start + call.len();
            while bytes.get(i).is_some_and(|b| b.is_ascii_whitespace()) {
                i += 1;
            }
            if bytes.get(i) != Some(&b'"') {
                continue;
            }
            let mut text = String::new();
            let mut chars = source[i + 1..].chars();
            while let Some(c) = chars.next() {
                match c {
                    '"' => break,
                    '\\' => match chars.next() {
                        Some('n') => text.push('\n'),
                        Some('\n') => {
                            // A line continuation: the next line's indentation is skipped.
                            let rest = chars.as_str().trim_start();
                            chars = rest.chars();
                        }
                        Some(other) => text.push(other),
                        None => break,
                    },
                    c => text.push(c),
                }
            }
            texts.push(text);
        }
        texts
    }

    fn source_texts() -> std::collections::BTreeSet<String> {
        fn visit(dir: &std::path::Path, texts: &mut std::collections::BTreeSet<String>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    visit(&path, texts);
                } else if path.extension().is_some_and(|e| e == "rs")
                    && path.file_name().is_some_and(|n| n != "i18n.rs")
                {
                    texts.extend(texts_in(&std::fs::read_to_string(&path).unwrap()));
                }
            }
        }
        let mut texts = Default::default();
        visit(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut texts,
        );
        texts
    }

    /// Language files stay in step with the source: no text that the app no longer has, the
    /// same number of `{}` as the English text, and German (kept by the maintainer) complete.
    #[test]
    fn language_files_match_the_source() {
        let source = source_texts();
        assert!(source.len() > 100, "found only {} texts", source.len());
        let mut problems = Vec::new();
        for locale in locales() {
            for (english, translated) in &locale.texts {
                if !source.contains(*english) {
                    problems.push(format!(
                        "{}: no longer in the app: {english:?}",
                        locale.code
                    ));
                } else if english.matches("{}").count() != translated.matches("{}").count() {
                    problems.push(format!(
                        "{}: wrong number of {{}}: {english:?}",
                        locale.code
                    ));
                }
            }
            if locale.code == "de" {
                for english in &source {
                    if !locale.texts.contains_key(english.as_str()) {
                        problems.push(format!("de: not translated: {english:?}"));
                    }
                }
            }
        }
        assert!(problems.is_empty(), "\n{}", problems.join("\n"));
    }
}
