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
  <img src="docs/screenshot.png" alt="Papercrab's scan page: scanner, source, color mode and resolution on the left; on the right the preview of a scanned page with brightness and contrast, and the thumbnails of the stack" width="100%">
</p>

## Features

<table>
  <tr>
    <td width="33%" valign="top">
      <h4>Any scanner</h4>
      Every SANE device on Linux and macOS, every scanner with a Windows driver on Windows, and network scanners with no driver at all (AirScan/eSCL). Nothing is hard-coded: Papercrab reads what your scanner can do from the scanner itself.
    </td>
    <td width="33%" valign="top">
      <h4>Made for stacks</h4>
      Put a pile of letters in the feeder, press scan, get one PDF. Or one PDF per letter: a blank sheet between them splits the stack. An empty feeder ends the stack instead of failing it.
    </td>
    <td width="33%" valign="top">
      <h4>Duplex on any feeder</h4>
      With a duplex unit, both sides in one go. Without one: scan the fronts, flip the stack, scan the backs. Papercrab puts the pages in order.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <h4>Tidy pages</h4>
      Tilted pages are straightened and dark scanner borders trimmed. Rotate, crop, delete and reorder pages, one or several at once, set brightness and contrast, and undo any of it. Blank pages can be left out automatically.
    </td>
    <td valign="top">
      <h4>Searchable PDFs</h4>
      Pages keep their real size, so A4 stays A4. OCR in your language makes them searchable, turns pages scanned upside down, and can name the file after the letter's date and sender. PDF/A for archives.
    </td>
    <td valign="top">
      <h4>Straight to Paperless</h4>
      Save where you like, or drop the PDF into your Paperless-ngx consume folder. With <b>Scan and send</b>, one click takes a stack from the feeder to Paperless. Existing files are never overwritten.
    </td>
  </tr>
</table>

And for every day:

- **Profiles** bring back your scanner, source, mode and resolution in one click.
- **Add files:** images and PDFs join the stack as pages, from the button or dropped on the window.
- **Zoom** into the preview with the mouse wheel, at the scan's full resolution, and read a page's **text** to copy from it.
- **Several receipts at once:** lay them on the glass apart from each other, scan once, and **Split** makes one page of each.
- **Save as images** (PNG, JPEG, TIFF) instead of a PDF, and give a PDF a **title, keywords, an author and a password**.
- **Copy, print and email:** **Copy** scans and prints in one go, like a copier; a stack can be printed or handed to your mail program as an attachment.
- **An archive** of every PDF you saved, searchable by its text, plus the PDFs you already have: with thumbnails and a preview, tags, filters by year and sender, editing a PDF's pages, and backups to a NAS or a cloud folder. Old PDFs without text can be made searchable, and documents saved twice are marked.
- **Payment details** from an invoice: IBAN, amount, reference and due date to copy, and a **GiroCode** for your banking app.
- **Pages that need a look** are marked right after the scan: blurred, too dark, cut off at the edge, or another length than the rest of the stack (two sheets at once?).
- **A notification** when a long scan or PDF is done while you work in another window.
- **Nothing gets lost:** the pages are kept on disk while you work and offered again after a crash, and closing with unsaved pages asks first.
- **Screen readers** (Orca, NVDA, Narrator, VoiceOver) can name every button, field and page.
- **Keyboard shortcuts** for scanning, saving, rotating, deleting and undo (listed in *Settings*), and **Ctrl+K** for a search over everything the app can do.
- **The button on the scanner** can start a scan, on scanners whose driver reports it.
- **Recent PDFs** in the sidebar: click to open one, or show its folder.
- **English, German, French, Spanish and Italian**, and [your language](TRANSLATING.md) is one file away.
- **Updates itself**, on a stable or a nightly channel.

Scanning, OCR and the scanner search run in the background, so the window never freezes.

## Install

