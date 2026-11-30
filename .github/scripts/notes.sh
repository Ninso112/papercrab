#!/usr/bin/env bash
# Release notes on stdout: the commits since the release before, one line each. Commits that
# change nothing for someone using the app (version bumps, README, tests, CI, docs) are left
# out; write a commit's subject for users and it reads well here.
#
#   bash .github/scripts/notes.sh <version>
#
# A stable release lists everything since the stable release before it; a nightly, since the
# last release or nightly. Run from the checkout, with every tag fetched. The tag v<version>
# may exist already (a stable release) or not yet (a nightly, built from HEAD).
set -euo pipefail
version=${1:?version}
repo=${GITHUB_REPOSITORY:-Ninso112/papercrab}

head=HEAD
if git rev-parse -q --verify "refs/tags/v$version" >/dev/null; then head="v$version"; fi
if [[ "$version" == *-nightly.* ]]; then
  prev=$(git describe --tags --abbrev=0 --match 'v*' "$head^" 2>/dev/null || true)
  echo "Nightly build of \`$(git rev-parse --short "$head")\`. It can have bugs; the stable channel gets tested releases."
  echo
else
  prev=$(git describe --tags --abbrev=0 --match 'v*' --exclude '*-nightly.*' "$head^" 2>/dev/null || true)
fi

changes=$(git log --no-merges --format='- %s (%h)' ${prev:+"$prev"..}"$head" |
  grep -Ev '^- (Version [0-9]|README|Tests?|CI|Docs?|Format|Code)\b' || true)
echo "## What's new${prev:+ since ${prev#v}}"
echo
echo "${changes:-- Maintenance only: nothing changes in the app.}"
if [ -n "$prev" ]; then
  echo
  echo "**Full changelog:** https://github.com/$repo/compare/$prev...v$version"
fi
