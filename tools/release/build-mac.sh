#!/bin/sh
# Builds Juvo.app and a .dmg for testers, for this Mac's kind of processor.
#
# With the "Juvo Development" certificate on this Mac (tools/dev-sign/make-cert.sh)
# the app is signed with it, so each new version is the same app to macOS: testers
# keep the permissions they gave (Screen Recording, Accessibility, Microphone) and
# their keychain "Always Allow" when they update. Without it the build is signed
# ad hoc and testers grant everything again after every update. Either way it is
# not notarized, so the first start needs System Settings → Privacy & Security →
# Open Anyway. Build every release with the same certificate: one made anew is a
# different app to macOS. See docs/TESTING.md.
set -eu
cd "$(dirname "$0")/../.."

if [ "$(uname)" != "Darwin" ]; then
  echo "This builds the macOS app; run it on a Mac." >&2
  exit 1
fi

NAME="Juvo Development"
if security find-identity -p codesigning | grep -q "\"$NAME\""; then
  APPLE_SIGNING_IDENTITY="$NAME"
  export APPLE_SIGNING_IDENTITY
else
  echo "No \"$NAME\" certificate on this Mac: signing ad hoc." >&2
  echo "Testers will have to grant permissions again after updating." >&2
fi

# macOS leaves ._* metadata files on exFAT drives, and Tauri's build trips on them.
find src-tauri -name '._*' -type f -delete

pnpm tauri build --bundles app

target=$(cargo metadata --format-version 1 --no-deps |
  node -e 'let s="";process.stdin.on("data",d=>s+=d).on("end",()=>console.log(JSON.parse(s).target_directory))')
app="$target/release/bundle/macos/Juvo.app"

codesign --verify --strict "$app"
requirement=$(codesign -d -r- "$app" 2>&1 | sed -n 's/^designated => //p')
if [ -n "${APPLE_SIGNING_IDENTITY:-}" ] && ! echo "$requirement" | grep -q 'certificate leaf'; then
  echo "Juvo.app was not signed with \"$NAME\"." >&2
  exit 1
fi
echo "Signed: $requirement"

version=$(node -p 'require("./src-tauri/tauri.conf.json").version')
dmg="$target/release/bundle/dmg/Juvo-$version-$(uname -m).dmg"
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
ditto "$app" "$stage/Juvo.app"
ln -s /Applications "$stage/Applications"
mkdir -p "$(dirname "$dmg")"
hdiutil create -quiet -volname Juvo -srcfolder "$stage" -format UDZO -ov "$dmg"
echo "Made $dmg"
