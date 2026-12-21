// Serves the app's own pages with a stand-in for the Rust side, so the
// README's screenshots can be taken without the app running. See README.md
// in this folder.
import { defineConfig, type Plugin } from "vite";

/** Puts the stand-in first on every page, before the page's own script. */
function standIn(): Plugin {
  return {
    name: "juvo-shots-stand-in",
    transformIndexHtml: {
      order: "pre",
      handler: () => [
        {
          tag: "script",
          attrs: { type: "module", src: "/tools/shots/mock.ts" },
          injectTo: "head-prepend",
        },
      ],
    },
  };
}

export default defineConfig({
  clearScreen: false,
  server: { port: 1431, strictPort: true },
  plugins: [standIn()],
});
