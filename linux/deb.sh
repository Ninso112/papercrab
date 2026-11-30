#!/bin/sh
# Builds the .deb: the app in /usr/bin, a menu entry and its icons. apt owns the files, so
# this copy tells you about new versions instead of updating itself; a new .deb installs over
# the old one.
#
#   linux/deb.sh <binary> <version> <out dir>
#
# Needs dpkg-deb and dpkg-shlibdeps (dpkg-dev), which works out the libraries it links.
set -e
bin=${1:?binary} version=${2:?version} out=${3:?out dir}

# A nightly is named after the version it leads up to (0.2.1-nightly.20261201): `~` puts it
# before that version and after the one before, as in the app's own updater.
debver=$(echo "$version" | sed 's/-nightly\./~nightly./')
case $(uname -m) in
    x86_64) arch=amd64 ;;
    aarch64) arch=arm64 ;;
    *) arch=$(uname -m) ;;
esac

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
pkg=$work/pkg
install -Dm755 "$bin" "$pkg/usr/bin/papercrab"
install -Dm644 linux/papercrab.desktop "$pkg/usr/share/applications/papercrab.desktop"
for png in assets/logo/hicolor/*/apps/papercrab.png; do
    size=$(basename "$(dirname "$(dirname "$png")")")
    install -Dm644 "$png" "$pkg/usr/share/icons/hicolor/$size/apps/papercrab.png"
done
install -Dm644 LICENSE "$pkg/usr/share/doc/papercrab/copyright"

# The libraries it links, at the versions it was built against. What the window loads at run
# time (libxkbcommon-x11 on X11, OpenGL) and the tools Papercrab runs are added by hand.
mkdir -p "$work/debian"
printf 'Source: papercrab\n\nPackage: papercrab\nArchitecture: any\n' > "$work/debian/control"
shlibs=$(cd "$work" && dpkg-shlibdeps -O "$pkg/usr/bin/papercrab" 2>/dev/null | sed -n 's/^shlibs:Depends=//p')
[ -n "$shlibs" ] || { echo "dpkg-shlibdeps found no libraries"; exit 1; }

mkdir -p "$pkg/DEBIAN"
cat > "$pkg/DEBIAN/control" <<CONTROL
Package: papercrab
Version: $debver
Architecture: $arch
Maintainer: Ninso112 <Ninso112@users.noreply.github.com>
Installed-Size: $(du -sk "$pkg/usr" | cut -f1)
Depends: $shlibs, libxkbcommon-x11-0, libegl1, libgl1, sane-utils, curl
Recommends: sane-airscan, ocrmypdf, tesseract-ocr-eng, tesseract-ocr-deu, poppler-utils
Section: graphics
Priority: optional
Homepage: https://github.com/Ninso112/papercrab
Description: Scan paper stacks into clean, searchable PDFs
 A small, native scanning app for any SANE scanner: feeder stacks, duplex,
 blank-page removal, OCR and Paperless-ngx in one window.
CONTROL

mkdir -p "$out"
deb="$out/papercrab_${version}_$arch.deb"
dpkg-deb --build --root-owner-group "$pkg" "$deb" >/dev/null
echo "$deb"
