import { readFileSync } from "node:fs";
import importX, { createNodeResolver } from "eslint-plugin-import-x";
import reactHooks from "eslint-plugin-react-hooks";
import tseslint from "typescript-eslint";
import { noOwnText } from "./scripts/no-own-text.mjs";

const APP = "apps/desktop";
const LONGEST_FUNCTION = 100;
const TESTS = ["e2e/**"];
/** A leading underscore says a name is left unused on purpose. */
const UNUSED_BY_NAME = { argsIgnorePattern: "^_", varsIgnorePattern: "^_" };

const { folders } = JSON.parse(readFileSync(new URL("../../.charter/config.json", import.meta.url), "utf8"));
const appFolders = folders.filter(({ path }) => path === APP || path.startsWith(`${APP}/`));

const fromApp = (path) => `.${path.slice(APP.length)}`;
const codeIn = (path) => `${path}/**/*.{js,mjs,ts,tsx}`.slice(APP.length + 1);
const nestedIn = (path) => appFolders.filter((folder) => folder.path.startsWith(`${path}/`)).map((folder) => folder.path);

/** Refuses every import from one folder of the map into another that its `mayImport` doesn't list. */
const folderMap = appFolders.map((home) => ({
  files: [codeIn(home.path)],
  ignores: [...nestedIn(home.path).map(codeIn), ...TESTS],
  rules: {
    "import-x/no-restricted-paths": [
      "error",
      {
        basePath: import.meta.dirname,
        zones: appFolders
          .filter((folder) => folder !== home && !home.mayImport.includes(folder.path))
          .map((folder) => ({
            target: fromApp(home.path),
            from: fromApp(folder.path),
            except: [...nestedIn(folder.path).map((path) => `.${path.slice(folder.path.length)}`), "./node_modules"],
            message: `.charter/config.json doesn't let ${home.path} import from ${folder.path}, which holds ${folder.holds}.`,
          })),
      },
    ],
  },
}));

export default tseslint.config(
  { ignores: ["dist", "src-tauri", "src/generated", "src/bindings.ts", "design", "test-results", "playwright-report"] },
  { linterOptions: { reportUnusedDisableDirectives: "error" } },
  {
    plugins: { "import-x": importX },
    settings: { "import-x/resolver-next": [createNodeResolver({ extensions: [".ts", ".tsx", ".js", ".mjs", ".json"] })] },
    rules: { "max-lines-per-function": ["error", { max: LONGEST_FUNCTION, skipBlankLines: true, skipComments: true }] },
  },
  {
    files: ["src/**/*.{ts,tsx}"],
    extends: [tseslint.configs.recommendedTypeChecked, reactHooks.configs.flat.recommended],
    rules: { "react-hooks/exhaustive-deps": "error" },
    languageOptions: { parserOptions: { projectService: true, tsconfigRootDir: import.meta.dirname } },
  },
  {
    files: ["src/**/*.{ts,tsx}"],
    ignores: ["src/mock/**", "src/ui/stories/**", "src/texts/**"],
    plugins: { glassdeck: { rules: { "no-own-text": noOwnText } } },
    rules: { "glassdeck/no-own-text": "error" },
  },
  { files: ["e2e/**/*.ts", "*.ts"], extends: [tseslint.configs.recommended] },
  { files: ["**/*.{ts,tsx}"], rules: { "@typescript-eslint/no-unused-vars": ["error", UNUSED_BY_NAME] } },
  // It rejects with plain values, as Tauri's commands do.
  { files: ["src/mock/**"], rules: { "@typescript-eslint/only-throw-error": "off", "@typescript-eslint/prefer-promise-reject-errors": "off" } },
  ...folderMap,
);
