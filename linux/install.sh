#!/bin/sh
# Install Papercrab for this user: the app in ~/.local/lib/papercrab, a `papercrab` command in
# ~/.local/bin, and a menu entry with its icon. What it needs to scan and make PDFs (SANE,
# OCRmyPDF with English and German text recognition, poppler for adding PDFs) is installed with the system's
# package manager if it's missing (that step asks for your password).
#
# Run it from the extracted download, or straight from the web, which fetches the latest
# release first:
#   curl -fsSL https://raw.githubusercontent.com/Ninso112/papercrab/main/linux/install.sh | sh
# Running it again updates Papercrab. `install.sh --uninstall` removes it again.
# The app updates itself with `install.sh --update` from the new download: the same install,
# without the package step (no password prompt from inside the app).
set -e

repo=Ninso112/papercrab
data=${XDG_DATA_HOME:-$HOME/.local/share}
lib=$HOME/.local/lib/papercrab
bin=$HOME/.local/bin
desktop=$data/applications/papercrab.desktop
icons=$data/icons/hicolor

refresh() {
    update-desktop-database -q "$data/applications" 2>/dev/null || true
    gtk-update-icon-cache -q -t "$icons" 2>/dev/null || true
}

if [ "$1" = "--uninstall" ]; then
    rm -rf "$lib"
    rm -f "$desktop" "$icons"/*/apps/papercrab.png
    [ -L "$bin/papercrab" ] && rm -f "$bin/papercrab"
    refresh
    echo "Papercrab is uninstalled. Settings and profiles are still in ${XDG_CONFIG_HOME:-$HOME/.config}/papercrab."
    exit 0
fi

# The files to install: beside this script, or (run from the web) the latest release.
here=$(cd "$(dirname "$0")" 2>/dev/null && pwd || true)
if [ ! -f "$here/papercrab" ] || [ ! -f "$here/papercrab.desktop" ]; then
    arch=$(uname -m)
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    url=$(curl -fsSL "https://api.github.com/repos/$repo/releases/latest" | grep -o "https://[^\"]*/papercrab-[0-9][^\"/]*-linux-$arch\.tar\.gz" | head -n 1)
    [ -n "$url" ] || { echo "No Linux $arch download in the latest release."; exit 1; }
    echo "Downloading $(basename "$url")"
    curl -fL# "$url" | tar -xz -C "$tmp"
    here=$(dirname "$(find "$tmp" -name papercrab -type f | head -n 1)")
fi

mkdir -p "$lib" "$bin" "$data/applications"
# Put the new binary next to the old one and rename it over, so a copy that's running keeps going.
cp "$here/papercrab" "$lib/papercrab.new"
chmod 755 "$lib/papercrab.new"
mv -f "$lib/papercrab.new" "$lib/papercrab"
cp "$here/install.sh" "$lib/install.sh"
chmod 755 "$lib/install.sh"
ln -sf "$lib/papercrab" "$bin/papercrab"
sed "s|^Exec=papercrab|Exec=$lib/papercrab|" "$here/papercrab.desktop" > "$desktop"
for png in "$here"/icons/*/apps/papercrab.png; do
    size=$(basename "$(dirname "$(dirname "$png")")")
    mkdir -p "$icons/$size/apps"
    cp "$png" "$icons/$size/apps/papercrab.png"
done
refresh

if [ "$1" = "--update" ]; then
    echo "Papercrab is updated."
    exit 0
fi

# Tools Papercrab runs, the OCR languages, and libraries the binary needs: what eframe loads
# at run time (libxkbcommon-x11 on X11, OpenGL) isn't in ldd's list, so ask ldconfig.
missing=""
for tool in scanimage ocrmypdf pdftoppm qpdf; do
    command -v "$tool" >/dev/null || missing="$missing$tool "
done
langs=$(tesseract --list-langs 2>/dev/null || true)
for lang in eng deu; do
    echo "$langs" | grep -qx "$lang" || missing="${missing}tesseract-$lang "
done
missing="$missing$(ldd "$lib/papercrab" 2>/dev/null | awk '/not found/ { printf "%s ", $1 }')"
ldconfig=$(command -v ldconfig || echo /sbin/ldconfig)
for so in libxkbcommon-x11.so libEGL.so libGL.so; do
    "$ldconfig" -p 2>/dev/null | grep -q "$so" || missing="$missing$so "
done

if [ -n "$missing" ]; then
    sudo=""
    [ "$(id -u)" = 0 ] || sudo=sudo
    echo "Papercrab needs these, which aren't installed: $missing"
    installed=1
    if command -v pacman >/dev/null; then
        $sudo pacman -S --needed --noconfirm sane sane-airscan ocrmypdf tesseract tesseract-data-eng tesseract-data-deu tesseract-data-osd poppler qpdf libxkbcommon-x11 libglvnd mesa || installed=0
    elif command -v apt-get >/dev/null; then
        $sudo apt-get install -y sane-utils sane-airscan ocrmypdf tesseract-ocr-eng tesseract-ocr-deu poppler-utils qpdf libxkbcommon-x11-0 libegl1 libgl1 || installed=0
    else
        installed=0
    fi
    if [ "$installed" = 0 ]; then
        echo "Couldn't install them: install SANE, OCRmyPDF with Tesseract (English and German)"
        echo "and libxkbcommon-x11 with your package manager, then open Papercrab."
    fi
fi

case ":$PATH:" in
    *":$bin:"*) ;;
    *) echo "Note: $bin isn't on your PATH, so start Papercrab from the app menu or as $lib/papercrab." ;;
esac
echo "Papercrab is installed. Open it from your app menu, or run papercrab."
echo "Your scanner's driver may need its own package (Brother: brscan4, HP: hplip); see the README."
echo "To uninstall: $lib/install.sh --uninstall"
