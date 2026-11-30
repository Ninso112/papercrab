#!/bin/sh
# Packs the installer download: papercrab-<version>-linux-<arch>.tar.gz in <out dir>, with the
# binary, install.sh, the menu entry and the icons. Used by the release and by the tests.
#   linux/package.sh <binary> <version> <out dir>
set -e
bin=${1:?binary} version=${2:?version} out=${3:?out dir}
dir="papercrab-$version-linux-$(uname -m)"
rm -rf "${out:?}/$dir"
mkdir -p "$out/$dir"
cp "$bin" "$out/$dir/papercrab"
cp linux/install.sh linux/papercrab.desktop README.md LICENSE "$out/$dir/"
cp -r assets/logo/hicolor "$out/$dir/icons"
chmod 755 "$out/$dir/papercrab" "$out/$dir/install.sh"
tar -czf "$out/$dir.tar.gz" -C "$out" "$dir"
echo "$out/$dir.tar.gz"