| | Download | |
| --- | --- | --- |
| **Linux** | `curl -fsSL https://raw.githubusercontent.com/Ninso112/papercrab/main/linux/install.sh \| sh` | x86-64, glibc 2.35 or newer |
| **Windows** | [`papercrab-setup-<version>-windows-x86_64.exe`](https://github.com/Ninso112/papercrab/releases/latest) | Windows 10 or newer |
| **macOS** | [`papercrab-<version>-macos-aarch64.dmg`](https://github.com/Ninso112/papercrab/releases/latest) (Apple silicon) or [`-x86_64.dmg`](https://github.com/Ninso112/papercrab/releases/latest) (Intel) | macOS 11 or newer |

Every download is on the [latest release](https://github.com/Ninso112/papercrab/releases/latest), including a `.deb` for Debian and Ubuntu and a package for Arch Linux.

<details>
<summary><b>Linux</b> in detail</summary>

<br>

The one-liner installs Papercrab for your user (no root) in `~/.local/lib/papercrab`, with a `papercrab` command and an app menu entry. If SANE, OCRmyPDF, the English and German text recognition data or libraries the app needs are missing, it installs them too with `pacman` or `apt` (that step asks for your password).

You can also download `papercrab-<version>-linux-x86_64.tar.gz`, extract it and run `./install.sh`. To uninstall, run `~/.local/lib/papercrab/install.sh --uninstall`; your settings and profiles stay in `~/.config/papercrab`.

Or install a package, which your package manager then owns (these copies tell you about new versions instead of updating themselves):

```sh
sudo apt install ./papercrab_<version>_amd64.deb                  # Debian, Ubuntu
sudo pacman -U ./papercrab-<version>-1-x86_64.pkg.tar.zst         # Arch Linux
```

On other distributions, install the tools yourself. On Arch Linux that is:

```sh
sudo pacman -S sane sane-airscan                                          # scanning
sudo pacman -S ocrmypdf tesseract tesseract-data-eng tesseract-data-deu tesseract-data-osd   # optional: searchable PDFs
sudo pacman -S poppler qpdf                                               # optional: adding pages from PDFs, PDF passwords
```

File dialogs on Wayland go through the desktop portal: `xdg-desktop-portal` with your desktop's backend (on Hyprland, `xdg-desktop-portal-hyprland`). Most desktops have it already.

</details>

<details>
<summary><b>Windows</b> in detail</summary>

<br>

The installer sets Papercrab up for the current user without administrator access, with a Start menu entry and an uninstall entry in Windows Settings.

Papercrab scans through **Windows Image Acquisition (WIA)**, so every scanner Windows itself can scan from works, with the driver from its maker. If your scanner shows up in Windows' *Printers & scanners* settings, Papercrab finds it. Network scanners that speak AirScan/eSCL are found without any driver.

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

Network scanners that speak AirScan/eSCL work right away. For everything else Papercrab scans through SANE, like on Linux. Install it with [Homebrew](https://brew.sh):

```sh
brew install sane-backends             # scanning
brew install ocrmypdf tesseract-lang   # optional: searchable PDFs
```

</details>

## How it works

1. **Scan.** Pick your scanner or a profile, choose source, color mode and resolution, and press **Scan**. For duplex in two passes, scan the fronts, flip the stack and scan again when asked.
2. **Check.** Look over the thumbnails, rotate or delete pages, and drag them into order. Straighten a page or adjust its brightness and contrast under the preview.
3. **Save.** **Save as PDF**, or **Send to Paperless** to drop it into your consume folder.

**All of it in one click:** **Scan and save** (or **Scan and send to Paperless**, when its folder is set) scans, makes the PDF and delivers it without stopping at step 2. With OCR and *Name PDFs after their content* on, the file is named after the date and the first line it finds, like `2026-03-12_Stadtwerke_Musterstadt_GmbH.pdf`.

**Several documents in one go:** switch on *Start a new PDF at each blank sheet* (*Settings → Pages*) and put a blank sheet between the documents. Each becomes its own PDF, named `…-1.pdf`, `…-2.pdf` and so on. In duplex, both sides of the sheet have to be blank, so the empty back of a single-sided letter doesn't split it.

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

**Network scanners** that speak AirScan/eSCL (most network scanners and multifunction printers of the last ten years) are found on the network directly and need no driver. One that isn't found on its own, such as one in another part of the network, can be added by its address in *Settings → System*. That is on by default on Windows and macOS, and can be switched on in *Settings → System* on Linux, where SANE's airscan backend usually does the same job.

Sources (flatbed, feeder, duplex feeder) and color modes are recognized from the scanner's own option names, so scanners nobody has tested work too. Everything else your scanner offers is under **Advanced options**. If yours is misread, [open an issue](https://github.com/Ninso112/papercrab/issues/new/choose) with the two outputs above: they can become a test, so the fix stays fixed.

## Updates

<img src="docs/settings.png" alt="Papercrab's settings: language, PDF and output, page handling, the tools check, the update channel and keyboard shortcuts" width="100%">

Papercrab updates itself, on the channel you pick in *Settings → Updates*:

- **Stable** gets tested releases.
- **Nightly** gets a new build every night something in the app changed. You get fixes and features days or weeks earlier, and sometimes a bug with them.

Going back from nightly to stable installs the newest release. Nightlies are on the [releases page](https://github.com/Ninso112/papercrab/releases) as prereleases, for every platform.

## Configuration

Everything you change in the app is saved to `~/.config/papercrab/config.toml` (on Windows and macOS, the system's usual settings folder).

<details>
<summary>An example</summary>

```toml
language = "en"            # "en", "de", "fr", "es" or "it"
update_channel = "stable"  # "stable" or "nightly"
check_updates = true
network_scanners = false   # find AirScan/eSCL scanners directly (default: on, except on Linux)
straighten = true          # straighten tilted pages after scanning
trim_borders = false       # cut off the dark border beside the sheet
split_at_blank = false     # a new PDF at each blank sheet
blank_threshold_percent = 0.03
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
- **Straightening** corrects tilts of up to 6°. It looks for the angle at which the text lines run level, so it needs lines of text on the page; photos and nearly empty pages are left alone.
- **Split** finds items by the empty space between them, so they have to lie at least a centimetre apart, and a page with large gaps in it can come apart too. Undo puts it back.
- **A password** protects a PDF with AES-256 through `qpdf`. It is kept only while the app runs, and PDFs that go to Paperless are never protected, because Paperless couldn't read them. PDF/A and a password exclude each other: a protected PDF is no longer PDF/A.
- **Payment details** come from what OCR reads, so they can be wrong: an IBAN is only shown when its check digits add up, but the amount and the rest have to be checked against the paper.
- **Duplicates** are documents with nearly the same text and the same numbers; next month's invoice from the same sender has other numbers and isn't one.
- **Editing a PDF** from the archive loads its pages as images; saved back, it has no text layer unless OCR is on, which reads it again.
- **Backups** copy the PDFs to a folder and keep their folders. For a NAS or Nextcloud, pick a mounted share or a synced folder: Papercrab stores no passwords for them.
- **The archive** holds the PDFs you save to a file or the target folder. Their text is there when OCR was on, or when it was read from a PDF added with *Add a folder…* (needs `pdftotext`). PDFs sent to Paperless aren't in it: Paperless archives them itself.
- **Printing and Copy** go through CUPS, on Linux and macOS. **Email** opens a new message with the PDF attached in your mail program (through `xdg-email` on Linux, Mail on macOS); on Windows the PDF's folder opens, to drag the file into a message.
- **Names from the content** take the first date and the first line of text that OCR reads. That is right for most letters and wrong for some; the name from the file name pattern is used when nothing is found.
- **Turning pages the right way up** goes by the text on them, so it needs OCR and a few lines of text.
- **The scanner's button** works where the SANE driver reports buttons as options (`scanimage -A` marks them `[hardware]`). Brother's drivers don't; Windows and network scanners aren't asked.
- **Adding PDFs** draws their pages with `pdftoppm` (package `poppler` or `poppler-utils`) at the resolution set for scanning.
- **Tested without paper, mostly.** Feeder stacks, an empty feeder and cancelling are tested against SANE's virtual scanner, option reading against real scanners' output, the Windows scanner bridge against Windows itself, and network scanning against a stand-in scanner. Scanning on Windows and macOS, and from a real AirScan/eSCL device, hasn't been tried with paper yet, so reports from your scanner are welcome.

## Contributing

Found a bug, or does your scanner misbehave? [Open an issue](https://github.com/Ninso112/papercrab/issues/new/choose). Questions and ideas are welcome in [Discussions](https://github.com/Ninso112/papercrab/discussions). Pull requests too: see [Contributing to Papercrab](CONTRIBUTING.md). So are translations, which need no programming: see [Translating Papercrab](TRANSLATING.md).

## License

Papercrab is licensed under [GPL-3.0](LICENSE).

## Acknowledgements

- [SANE](http://www.sane-project.org/) and [sane-airscan](https://github.com/alexpevzner/sane-airscan) for talking to scanners on Linux and macOS, Windows Image Acquisition on Windows.
- [OCRmyPDF](https://github.com/ocrmypdf/OCRmyPDF) with [Tesseract](https://github.com/tesseract-ocr/tesseract) for searchable PDFs.
- [egui](https://github.com/emilk/egui) for the interface.
- Font: Noto Sans (SIL Open Font License, see [`assets/fonts/OFL.txt`](assets/fonts/OFL.txt)).
