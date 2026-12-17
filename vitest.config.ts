import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    environment: "jsdom",
    include: ["src/**/*.test.ts"],
    // macOS metadata files on exFAT drives, not tests.
    exclude: ["**/node_modules/**", "**/._*"],
  },
});
