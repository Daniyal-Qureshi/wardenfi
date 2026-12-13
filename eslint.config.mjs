// Lint rules for the web UI in app/ui.
import js from "@eslint/js";
import globals from "globals";

// common.js is loaded first on both pages and defines these for main.js and panel.js.
const fromCommon = Object.fromEntries(
  [
    "invoke",
    "listen",
    "$",
    "rate",
    "bytes",
    "esc",
    "setNickname",
    "displayName",
    "isUp",
    "NOT_RESPONDING",
  ].map((name) => [name, "readonly"]),
);

export default [
  js.configs.recommended,
  {
    files: ["app/ui/*.js"],
    languageOptions: { sourceType: "script", globals: globals.browser },
    rules: {
      eqeqeq: "error",
      "no-var": "error",
      "prefer-const": "error",
    },
  },
  { files: ["app/ui/main.js", "app/ui/panel.js"], languageOptions: { globals: fromCommon } },
  {
    files: ["app/ui/tests/**/*.mjs"],
    languageOptions: { sourceType: "module", globals: globals.node },
  },
];
