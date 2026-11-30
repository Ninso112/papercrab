#!/usr/bin/env bash
# Writes the package files for a published release into packaging/out/, ready to submit:
#   aur/PKGBUILD                     papercrab-bin for the Arch User Repository
#   winget/…/<version>/*.yaml        manifests for microsoft/winget-pkgs
#   homebrew/papercrab.rb            a Homebrew cask
# The checksums come from the release on GitHub, so it has to be published first.
#
#   bash packaging/generate.sh <version>      (needs gh, signed in)
#
# packaging/README.md says where each file goes.
set -euo pipefail
version="${1:?usage: bash packaging/generate.sh <version>}"
repo=Ninso112/papercrab
base="https://github.com/$repo/releases/download/v$version"
out="$(cd "$(dirname "$0")" && pwd)/out"

assets=$(gh api "repos/$repo/releases/tags/v$version" --jq '.assets[] | "\(.name) \(.digest)"')
# The sha256 of one of the release's files, as GitHub reports it.
sha() {
  local digest
  digest=$(awk -v name="$1" '$1 == name { print $2 }' <<< "$assets")
  [ -n "$digest" ] || { echo "The release has no $1" >&2; exit 1; }
  echo "${digest#sha256:}"
}

rm -rf "$out"
mkdir -p "$out/aur" "$out/homebrew"

tarball="papercrab-$version-linux-x86_64.tar.gz"
cat > "$out/aur/PKGBUILD" <<PKGBUILD
# Maintainer: Ninso112 <Ninso112 at users dot noreply dot github dot com>
pkgname=papercrab-bin
pkgver=$version
pkgrel=1
pkgdesc='Scan paper stacks into clean, searchable PDFs'
arch=('x86_64')
url='https://github.com/$repo'
license=('GPL-3.0-only')
depends=('gcc-libs' 'glibc' 'libxkbcommon' 'libxkbcommon-x11' 'libglvnd' 'wayland' 'sane' 'curl')
optdepends=('sane-airscan: network scanners without a driver'
            'ocrmypdf: searchable PDFs'
            'tesseract-data-eng: text recognition in English'
            'tesseract-data-deu: text recognition in German'
            'poppler: adding pages from PDFs')
provides=('papercrab')
conflicts=('papercrab')
options=('!debug' '!strip')
source=("$base/$tarball")
sha256sums=('$(sha "$tarball")')

package() {
  cd "papercrab-\$pkgver-linux-x86_64"
  install -Dm755 papercrab "\$pkgdir/usr/bin/papercrab"
  install -Dm644 papercrab.desktop "\$pkgdir/usr/share/applications/papercrab.desktop"
  for png in icons/*/apps/papercrab.png; do
    install -Dm644 "\$png" "\$pkgdir/usr/share/icons/hicolor/\${png#icons/}"
  done
  install -Dm644 LICENSE "\$pkgdir/usr/share/licenses/papercrab/LICENSE"
}
PKGBUILD

winget="$out/winget/manifests/n/Ninso112/Papercrab/$version"
mkdir -p "$winget"
setup="papercrab-setup-$version-windows-x86_64.exe"
cat > "$winget/Ninso112.Papercrab.yaml" <<YAML
# yaml-language-server: \$schema=https://aka.ms/winget-manifest.version.1.6.0.schema.json
PackageIdentifier: Ninso112.Papercrab
PackageVersion: $version
DefaultLocale: en-US
ManifestType: version
ManifestVersion: 1.6.0
YAML
cat > "$winget/Ninso112.Papercrab.installer.yaml" <<YAML
# yaml-language-server: \$schema=https://aka.ms/winget-manifest.installer.1.6.0.schema.json
PackageIdentifier: Ninso112.Papercrab
PackageVersion: $version
MinimumOSVersion: 10.0.0.0
InstallerType: inno
Scope: user
UpgradeBehavior: install
Installers:
  - Architecture: x64
    InstallerUrl: $base/$setup
    InstallerSha256: $(sha "$setup" | tr 'a-f' 'A-F')
ManifestType: installer
ManifestVersion: 1.6.0
YAML
cat > "$winget/Ninso112.Papercrab.locale.en-US.yaml" <<YAML
# yaml-language-server: \$schema=https://aka.ms/winget-manifest.defaultLocale.1.6.0.schema.json
PackageIdentifier: Ninso112.Papercrab
PackageVersion: $version
PackageLocale: en-US
Publisher: Ninso112
PublisherUrl: https://github.com/Ninso112
PublisherSupportUrl: https://github.com/$repo/issues
PackageName: Papercrab
PackageUrl: https://github.com/$repo
License: GPL-3.0-only
LicenseUrl: https://github.com/$repo/blob/main/LICENSE
ShortDescription: Scan paper stacks into clean, searchable PDFs
Description: A small, native scanning app. Feeder stacks, duplex, blank-page removal, OCR and Paperless-ngx in one window.
Tags:
  - scanner
  - scanning
  - pdf
  - ocr
  - paperless
ReleaseNotesUrl: https://github.com/$repo/releases/tag/v$version
ManifestType: defaultLocale
ManifestVersion: 1.6.0
YAML

cat > "$out/homebrew/papercrab.rb" <<CASK
cask "papercrab" do
  arch arm: "aarch64", intel: "x86_64"

  version "$version"
  sha256 arm:   "$(sha "papercrab-$version-macos-aarch64.dmg")",
         intel: "$(sha "papercrab-$version-macos-x86_64.dmg")"

  url "https://github.com/$repo/releases/download/v#{version}/papercrab-#{version}-macos-#{arch}.dmg"
  name "Papercrab"
  desc "Scan paper stacks into clean, searchable PDFs"
  homepage "https://github.com/$repo"

  auto_updates true
  depends_on macos: ">= :big_sur"

  app "Papercrab.app"

  zap trash: "~/Library/Application Support/papercrab"

  caveats <<~EOS
    Papercrab scans through SANE:
      brew install sane-backends
    It is not notarized. If macOS refuses to open it:
      xattr -dr com.apple.quarantine /Applications/Papercrab.app
  EOS
end
CASK

find "$out" -type f | sort
