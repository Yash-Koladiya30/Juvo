#!/bin/sh
# Builds the .dmg and puts it on GitHub as a release people can download,
# together with the Windows installer:
#
#   tools/release/publish-mac.sh path/to/Juvo-windows-x64-setup.exe
#
# The installer comes from the "Windows installer" workflow (docs/TESTING.md,
# "Publishing a release"). The files keep the same names in every release, so
# the README's download links always give the newest one. The release stays a
# draft until both files are there.
#
# Only on the Mac that has the "Juvo Development" certificate: every release
# must be signed with that one certificate, or macOS takes the next version
# for a different app and people grant every permission again (see
# build-mac.sh and docs/TESTING.md). Uses the GitHub sign-in Git already has
# for this repository. Publishing is public: run it when the version in
# src-tauri/tauri.conf.json is the one you mean to give people.
set -eu
exe=${1:-}
if [ ! -f "$exe" ]; then
  echo "Give the Windows installer: $0 path/to/Juvo-windows-x64-setup.exe" >&2
  exit 1
fi
exe=$(cd "$(dirname "$exe")" && pwd)/$(basename "$exe")

cd "$(dirname "$0")/../.."

NAME="Juvo Development"
if ! security find-identity -p codesigning | grep -q "\"$NAME\""; then
  echo "No \"$NAME\" certificate on this Mac. Publish from the Mac that has it," >&2
  echo "or import its .p12 backup here first (docs/TESTING.md)." >&2
  exit 1
fi
if [ -n "$(git status --porcelain)" ]; then
  echo "There are changes that are not committed. Commit or stash them first." >&2
  exit 1
fi

tools/release/build-mac.sh

version=$(node -p 'require("./src-tauri/tauri.conf.json").version')
target=$(cargo metadata --format-version 1 --no-deps |
  node -e 'let s="";process.stdin.on("data",d=>s+=d).on("end",()=>console.log(JSON.parse(s).target_directory))')
dmg="$target/release/bundle/dmg/Juvo-$version-$(uname -m).dmg"
repo=$(git remote get-url origin | sed -E 's#.*github.com[:/]##; s#\.git$##')
token=$(printf 'protocol=https\nhost=github.com\n\n' | git credential fill | sed -n 's/^password=//p')
[ -n "$token" ] || { echo "Git has no GitHub sign-in to use." >&2; exit 1; }
git push

api="https://api.github.com/repos/$repo/releases"
notes="**Mac** (Apple silicon, macOS 13 or later): Juvo-mac-apple-silicon.dmg. Not notarized by Apple yet: the first time, open System Settings → Privacy & Security and press Open Anyway.

**Windows** 10 and 11 (64-bit): Juvo-windows-x64-setup.exe. Not signed yet: if SmartScreen stops it, press More info, then Run anyway. The Windows version is new and has had little use on real PCs; please report what goes wrong.

The README shows how to install and set up Juvo."
call() {
  curl -sf -H "Authorization: Bearer $token" -H "Accept: application/vnd.github+json" "$@"
}
field() {
  node -e 'let s="";process.stdin.on("data",d=>s+=d).on("end",()=>console.log(JSON.parse(s)[process.argv[1]]))' "$1"
}
body=$(node -e 'console.log(JSON.stringify({tag_name:"v"+process.argv[1],target_commitish:process.argv[2],name:"Juvo "+process.argv[1],body:process.argv[3],draft:true}))' \
  "$version" "$(git rev-parse HEAD)" "$notes")
if call "$api/tags/v$version" >/dev/null; then
  echo "There is a release v$version already." >&2
  exit 1
fi
id=$(call -X POST "$api" -d "$body" | field id)
[ -n "$id" ] || { echo "GitHub did not make the release." >&2; exit 1; }
upload="https://uploads.github.com/repos/$repo/releases/$id/assets"
put() {
  call -X POST -H "Content-Type: application/octet-stream" --data-binary "@$1" "$upload?name=$2" >/dev/null ||
    { echo "Could not upload $2. The draft release is still on GitHub: delete it and try again." >&2; exit 1; }
}
put "$dmg" Juvo-mac-apple-silicon.dmg
put "$exe" Juvo-windows-x64-setup.exe
call -X PATCH "$api/$id" -d '{"draft":false,"make_latest":"true"}' >/dev/null
echo "Published: https://github.com/$repo/releases/tag/v$version"
