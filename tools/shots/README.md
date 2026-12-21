# Screenshots for the README

`tools/shots/build.sh` takes the pictures in `assets/readme/shots/` (macOS only).

They are the app's real pages (`index.html`, `bar.html`, `panel.html`, `overlay.html`), drawn by
WebKit in a window of the tool's own. The Rust side is not running: `mock.ts` answers the pages'
questions with made-up data, typed against the same types the pages use. A program may capture
its own windows, so no Screen Recording permission is needed.

- `mock.ts`: the stand-in, and which tab or step each main-window picture shows (`?s=<scene>`).
- `desk.swift`: Juvo's bar, panel and overlay, each in a window of its own, over a real browser
  window (AppKit and WebKit) that loads a real website (Wikipedia, so it needs the internet), on
  a macOS wallpaper with the system's own arrow pointer. Not real: the menu bar strip is drawn,
  the browser is the tool's own and not Chrome, and the frosted glass behind Juvo's windows is
  made by blurring what is behind them, as the system would. What the bar says is scripted.
- `spark.html`: every shape of the Spark, drawn by `src/spark.ts`.
- `shoot.swift`: shows a page and captures the window.

Take one picture again with `tools/shots/build.sh <name>`, for example `tools/shots/build.sh try`.
