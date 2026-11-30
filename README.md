<div align="center">
  <img src="assets/logo/papercrab-banner.png" alt="Papercrab" width="460">

  <h3>Paper stacks in, clean searchable PDFs out.</h3>

  <p>
    A small, native scanning app for <b>Linux</b>, <b>Windows</b> and <b>macOS</b>.<br>
    Feeder stacks, duplex, blank-page removal, OCR and Paperless-ngx, in one window.
  </p>

  <p>
    <a href="https://github.com/Ninso112/papercrab/releases/latest"><img src="https://img.shields.io/github/v/release/Ninso112/papercrab?style=flat-square&color=e8622c&label=release" alt="Latest release"></a>
    <a href="https://github.com/Ninso112/papercrab/actions/workflows/tests.yml"><img src="https://img.shields.io/github/actions/workflow/status/Ninso112/papercrab/tests.yml?branch=main&style=flat-square&label=tests" alt="Tests"></a>
    <img src="https://img.shields.io/badge/Linux%20·%20Windows%20·%20macOS-6b7280?style=flat-square" alt="Linux, Windows and macOS">
    <img src="https://img.shields.io/badge/Rust%20+%20egui-6b7280?style=flat-square&logo=rust&logoColor=white" alt="Built with Rust and egui">
    <a href="LICENSE"><img src="https://img.shields.io/github/license/Ninso112/papercrab?style=flat-square&color=6b7280" alt="License: GPL-3.0"></a>
  </p>

  <p>
    <a href="#install"><b>Install</b></a> ·
    <a href="#features">Features</a> ·
    <a href="#how-it-works">How it works</a> ·
    <a href="#your-scanner">Your scanner</a> ·
    <a href="#updates">Updates</a> ·
    <a href="https://github.com/Ninso112/papercrab/discussions">Discussions</a>
  </p>
</div>

<p align="center">
  <img src="docs/screenshot.png" alt="Papercrab's scan page: scanner, source, color mode and resolution on the left, the page preview on the right" width="100%">
</p>

## Features

<table>
  <tr>
    <td width="33%" valign="top">
      <h4>Any scanner</h4>
      Every SANE device on Linux and macOS, every scanner with a Windows driver on Windows, over USB or the network. Nothing is hard-coded: Papercrab reads what your scanner can do from the scanner itself.
    </td>
    <td width="33%" valign="top">
      <h4>Made for stacks</h4>
      Put a pile of letters in the feeder, press scan, get one PDF. An empty feeder ends the stack instead of failing it, and <b>Stop scan</b> ejects the sheet cleanly.
    </td>
    <td width="33%" valign="top">
      <h4>Duplex on any feeder</h4>
      With a duplex unit, both sides in one go. Without one: scan the fronts, flip the stack, scan the backs. Papercrab puts the pages in order.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <h4>Tidy pages</h4>
      Thumbnails to rotate, delete and reorder by drag &amp; drop, with a large preview. Blank pages can be left out automatically, without breaking duplex pairs.
    </td>
    <td valign="top">
      <h4>Searchable PDFs</h4>
      Pages keep their real size, so A4 stays A4. Black &amp; white is stored losslessly, color as JPEG, which keeps files small. OCR in your language makes them searchable.
    </td>
    <td valign="top">
      <h4>Straight to Paperless</h4>
      Save where you like, or drop the PDF into your Paperless-ngx consume folder. Existing files are never overwritten.
    </td>
  </tr>
</table>

And for every day: **profiles** that bring back your scanner, source, mode and resolution in one click, an interface in **English and German** ([add your language](TRANSLATING.md)), and an app that **updates itself**. Scanning, OCR and the scanner search run in the background, so the window never freezes.

## Install

