import js from "@eslint/js";
import globals from "globals";
import tseslint from "typescript-eslint";

export default tseslint.config(
  // `._*` are macOS metadata files on exFAT drives, not source.
  { ignores: ["dist/", "node_modules/", "src-tauri/", "target/", "coverage/", "**/._*"] },
  js.configs.recommended,
  ...tseslint.configs.strictTypeChecked,
  {
    languageOptions: {
      globals: { ...globals.browser },
      parserOptions: {
        projectService: { allowDefaultProject: ["eslint.config.js", "tools/*/*.mjs"] },
        tsconfigRootDir: import.meta.dirname,
      },
    },
  },
  {
    files: ["eslint.config.js", "tools/**/*.mjs"],
    ...tseslint.configs.disableTypeChecked,
  },
  // Build scripts run in Node, not in the app's window.
  { files: ["tools/**/*.mjs"], languageOptions: { globals: { ...globals.node } } },
);
