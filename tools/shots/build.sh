#!/bin/sh
# Takes the README's screenshots: the app's real pages, drawn by WebKit in
# a window of this tool's own, answered by tools/shots/mock.ts instead of
# the Rust side. macOS only; needs no Screen Recording permission.
# Windows pop up for a moment while it runs: leave them alone.
#
#   tools/shots/build.sh            every picture
#   tools/shots/build.sh try done   only these
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
out="$root/assets/readme/shots"
work=$(mktemp -d)
mkdir -p "$out"

swiftc -O -target arm64-apple-macos14.0 "$here/shoot.swift" -o "$work/shoot" 2>/dev/null
swiftc -O -target arm64-apple-macos14.0 "$here/desk.swift" -o "$work/desk" 2>/dev/null

cd "$root"
pnpm exec vite --config tools/shots/vite.config.ts >"$work/vite.log" 2>&1 &
server=$!
trap 'kill $server 2>/dev/null; rm -rf "$work"' EXIT
until curl -s -o /dev/null http://localhost:1431/; do sleep 0.3; done

# name, page, width, height, scale. "desk" is Juvo over a browser window
# on a desktop (desk.swift), which loads a real website: it needs the
# internet.
shots="
choice      index.html?s=choice                   820 680 2
thinking    index.html?s=thinking                 820 680 2
voice       index.html?s=voice                    820 680 2
permissions index.html?s=permissions              820 680 2
privacy     index.html?s=privacy                  820 680 2
try         index.html?s=try                      820 680 2
home        index.html?s=home                     820 680 2
skills      index.html?s=skills                   820 680 2
activity    index.html?s=activity                 820 680 2
listening   desk                                      1280 760 1
working     desk                                      1280 760 1
confirm     desk                                      1280 760 1
done        desk                                      1280 760 1
teach       desk                                      1280 760 1
panel       desk                                      1280 760 1
spark       tools/shots/spark.html                960 150 2
"
echo "$shots" | while read -r name page width height scale; do
  [ -n "$name" ] || continue
  if [ $# -gt 0 ]; then
    case " $* " in *" $name "*) ;; *) continue ;; esac
  fi
  if [ "$page" = desk ]; then
    "$work/desk" "$name" "$work/$name.png" "$root" >/dev/null
  else
    "$work/shoot" "http://localhost:1431/$page" "$width" "$height" "$work/$name.png" "$scale" >/dev/null
  fi
  # A page taller than the window stretches the beach behind it past its
  # drawings; the last strip below the panel is left off.
  tall=$(sips -g pixelHeight "$work/$name.png" | awk '/pixelHeight/ {print $2}')
  wide=$(sips -g pixelWidth "$work/$name.png" | awk '/pixelWidth/ {print $2}')
  if [ "$tall" -gt $((height * scale)) ]; then
    sips -c $((tall - 50 * scale)) "$wide" --cropOffset 0 0 "$work/$name.png" >/dev/null
  fi
  sips -s format jpeg -s formatOptions 86 "$work/$name.png" --out "$out/$name.jpg" >/dev/null
  echo "$name"
done
