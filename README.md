# Papercrab

![Papercrab](assets/logo/papercrab-banner.png)

A slim, generic **document scanning app** for Linux (Arch, **Wayland/Hyprland** and X11),
written in **Rust** with **egui/eframe**. The interface is available in **English** (default)
and **German**.

![Papercrab main window](docs/screenshot.png)

Papercrab works with **any SANE-compatible scanner**, over USB or the network: classic backends
(`brother4`, `epsonds`, `hpaio`, `fujitsu`, …) and driverless devices through `sane-airscan`
(eSCL/WSD). **Nothing is hard-coded**: devices and their options are discovered at runtime with
`scanimage -f` (the same list as `scanimage -L`, with vendor and model cleanly separated) and
`scanimage -d <device> -A`. Scanner access sits behind the `scanner::backend::ScannerBackend`
trait, so the `scanimage` subprocess backend can later be replaced by libsane over FFI without
touching the GUI.

## Features

- **Device list** with reload; pick source, color mode and resolution.
- **Abstraction layer**: source types are detected heuristically (flatbed, feeder single-sided,
  feeder duplex), and so are color modes (color, grayscale, black & white). Every original
  scanner option is still available under **Advanced options**, so unknown devices are fully
  usable.
- **Feeder stacks** (`scanimage --batch`) into a temporary folder.
- **Duplex**: uses the device's real duplex source when there is one; otherwise **two passes**
  with automatic **interleaving** (F1, Bn, F2, Bn-1, …).
- **Flatbed**: one page at a time, plus **Another page**.
- **Thumbnails**: rotate, delete, reorder with **drag & drop**, large preview.
- **Remove blank pages automatically** (simple heuristic: counts dark "ink" pixels inside a 5 %
  margin). Blank pages are only marked while scanning and left out when the PDF is made, so
  duplex pairs stay aligned. Thresholds live in `src/scanner/blank.rs`.
- **Save as PDF** (file dialog) and **Send to Paperless** (Paperless-ngx consume folder; never
  overwrites existing files).
- **Searchable PDF**: `img2pdf` plus optional `ocrmypdf` (language configurable, default `deu`).
- **Device profiles** and a **default profile**, stored as TOML.
- Scanning, scanner search and PDF/OCR all run in **background threads**, so the window never
  freezes. Progress is shown and scans can be cancelled; **feeder empty**, **paper jam** and
  **device not found** are reported clearly.
- **Language**: English or German, switchable in *Settings*; the choice is saved.

## Recognizing devices

Profiles find their device by **vendor and model** (`match_key`), not by the full device name,
because the USB bus/device number can change. Option names and values are always read from the
device at runtime; there is no device-specific code.

## Configuration

`~/.config/papercrab/config.toml`, for example:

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
source_kind = "Einzug einseitig"   # stable internal key
mode_value = "True Gray"
mode_option_name = "mode"
color_mode = "Graustufen"          # stable internal key
resolution = 300
resolution_option_name = "resolution"
extra = []
```

## Dependencies (Arch Linux)

```bash
# SANE, including driverless network scanners (eSCL/WSD)
sudo pacman -S sane sane-airscan

# PDF and OCR
sudo pacman -S img2pdf
sudo pacman -S ocrmypdf tesseract tesseract-data-eng tesseract-data-deu

# Building
sudo pacman -S base-devel rust
sudo pacman -S wayland libxkbcommon libx11 libxcb mesa

# File dialogs on Wayland
sudo pacman -S xdg-desktop-portal xdg-desktop-portal-hyprland   # on Hyprland
```

On startup Papercrab checks for `scanimage`, `img2pdf` and `ocrmypdf` and shows the package to
install for anything missing (*Settings → System*). OCR is optional: without it a normal PDF is
written.

### Scanner backends (examples – nothing is hard-coded)

- **Brother** (e.g. DCP-L2550DN, backend `brother4`): `brscan4` from the AUR (`yay -S brscan4`).
  USB works directly; for network use `brsaneconfig4 -a name=… model=… ip=…`.
- **Epson** (e.g. WorkForce ES-60W, backend `epsonds`): included in `sane`.
- **HP** (`hpaio`): `hplip`.
- **Fujitsu** (`fujitsu`): included in `sane`.
- **Driverless** (`airscan`): `sane-airscan`.

Check what SANE sees:

```bash
scanimage -L               # all devices
scanimage -d <device> -A   # options of one device
```

## Build and run

```bash
git clone https://github.com/Ninso112/papercrab.git
cd papercrab
cargo build --release
./target/release/papercrab
```

Development checks (the same ones CI runs):

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test     # option heuristics (real scanimage -A fixtures), interleaving, PDF, blank pages
```

`papercrab --screenshot out.png` starts the app without taking focus, draws about 120 frames,
saves a PNG of the window and exits.

## PDF details

- Each page carries its scan resolution, so `img2pdf` sets the correct page size (without it
  img2pdf assumes 96 dpi and an A4 page comes out about 65 cm wide).
- Pure black & white pages are embedded losslessly as 1-bit PNG; grayscale and color as JPEG
  (quality 90), which keeps PDFs small for Paperless.
- *Stop scan* ends `scanimage` with SIGTERM so the device cancels cleanly and ejects the sheet;
  it is only killed if it is still running after 5 s.

## Project layout

```
src/
  main.rs
  i18n.rs          # English/German texts: t("English", "Deutsch")
  config.rs        # TOML config, profiles
  error.rs         # ScanError / PdfError / ConfigError (thiserror)
  pdf.rs           # img2pdf + ocrmypdf, Paperless, tool check
  scanner/
    backend.rs     # ScannerBackend trait, Device, ScanRequest, CancelToken
    options.rs     # scanimage -A parser + heuristics + fixture tests
    devices.rs     # device list parser
    scanimage.rs   # scanimage subprocess backend (--batch, cancel, errors)
    scan.rs        # scan thread, page loading
    interleave.rs  # two-pass duplex interleaving
    blank.rs       # blank page heuristic
  ui/              # egui/eframe GUI, theme, drawn icons
tests/fixtures/    # real scanimage -A outputs from several backends
assets/fonts/      # Noto Sans (SIL Open Font License, see OFL.txt)
assets/logo/       # app icon (hicolor sizes), banner, social preview
docs/              # screenshot for this README
```

## Known limitations

- Feeder batch behaviour, "feeder empty" detection and the two-pass page order have so far been
  checked against fixtures and the parser, not with paper on every device.
- Only the `scanimage` backend exists today; libsane over FFI is planned behind the same trait.

## License

Papercrab is licensed under the [GNU General Public License v3.0](LICENSE).
The bundled Noto Sans fonts are under the SIL Open Font License (`assets/fonts/OFL.txt`).
