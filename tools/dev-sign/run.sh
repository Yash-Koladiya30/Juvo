#!/bin/sh
# Cargo runner for development on macOS: signs the Juvo app binary with the
# local "Juvo Development" certificate (tools/dev-sign/make-cert.sh), then runs
# whatever Cargo asked to run. Every rebuild then carries the same signature,
# so macOS keeps a keychain "Always Allow" instead of asking again.
# Other binaries, and Macs without that certificate, run unchanged.
NAME="Juvo Development"
if [ "$(basename "$1")" = "juvo-app" ] && [ "$(uname)" = "Darwin" ] &&
  security find-identity -p codesigning 2>/dev/null | grep -q "\"$NAME\""; then
  codesign --force --sign "$NAME" --identifier app.juvo.desktop "$1" 2>/dev/null ||
    echo "Juvo: could not sign the development build; it runs unsigned." >&2
fi
exec "$@"
