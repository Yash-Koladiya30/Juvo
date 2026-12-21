#!/bin/sh
# Builds the .dmg and puts it on GitHub as a release people can download.
#
# Only on the Mac that has the "Juvo Development" certificate: every release
# must be signed with that one certificate, or macOS takes the next version
# for a different app and people grant every permission again (see
# build-mac.sh and docs/TESTING.md). Uses the GitHub sign-in Git already has
# for this repository. Publishing is public: run it when the version in
# src-tauri/tauri.conf.json is the one you mean to give people.
set -eu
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
notes="Juvo $version for Macs with Apple silicon. Not notarized by Apple yet: the first time, open System Settings → Privacy & Security and press Open Anyway. The README shows how."
body=$(node -e 'console.log(JSON.stringify({tag_name:"v"+process.argv[1],target_commitish:process.argv[2],name:"Juvo "+process.argv[1],body:process.argv[3]}))' \
  "$version" "$(git rev-parse HEAD)" "$notes")
upload=$(curl -sf -X POST -H "Authorization: Bearer $token" -H "Accept: application/vnd.github+json" "$api" -d "$body" |
  node -e 'let s="";process.stdin.on("data",d=>s+=d).on("end",()=>console.log(JSON.parse(s).upload_url.replace(/\{.*$/,"")))') ||
  { echo "GitHub did not make the release. Is there one for v$version already?" >&2; exit 1; }
curl -sf -X POST -H "Authorization: Bearer $token" -H "Content-Type: application/x-apple-diskimage" \
  --data-binary "@$dmg" "$upload?name=$(basename "$dmg")" >/dev/null
echo "Published: https://github.com/$repo/releases/tag/v$version"
