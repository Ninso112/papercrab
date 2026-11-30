#!/bin/sh
# Packs the macOS downloads from a built binary, on a Mac (it needs iconutil, codesign and
# hdiutil): Papercrab.app in
#   papercrab-<version>-macos-<arch>.dmg      to install (drag to Applications)
#   papercrab-<version>-macos-<arch>.tar.gz   what the app's updater installs
#   macos/package.sh <binary> <version> <arch> <out dir>
set -e
bin=${1:?binary} version=${2:?version} arch=${3:?arch} out=${4:?out dir}
work="$out/macos-$arch"
app="$work/Papercrab.app"
rm -rf "${work:?}"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin" "$app/Contents/MacOS/papercrab"
chmod 755 "$app/Contents/MacOS/papercrab"
# CFBundleVersion has to be numbers only: the release it leads up to, for a nightly too.
sed -e "s/@VERSION@/$version/" -e "s/@BUILD@/${version%%-*}/" macos/Info.plist > "$app/Contents/Info.plist"

icons="$work/papercrab.iconset"
mkdir -p "$icons"
for size in 16 32 128 256 512; do
    cp "assets/logo/hicolor/${size}x${size}/apps/papercrab.png" "$icons/icon_${size}x${size}.png"
done
for size in 16 32 128 256; do
    cp "assets/logo/hicolor/$((size * 2))x$((size * 2))/apps/papercrab.png" "$icons/icon_${size}x${size}@2x.png"
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/papercrab.icns"
rm -rf "$icons"

# Ad hoc signed, so it runs on Apple silicon; not notarized (see the README for the first start).
codesign --force --deep --sign - "$app"

tar -czf "$out/papercrab-$version-macos-$arch.tar.gz" -C "$work" Papercrab.app
ln -s /Applications "$work/Applications"
hdiutil create -quiet -volname Papercrab -srcfolder "$work" -ov -format UDZO "$out/papercrab-$version-macos-$arch.dmg"
rm -rf "${work:?}"
ls "$out/papercrab-$version-macos-$arch".*