| | Download | |
| --- | --- | --- |
| **Linux** | `curl -fsSL https://raw.githubusercontent.com/Ninso112/papercrab/main/linux/install.sh \| sh` | x86-64, glibc 2.35 or newer |
| **Windows** | [`papercrab-setup-<version>-windows-x86_64.exe`](https://github.com/Ninso112/papercrab/releases/latest) | Windows 10 or newer |
| **macOS** | [`papercrab-<version>-macos-aarch64.dmg`](https://github.com/Ninso112/papercrab/releases/latest) (Apple silicon) or [`-x86_64.dmg`](https://github.com/Ninso112/papercrab/releases/latest) (Intel) | macOS 11 or newer |

Every download is on the [latest release](https://github.com/Ninso112/papercrab/releases/latest).

<details>
<summary><b>Linux</b> in detail</summary>

<br>

The one-liner installs Papercrab for your user (no root) in `~/.local/lib/papercrab`, with a `papercrab` command and an app menu entry. If SANE, OCRmyPDF, the English and German text recognition data or libraries the app needs are missing, it installs them too with `pacman` or `apt` (that step asks for your password).

You can also download `papercrab-<version>-linux-x86_64.tar.gz`, extract it and run `./install.sh`. To uninstall, run `~/.local/lib/papercrab/install.sh --uninstall`; your settings and profiles stay in `~/.config/papercrab`.

On other distributions, install the tools yourself. On Arch Linux that is:

```sh
sudo pacman -S sane sane-airscan                                          # scanning
sudo pacman -S ocrmypdf tesseract tesseract-data-eng tesseract-data-deu   # optional: searchable PDFs
```

File dialogs on Wayland go through the desktop portal: `xdg-desktop-portal` with your desktop's backend (on Hyprland, `xdg-desktop-portal-hyprland`). Most desktops have it already.

</details>

<details>
<summary><b>Windows</b> in detail</summary>

<br>

The installer sets Papercrab up for the current user without administrator access, with a Start menu entry and an uninstall entry in Windows Settings.

Papercrab scans through **Windows Image Acquisition (WIA)**, so every scanner Windows itself can scan from works, with the driver from its maker. If your scanner shows up in Windows' *Printers & scanners* settings, Papercrab finds it.

Searchable PDFs need [OCRmyPDF for Windows](https://ocrmypdf.readthedocs.io/en/latest/installation.html#installing-on-windows); without it Papercrab writes normal PDFs.

`papercrab-<version>-windows-x86_64.zip` is the same app without an installer: unzip it anywhere and run `papercrab.exe`. That copy doesn't update itself.

</details>

<details>
<summary><b>macOS</b> in detail</summary>

<br>

Open the disk image and drag **Papercrab** to Applications. The app isn't notarized, so the first time, right-click it and pick **Open**, or run:

```sh
xattr -dr com.apple.quarantine /Applications/Papercrab.app
```

Papercrab scans through SANE, like on Linux. Install it with [Homebrew](https://brew.sh):

```sh
brew install sane-backends             # scanning
brew install ocrmypdf tesseract-lang   # optional: searchable PDFs
```

</details>

## How it works

1. **Scan.** Pick your scanner or a profile, choose source, color mode and resolution, and press **Scan**. For duplex in two passes, scan the fronts, flip the stack and scan again when asked.
2. **Check.** Look over the thumbnails, rotate or delete pages, and drag them into order.
3. **Save.** **Save as PDF**, or **Send to Paperless** to drop it into your consume folder.

Save the settings you use most as a **profile**, and make one the default so it's ready when the app opens. A profile finds its scanner by vendor and model, so it still works when the scanner is plugged into another port.

On startup Papercrab checks for the tools it needs and tells you which package to install for anything missing (*Settings → System*).

## Your scanner

**Linux and macOS** use [SANE](http://www.sane-project.org/). Most scanners work with what it ships; some need their maker's backend:

| Scanner | SANE backend | Package (Arch Linux) |
| --- | --- | --- |
| Brother (e.g. DCP-L2550DN) | `brother4` | `brscan4` from the AUR. Network: `brsaneconfig4 -a name=… model=… ip=…` |
| Epson (e.g. WorkForce ES-60W) | `epsonds` | included in `sane` |
| HP | `hpaio` | `hplip` |
| Fujitsu | `fujitsu` | included in `sane` |
| Driverless (eSCL/WSD) | `airscan` | `sane-airscan` |

Check what SANE sees:

```sh
scanimage -L               # all scanners
scanimage -d <device> -A   # what one scanner can do
```

**Windows** uses the driver from the scanner's maker, through WIA.

Sources (flatbed, feeder, duplex feeder) and color modes are recognized from the scanner's own option names, so scanners nobody has tested work too. Everything else your scanner offers is under **Advanced options**. If yours is misread, [open an issue](https://github.com/Ninso112/papercrab/issues/new/choose) with the two outputs above: they can become a test, so the fix stays fixed.

## Updates

<img src="docs/settings.png" alt="Papercrab's settings: language, PDF and output, the tools check and the update channel" width="100%">

Papercrab updates itself, on the channel you pick in *Settings → Updates*:

- **Stable** gets tested releases.
- **Nightly** gets a new build every night something in the app changed. You get fixes and features days or weeks earlier, and sometimes a bug with them.

Going back from nightly to stable installs the newest release. Nightlies are on the [releases page](https://github.com/Ninso112/papercrab/releases) as prereleases, for every platform.

## Configuration

Everything you change in the app is saved to `~/.config/papercrab/config.toml` (on Windows and macOS, the system's usual settings folder).

<details>
<summary>An example</summary>

```toml
language = "en"            # "en" or "de"
update_channel = "stable"  # "stable" or "nightly"
check_updates = true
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

</details>

## Building from source

You need Rust and, on Linux, the libraries the window uses (on Arch Linux: `wayland libxkbcommon libxkbcommon-x11 libx11 libxcb mesa`).

```sh
git clone https://github.com/Ninso112/papercrab.git
cd papercrab
cargo build --release
./target/release/papercrab
```

Tests, the project's layout and how to send a change are in [Contributing to Papercrab](CONTRIBUTING.md).

## Good to know

- **Blank pages** are found by counting dark "ink" inside a 5 % margin. If it misjudges your paper, the thresholds are in [`src/scanner/blank.rs`](src/scanner/blank.rs).
- **Tested without paper, mostly.** Feeder stacks, an empty feeder and cancelling are tested against SANE's virtual scanner, option reading against real scanners' output, and the Windows scanner bridge against Windows itself. Scanning on Windows and macOS hasn't been tried with paper yet, so reports from your scanner are welcome.

## Contributing

Found a bug, or does your scanner misbehave? [Open an issue](https://github.com/Ninso112/papercrab/issues/new/choose). Questions and ideas are welcome in [Discussions](https://github.com/Ninso112/papercrab/discussions). Pull requests too: see [Contributing to Papercrab](CONTRIBUTING.md). So are translations, which need no programming: see [Translating Papercrab](TRANSLATING.md).

## License

Papercrab is licensed under [GPL-3.0](LICENSE).

## Acknowledgements

- [SANE](http://www.sane-project.org/) and [sane-airscan](https://github.com/alexpevzner/sane-airscan) for talking to scanners on Linux and macOS, Windows Image Acquisition on Windows.
- [OCRmyPDF](https://github.com/ocrmypdf/OCRmyPDF) with [Tesseract](https://github.com/tesseract-ocr/tesseract) for searchable PDFs.
- [egui](https://github.com/emilk/egui) for the interface.
- Font: Noto Sans (SIL Open Font License, see [`assets/fonts/OFL.txt`](assets/fonts/OFL.txt)).
