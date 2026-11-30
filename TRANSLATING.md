# Translating Papercrab

Papercrab's texts are written in English in the source. Every other language is one file in [`locales/`](locales), named after its language code: `de.toml` is German. You don't need Rust or a build to translate, only a text editor.

## Adding a language

1. Copy [`locales/de.toml`](locales/de.toml) to `locales/<code>.toml`, with your language's two-letter code (`fr`, `es`, `it`, …).
2. Set `_language` to the language's own name, as it should appear in *Settings → Language* (`Français`, not `French`).
3. Replace the German text on the right of each line with yours. The left side is the English text and stays as it is: it's how the app finds the line.
4. Open a pull request. That's all: the app picks up every file in `locales/` when it is built.

```toml
_language = "Français"

"Scan" = "Numériser"
"Page {} of {}" = "Page {} sur {}"
```

## Rules

- **`{}` stands for a value**, a number or a name. Keep as many as the English text has, in the same order.
- **Leave out what you're unsure of.** A line that's missing is shown in English, so a partial translation is fine and welcome.
- **Keep it short** where the English is short: button and label texts have little room.
- Lines the app no longer has need to go, and `cargo test` says which. If you can't run it, the tests on your pull request will.

## Fixing a translation

Edit the line in the language's file and open a pull request. For German, the test also checks that no text is missing; other languages may lag behind.

## For developers

Write new texts in English in place, as `t("Scan")`, or `tf!("Page {} of {}", page, count)` with values. Then add the German line to `locales/de.toml`; `cargo test` fails until it's there, and when a line there is no longer used.
