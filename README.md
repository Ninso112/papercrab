<div align="center">
  <img src="assets/logo/papercrab-icon.png" alt="Papercrab app icon" width="96">
  <h1>Papercrab</h1>
  <p><strong>Scan paper stacks into clean, searchable PDFs, with any SANE scanner on Linux.</strong></p>
  <p>A slim native desktop app in Rust with egui. Feeder stacks, duplex, blank-page removal, OCR and Paperless-ngx in one window.</p>

  <p>
    <a href="https://github.com/Ninso112/papercrab/actions/workflows/tests.yml"><img src="https://img.shields.io/github/actions/workflow/status/Ninso112/papercrab/tests.yml?branch=main&style=flat-square&label=tests" alt="Tests"></a>
    <img src="https://img.shields.io/badge/platform-Linux-333?style=flat-square&logo=linux&logoColor=white" alt="Platform: Linux">
    <img src="https://img.shields.io/badge/Wayland%20%7C%20X11-333?style=flat-square" alt="Wayland and X11">
    <img src="https://img.shields.io/badge/built%20with-Rust-e5733c?style=flat-square&logo=rust&logoColor=white" alt="Built with Rust">
    <a href="LICENSE"><img src="https://img.shields.io/github/license/Ninso112/papercrab?style=flat-square&color=333" alt="License: GPL-3.0"></a>
  </p>

  <p>
    <a href="https://github.com/Ninso112/papercrab/releases/latest">Download</a> ·
    <a href="#features">Features</a> ·
    <a href="#installation">Installation</a> ·
    <a href="#usage">Usage</a> ·
    <a href="#configuration">Configuration</a> ·
    <a href="#building-from-source">Build from source</a> ·
    <a href="https://github.com/Ninso112/papercrab/issues">Issues</a>
  </p>
</div>

<p align="center">
  <img src="docs/screenshot.png" alt="Papercrab main window: scanner setup on the left, page preview on the right" width="100%">
</p>

## Why Papercrab

- **Works with your scanner, whatever it is.** Every SANE device, over USB or the network: classic backends (`brother4`, `epsonds`, `hpaio`, `fujitsu`, …) and driverless eSCL/WSD devices through `sane-airscan`. Nothing is hard-coded: devices and their options are read from the scanner at runtime.
- **Made for stacks.** Put a pile of letters in the feeder, press scan, get one PDF. Duplex works even on scanners without a duplex unit.
- **Straight into your archive.** Searchable PDFs via OCR, saved where you want or dropped into a Paperless-ngx consume folder.
- **Light and native.** No browser inside, no Electron. Scanning, OCR and device search run in the background, so the window never freezes.

## Table of contents

