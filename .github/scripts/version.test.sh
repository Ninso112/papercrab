#!/usr/bin/env bash
# Tests version.sh against a throwaway repository's tags.
set -euo pipefail
script=$(cd "$(dirname "$0")" && pwd)/version.sh
repo=$(mktemp -d)
trap 'rm -rf "$repo"' EXIT
cd "$repo"
git init -q
git config user.email t@example.invalid
git config user.name test
mkdir src
commit() { echo "$1" >> src/main.rs; git add -A; git commit -qm "$1"; }
set_version() { printf '[package]\nversion = "%s"\n' "$1" > Cargo.toml; }
run() { GITHUB_OUTPUT=$repo/out NIGHTLY=${2:-true} NIGHTLY_DAY=20261130 bash "$script" >/dev/null; grep "^$1=" out | cut -d= -f2; rm -f out; }
expect() { [ "$1" = "$2" ] || { echo "FAIL: $3: got '$1', want '$2'"; exit 1; }; }

set_version 0.1.0; commit one
expect "$(run version false)" 0.1.0 "a release builds Cargo.toml's version"
expect "$(run version)" 0.1.0-nightly.20261130 "unreleased version names the nightly"
git tag v0.1.0-nightly.20261130
commit two
expect "$(run version)" 0.1.0-nightly.20261130.2 "second nightly on a day"
git tag v0.1.0
commit three
expect "$(run version)" 0.1.1-nightly.20261130 "after a release, the next patch"
git tag v0.1.1-nightly.20261130
expect "$(run skip)" true "HEAD already tagged"
echo docs > README.md; git add -A; git commit -qm docs
expect "$(run skip)" true "nothing in the app changed"
set_version 0.2.0; commit four
expect "$(run version)" 0.2.0-nightly.20261130 "bumped by hand"
echo "version.sh: ok"
