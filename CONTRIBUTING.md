# Contributing to Papercrab

Thanks for helping out! Bug reports, scanner reports, ideas, fixes and features are all welcome.

## Issues

- **Bugs:** [open an issue](https://github.com/Ninso112/papercrab/issues/new/choose) with the bug report form. Say what you did, what you expected and what happened, plus your distribution, desktop (Wayland or X11) and Papercrab's version (*Settings → Updates*, or `papercrab --version`).
- **Your scanner misbehaves?** Add the output of `scanimage -L` and `scanimage -d <device> -A`. That's exactly what Papercrab reads to find sources, color modes and resolutions, and it can become a test fixture, so the fix stays fixed.
- **Ideas:** open an issue with the feature request form.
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

If you changed scanning, PDFs or updates, also run the end-to-end tests. They use the real `scanimage`, `img2pdf` and `ocrmypdf` with SANE's virtual test scanner, so you don't need a scanner:

```sh
d=$(mktemp -d); echo test > "$d/dll.conf"
SANE_CONFIG_DIR=$d cargo test --locked -- --ignored
```

Then run the app and try what you changed, with a real scanner if it's about scanning. Mention what you tried in the pull request.

## Writing the change

- **One pull request, one change.** A fix and an unrelated cleanup are two pull requests.
- **Keep it small.** Reuse what's already in the code before adding something new, and say in the pull request why a new dependency is needed.
- **No device-specific code.** Devices and their options are read at runtime. When a scanner isn't recognized, improve the heuristics in `src/scanner/options.rs` and add its `scanimage -A` output to `tests/fixtures/` with a test, rather than matching its name.
- **Scanner access goes through `ScannerBackend`** (`src/scanner/backend.rs`), so the GUI doesn't depend on `scanimage`.
- **Text people see comes in both languages:** `t("English", "Deutsch")`, or `tf!` with placeholders.
- **The window never waits.** Scanning, device search, PDFs and updates run in background threads; the UI polls for the result.
- **Tests help.** A new parser or heuristic is easier to review with a small test next to it that fails if it breaks.
- **Comments say why**, not what the next line does.

## Pull requests

- **Title:** what changes for someone using the app, with the area first, for example "Duplex: back sides stay in order after a jam". The same goes for commit messages.
- **Description:** fill in the [pull request template](.github/pull_request_template.md): what was wrong or missing, what changed and where, and what you checked. Link the issue: "Fixes #13" when the pull request fixes all of it, or "Refs #13" when it's one part.
- Reviews may ask for changes. Push them to the same branch, and reply on the comment when it's done.

## Releases

Every night that the app changed, a nightly build is published as a prerelease; the app's nightly channel installs it. A stable release is a tag `v<version>` matching `Cargo.toml`. See [`.github/workflows/release.yml`](.github/workflows/release.yml).

## License

By contributing, you agree that your contribution is licensed under the project's [GPL-3.0](LICENSE) license.
