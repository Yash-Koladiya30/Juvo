#!/bin/sh
# Hand-testing helper: types <text> and Return into Juvo, but only when Juvo
# is in front and its own request field has the keyboard (or its bar window
# is open and in front). Otherwise it refuses, so keystrokes never land in
# another app or a system password dialog. Usage: say.sh <pid> <text>
here=$(cd "$(dirname "$0")" && pwd)
state=$("$here/ui" focused "$1")
bar=$("$here/ui" windows "$1" | grep "name=Juvo Bar" | grep -c "onscreen=1")
case "$state" in
  "front AXTextField Type a request for Juvo") ;;
  front*) [ "$bar" = "1" ] || { echo "refused: $state"; exit 1; } ;;
  *) echo "refused: $state"; exit 1 ;;
esac
osascript -e "tell application \"System Events\" to keystroke \"$2\"" &&
  osascript -e 'tell application "System Events" to key code 36'
echo typed
