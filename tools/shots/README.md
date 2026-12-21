# Screenshots for the README

`tools/shots/build.sh` takes the pictures in `assets/readme/shots/` (macOS only).

They are the app's real pages (`index.html`, `bar.html`, `panel.html`, `overlay.html`), drawn by
WebKit in a window of the tool's own. The Rust side is not running: `mock.ts` answers the pages'
questions with made-up data, typed against the same types the pages use. A program may capture
its own windows, so no Screen Recording permission is needed.

- `mock.ts`: the stand-in, and which tab or step each main-window picture shows (`?s=<scene>`).
- `desk.html`, `desk.ts`: Juvo's bar, panel and overlay over its test page, as on a desktop. The
  desktop, the app window, the glass behind the bar and the arrow pointer are drawn here; in the
  app they come from the system.
- `spark.html`: every shape of the Spark, drawn by `src/spark.ts`.
- `shoot.swift`: shows a page and captures the window.

Take one picture again with `tools/shots/build.sh <name>`, for example `tools/shots/build.sh try`.