- [Why Papercrab](#why-papercrab)
- [Features](#features)
- [Installation](#installation)
- [Usage](#usage)
- [Configuration](#configuration)
- [Building from source](#building-from-source)
- [Notes](#notes)
- [Contributing](#contributing)
- [License](#license)
- [Acknowledgements](#acknowledgements)

## Features

**Scanning**
- **Device list with reload:** pick source, color mode and resolution. Sources (flatbed, feeder single-sided, feeder duplex) and color modes (color, grayscale, black & white) are recognized from the device's own option names, so unknown devices work too.
- **Advanced options:** every option the scanner reports is still there for anything the simple view doesn't cover.
- **Feeder stacks:** the whole stack in one go; an empty feeder ends the stack instead of failing it.
- **Duplex:** the device's real duplex source when it has one, otherwise **two passes** (fronts, then the flipped stack) that are interleaved automatically: F1, B*n*, F2, B*n*−1, …
- **Flatbed:** one page at a time, with **Another page** to keep going.
- **Stop scan** at any point: the scanner cancels cleanly and ejects the sheet.
- **Clear errors** for an empty feeder, a paper jam or a device that disappeared.

**Pages**
- **Thumbnails:** rotate, delete and reorder with drag & drop, with a large preview.
- **Remove blank pages automatically:** blank pages are only marked while scanning and left out when the PDF is made, so duplex pairs stay aligned.

**Output**
- **Save as PDF** with a file dialog, or **Send to Paperless** (consume folder; existing files are never overwritten).
- **Searchable PDF:** `img2pdf` plus optional `ocrmypdf`, in the language of your choice.
- **Correct page sizes:** each page carries its scan resolution, so an A4 page stays A4.
- **Small files:** black & white pages are stored losslessly as 1-bit images, grayscale and color as JPEG.

**Everyday**
- **Device profiles** and a **default profile**: your scanner, source, mode and resolution in one click.
- **English and German**, switchable in *Settings*.
- **Updates itself:** on the **stable** channel (tested releases) or **nightly** (a build of the newest changes), chosen in *Settings → Updates*.
- **Self-check:** on startup Papercrab looks for `scanimage`, `img2pdf` and `ocrmypdf` and tells you which package to install for anything missing (*Settings → System*).

## Installation

```sh
curl -fsSL https://raw.githubusercontent.com/Ninso112/papercrab/main/linux/install.sh | sh
```

This installs Papercrab for your user (no root) in `~/.local/lib/papercrab`, with a `papercrab` command and an app menu entry. If SANE, `img2pdf`, OCRmyPDF, the English and German text recognition data or libraries the app needs are missing, it installs them too with `pacman` or `apt` (that step asks for your password). Installed this way, Papercrab updates itself (*Settings → Updates*). To uninstall, run `~/.local/lib/papercrab/install.sh --uninstall`; your settings and profiles stay in `~/.config/papercrab`.

### Stable and nightly

The **stable** channel gets tested releases. The **nightly** channel gets a new build every night something in the app changed, so you get fixes and features days or weeks earlier, and sometimes a bug with them. Switch in *Settings → Updates*; going back to stable installs the newest release. Nightlies are on the [releases page](https://github.com/Ninso112/papercrab/releases) as prereleases.

You can also download `papercrab-<version>-linux-x86_64.tar.gz` from the [latest release](https://github.com/Ninso112/papercrab/releases/latest), extract it and run `./install.sh`. The download runs on x86-64 distributions with glibc 2.35 (Ubuntu 22.04) or newer.

<details>
<summary><b>Installing the tools by hand</b> (other distributions, or building from source)</summary>

On Arch Linux:

```bash
# SANE, including driverless network scanners (eSCL/WSD)
sudo pacman -S sane sane-airscan

# PDF and OCR (OCR is optional: without it a normal PDF is written)
sudo pacman -S img2pdf
sudo pacman -S ocrmypdf tesseract tesseract-data-eng tesseract-data-deu
```

On Debian and Ubuntu: `sudo apt install sane-utils sane-airscan img2pdf ocrmypdf tesseract-ocr-eng tesseract-ocr-deu libxkbcommon-x11-0`.

</details>

File dialogs on Wayland go through the desktop portal: `xdg-desktop-portal` with your desktop's backend (on Hyprland, `xdg-desktop-portal-hyprland`). Most desktops have it already.

### Scanner drivers

Most scanners work with what `sane` ships. Some vendors need their own backend:

| Scanner | SANE backend | Package |
| --- | --- | --- |
| Brother (e.g. DCP-L2550DN) | `brother4` | `brscan4` (AUR). Network: `brsaneconfig4 -a name=… model=… ip=…` |
| Epson (e.g. WorkForce ES-60W) | `epsonds` | included in `sane` |
| HP | `hpaio` | `hplip` |
| Fujitsu | `fujitsu` | included in `sane` |
| Driverless (eSCL/WSD) | `airscan` | `sane-airscan` |

Check what SANE sees before you start:

```bash
scanimage -L               # all devices
scanimage -d <device> -A   # options of one device
```

## Usage

1. **Scan:** pick your scanner (or a profile), choose source, color mode and resolution, and press **Scan**. For two-pass duplex, scan the fronts, flip the stack and scan again when asked.
2. **Pages:** check the thumbnails, rotate or delete pages and drag them into order.
3. **Save:** **Save as PDF**, or **Send to Paperless** to drop the PDF into your consume folder.

Save the settings you use most as a **profile** under *Profiles*, and make one the default so it is ready when the app opens.

Profiles find their scanner by **vendor and model**, not by the full SANE device name, because the USB bus and device number change between plug-ins.

## Configuration

Everything you change in the app is saved to `~/.config/papercrab/config.toml`, for example:

```toml
language = "en"            # "en" or "de"
default_profile = "Brother – Feeder – 300 dpi Grayscale"
target_dir = "/home/user/Scans"
paperless_consume_dir = "/home/user/paperless/consume"
ocr_enabled = true
ocr_language = "deu"       # Tesseract code, e.g. "eng" or "eng+deu"
filename_schema = "scan_%Y-%m-%d_%H%M%S.pdf"
remove_blank_pages = false

[[profiles]]
name = "Brother – Feeder – 300 dpi Grayscale"
device_vendor = "Brother"
device_model = "DCP-L2550DN"
device_backend = "brother4"
match_key = "brother|dcp-l2550dn"
source_value = "Automatic Document Feeder(left aligned)"
source_option_name = "source"
source_kind = "Einzug einseitig"   # stable internal key, not a display label
mode_value = "True Gray"
mode_option_name = "mode"
color_mode = "Graustufen"          # stable internal key, not a display label
resolution = 300
resolution_option_name = "resolution"
extra = []
```

## Building from source

Build dependencies on Arch Linux:

```bash
sudo pacman -S base-devel rust
sudo pacman -S wayland libxkbcommon libxkbcommon-x11 libx11 libxcb mesa
```

Then:

```bash
git clone https://github.com/Ninso112/papercrab.git
cd papercrab
cargo build --release
./target/release/papercrab
```

### Tests

The checks CI runs on every push and pull request ([`tests.yml`](.github/workflows/tests.yml)):

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

`cargo test` covers the option heuristics against real `scanimage -A` output from several backends ([`tests/fixtures`](tests/fixtures)), duplex interleaving, blank pages, PDF pages and the config.

The end-to-end tests drive the real tools: they scan from SANE's virtual `test` device through `scanimage` (flatbed, a feeder stack that runs empty, cancelling) and turn the pages into PDFs with `img2pdf` and `ocrmypdf`. They need those tools plus the German Tesseract data, and SANE's test backend switched on:

```bash
d=$(mktemp -d); echo test > "$d/dll.conf"
SANE_CONFIG_DIR=$d cargo test -- --ignored
```

`papercrab --screenshot out.png` starts the app without taking focus, draws about 120 frames, saves a PNG of the window and exits. CI uses it to check that the app starts.

### Project layout

```
src/
  main.rs          # startup, --screenshot, --version
  i18n.rs          # English/German texts: t("English", "Deutsch")
  config.rs        # TOML config, profiles
  error.rs         # ScanError / PdfError / ConfigError
  pdf.rs           # img2pdf + ocrmypdf, Paperless, tool check
  update.rs        # stable/nightly updates from GitHub releases
  e2e_tests.rs     # end-to-end tests against the SANE test device
  scanner/
    backend.rs     # ScannerBackend trait, Device, ScanRequest, CancelToken
    options.rs     # scanimage -A parser + heuristics
    devices.rs     # device list parser
    scanimage.rs   # scanimage subprocess backend (--batch, cancel, errors)
    scan.rs        # scan thread, page loading
    interleave.rs  # two-pass duplex interleaving
    blank.rs       # blank page heuristic
  ui/              # egui/eframe GUI, theme, drawn icons
tests/fixtures/    # real scanimage -A outputs from several backends
linux/             # install.sh, the menu entry, package.sh (packs the release download)
.github/           # tests and release workflows, nightly version script, issue/PR templates
```

Scanner access sits behind the `scanner::backend::ScannerBackend` trait, so the `scanimage` subprocess backend can later be replaced by libsane over FFI without touching the GUI.

## Notes

- **Blank pages** are found with a simple heuristic: it counts dark "ink" pixels inside a 5 % margin. If it misjudges your paper, the thresholds live in [`src/scanner/blank.rs`](src/scanner/blank.rs).
- **Stop scan** ends `scanimage` with SIGTERM so the device cancels and ejects the sheet; it is only killed if it is still running after 5 s.
- **Tested hardware:** feeder stacks, "feeder empty" and cancelling are tested against SANE's virtual test device and option parsing against real devices' output, but not yet with paper on every scanner. Reports from your device are welcome.
- **Only the `scanimage` backend exists today**; libsane over FFI is planned behind the same trait.

## Contributing

Found a bug, or does your scanner misbehave? [Open an issue](https://github.com/Ninso112/papercrab/issues) and include the output of `scanimage -L` and `scanimage -d <device> -A`. That output is exactly what Papercrab reads, and it can become a test fixture. Pull requests are welcome: see [Contributing to Papercrab](CONTRIBUTING.md) for how.

## License

Papercrab is licensed under [GPL-3.0](LICENSE).

## Acknowledgements

- [SANE](http://www.sane-project.org/) and [sane-airscan](https://github.com/alexpevzner/sane-airscan) for talking to the scanners.
- [img2pdf](https://gitlab.mister-muffin.de/josch/img2pdf) and [OCRmyPDF](https://github.com/ocrmypdf/OCRmyPDF) with [Tesseract](https://github.com/tesseract-ocr/tesseract) for the PDFs.
- [egui](https://github.com/emilk/egui) for the interface.
- Font: Noto Sans (SIL Open Font License, see [`assets/fonts/OFL.txt`](assets/fonts/OFL.txt)).
