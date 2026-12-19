import { defineConfig } from "vite";

// Tauri expects a fixed port and must not clear its own output.
export default defineConfig({
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  envPrefix: ["VITE_", "TAURI_ENV_"],
  build: {
    target: "es2022",
    outDir: "dist",
    emptyOutDir: true,
    rolldownOptions: {
      input: {
        main: "index.html",
        fixture: "fixture.html",
        overlay: "overlay.html",
        bar: "bar.html",
        panel: "panel.html",
      },
    },
  },
});
