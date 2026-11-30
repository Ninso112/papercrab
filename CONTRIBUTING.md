# Contributing to Papercrab

Thanks for helping out! Bug reports, scanner reports, ideas, fixes and features are all welcome.

## Issues

- **Bugs:** [open an issue](https://github.com/Ninso112/papercrab/issues/new/choose) with the bug report form. Say what you did, what you expected and what happened, plus your distribution, desktop (Wayland or X11) and Papercrab's version (*Settings → Updates*, or `papercrab --version`).
- **Your scanner misbehaves?** Add the output of `scanimage -L` and `scanimage -d <device> -A`. That's exactly what Papercrab reads to find sources, color modes and resolutions, and it can become a test fixture, so the fix stays fixed.
- **Ideas:** open an issue with the feature request form.
- **Questions:** not sure something is a bug, or want to show your setup? Use [Discussions](https://github.com/Ninso112/papercrab/discussions).
- Search the open issues first: your bug or idea may already be there.

## Before you start on code

- For anything small (a bug, a typo, a scanner that isn't recognized), go ahead and open a pull request.
- For anything large (a new feature, a new dependency, a change to how something works), open an issue or comment on the existing one first. That can save you work on something that might not fit.
- If you'd like to take an issue, say so on it, so two people don't build the same thing.

## Building and checking

See [Building from source](README.md#building-from-source) for what you need. Before you open a pull request, these have to pass, as they do in CI:

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

If you changed scanning, PDFs or updates, also run the end-to-end tests. They use the real `scanimage` and `ocrmypdf` with SANE's virtual test scanner, so you don't need a scanner:

```sh
d=$(mktemp -d); echo test > "$d/dll.conf"
SANE_CONFIG_DIR=$d cargo test --locked -- --ignored
```

Then run the app and try what you changed, with a real scanner if it's about scanning. Mention what you tried in the pull request.

`papercrab --screenshot out.png` starts the app without taking focus, saves a PNG of its window and exits. CI uses it to check that the app starts; it's handy for before-and-after pictures too.

## Project layout

```
src/
  main.rs          # startup, --screenshot, --version
  archive.rs       # the searchable list of saved PDFs
  i18n.rs          # texts: t("English") looked up in locales/<code>.toml
  image_ops.rs     # straighten, trim dark borders, brightness and contrast
  import.rs        # pages from image files and PDFs
  quality.rs       # blurred, dark, cut-off pages and pages of another length
  selection.rs     # picking several pages (Ctrl+click, Shift+click)
  session.rs       # the stack kept on disk, offered again after a crash
  zoom.rs          # the zoomed view on a page in the preview
  config.rs        # TOML config, profiles
  error.rs         # ScanError / PdfError / ConfigError
  notify.rs        # desktop notifications
  outbox.rs        # printing (CUPS) and handing PDFs to the mail program
  payment.rs       # payment details and GiroCode from an invoice's text
  pdf.rs           # PDF writer, ocrmypdf, Paperless, tools check
  update.rs        # stable/nightly updates from GitHub releases
  e2e_tests.rs     # end-to-end tests against SANE's virtual scanner
  scanner/
    backend.rs     # ScannerBackend trait, Device, ScanRequest, CancelToken
    options.rs     # scanimage -A parser + heuristics
    devices.rs     # device list parser
    scanimage.rs   # SANE backend: scanimage subprocess (--batch, cancel, errors)
    escl.rs        # network scanners without a driver: eSCL over HTTP, found by mDNS
    wia.rs, wia.ps1  # Windows backend: WIA through PowerShell
    scan.rs        # scan thread, page loading
    interleave.rs  # two-pass duplex interleaving
    blank.rs       # blank page heuristic, splitting stacks at blank sheets
    buttons.rs     # the scanner's own buttons (SANE hardware options)
  ui/              # egui/eframe GUI: mod.rs, archive.rs (the archive section), palette.rs
                   # (Ctrl+K), theme, drawn icons
locales/           # one file per language: English text = translation
tests/fixtures/    # real scanimage -A outputs from several backends
linux/             # install.sh, the menu entry, package.sh, deb.sh, arch.sh (the downloads)
packaging/         # files for AUR, winget and Homebrew, written by generate.sh
windows/           # Inno Setup installer script
macos/             # Info.plist, package.sh (Papercrab.app, .dmg)
.github/           # tests and release workflows, nightly version script, issue and PR forms
```

## Writing the change

- **One pull request, one change.** A fix and an unrelated cleanup are two pull requests.
- **Keep it small.** Reuse what's already in the code before adding something new, and say in the pull request why a new dependency is needed.
- **No device-specific code.** Devices and their options are read at runtime. When a scanner isn't recognized, improve the heuristics in `src/scanner/options.rs` and add its `scanimage -A` output to `tests/fixtures/` with a test, rather than matching its name.
- **Scanner access goes through `ScannerBackend`** (`src/scanner/backend.rs`), so the GUI doesn't depend on `scanimage`.
- **Text people see goes through translations:** write it in English as `t("Scan")`, or `tf!("Page {} of {}", page, count)` with values, and add the German line to `locales/de.toml`. See [Translating Papercrab](TRANSLATING.md).
- **Every control needs a name** for screen readers: a visible label tied to it (`labelled_by`), or `named(…)` for drawn ones. `cargo test` runs the whole app without a window and fails for any control without one.
- **The window never waits.** Scanning, device search, PDFs and updates run in background threads; the UI polls for the result.
- **Tests help.** A new parser or heuristic is easier to review with a small test next to it that fails if it breaks.
- **Comments say why**, not what the next line does.

## Pull requests

- **Title:** what changes for someone using the app, with the area first, for example "Duplex: back sides stay in order after a jam". The same goes for commit messages.
- **Description:** fill in the [pull request template](.github/pull_request_template.md): what was wrong or missing, what changed and where, and what you checked. Link the issue: "Fixes #13" when the pull request fixes all of it, or "Refs #13" when it's one part.
- Reviews may ask for changes. Push them to the same branch, and reply on the comment when it's done.

## Releases

Every night that the app changed, a nightly build is published as a prerelease; the app's nightly channel installs it. A stable release is a tag `v<version>` matching `Cargo.toml`. Release notes are written from the commit subjects since the release before ([`notes.sh`](.github/scripts/notes.sh)), which is one more reason to word them for someone using the app. Commits starting with `README`, `Tests`, `CI`, `Docs`, `Format`, `Code` or `Version` are left out. See [`.github/workflows/release.yml`](.github/workflows/release.yml).

## Translations

Translations don't need Rust or a build. See [Translating Papercrab](TRANSLATING.md).

## License

By contributing, you agree that your contribution is licensed under the project's [GPL-3.0](LICENSE) license.
