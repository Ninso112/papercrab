#!/usr/bin/env bash
# Builds the Arch package (papercrab-<version>-1-x86_64.pkg.tar.zst in out/): the app in
# /usr/bin, a menu entry and its icons. pacman owns the files, so this copy tells you about
# new versions instead of updating itself; a new package installs over the old one.
#
#   bash linux/arch.sh <version>
#
# In CI it runs as root inside archlinux:latest with the checkout at /src, so the app is
# built against Arch's current libraries: it installs what the build needs and builds as a
# user (makepkg refuses root). Run as a normal user on Arch, it uses what is installed.
set -euo pipefail
version="${1:?usage: bash linux/arch.sh <version>}"
src="$(cd "$(dirname "$0")/.." && pwd)"
cd "$src"

# pkgver can't have a hyphen. A nightly (0.2.1-nightly.20261201) becomes
# 0.2.1nightly.20261201: with a letter straight after the last number, pacman puts it before
# 0.2.1 and after the release before, as the app's own updater does.
pkgver="${version/-nightly./nightly.}"
if [[ ! "$pkgver" =~ ^[0-9][0-9A-Za-z.+_]*$ ]]; then
  echo "Invalid Arch package version: $pkgver" >&2
  exit 1
fi

run=(bash -c)
if [ "$(id -u)" = 0 ]; then
  pacman -Syu --noconfirm --needed base-devel rust wayland libxkbcommon libx11 libxcb mesa
  useradd -m -u "$(stat -c %u "$src")" builder 2>/dev/null || true
  run=(runuser -u builder -- bash -c)
fi

"${run[@]}" "cd '$src' && PAPERCRAB_VERSION='$version' cargo build --release --locked"

rm -rf _archpkg
mkdir -p _archpkg out
cat > _archpkg/PKGBUILD <<PKGBUILD
pkgname=papercrab
pkgver=$pkgver
pkgrel=1
pkgdesc='Scan paper stacks into clean, searchable PDFs'
arch=('x86_64')
url='https://github.com/Ninso112/papercrab'
license=('GPL-3.0-only')
# What it links and what the window loads at run time, and the tools it runs.
depends=('gcc-libs' 'glibc' 'libxkbcommon' 'libxkbcommon-x11' 'libglvnd' 'wayland' 'sane' 'curl')
optdepends=('sane-airscan: network scanners without a driver'
            'ocrmypdf: searchable PDFs'
            'tesseract-data-eng: text recognition in English'
            'tesseract-data-deu: text recognition in German'
            'poppler: adding pages from PDFs')
options=('!debug' '!strip')

package() {
  install -Dm755 '$src/target/release/papercrab' "\$pkgdir/usr/bin/papercrab"
  install -Dm644 '$src/linux/papercrab.desktop' "\$pkgdir/usr/share/applications/papercrab.desktop"
  for png in '$src'/assets/logo/hicolor/*/apps/papercrab.png; do
    size=\$(basename "\$(dirname "\$(dirname "\$png")")")
    install -Dm644 "\$png" "\$pkgdir/usr/share/icons/hicolor/\$size/apps/papercrab.png"
  done
  install -Dm644 '$src/LICENSE' "\$pkgdir/usr/share/licenses/papercrab/LICENSE"
}
PKGBUILD
[ "$(id -u)" != 0 ] || chown -R builder: _archpkg
"${run[@]}" "cd '$src/_archpkg' && makepkg --force --noconfirm --nodeps"

built="_archpkg/papercrab-$pkgver-1-x86_64.pkg.tar.zst"
# The file is named after the app's version, as the other downloads are; pacman goes by the
# version inside.
cp "$built" "out/papercrab-$version-1-x86_64.pkg.tar.zst"
rm -rf _archpkg
ls -lh "out/papercrab-$version-1-x86_64.pkg.tar.zst"
