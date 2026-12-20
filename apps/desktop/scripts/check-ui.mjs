import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { buildDesignSystem } from "./design-system.mjs";
import { TOKENS_CSS, tokensCss } from "./tokens-css.mjs";

const root = new URL("..", import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1");
const src = join(root, "src");
const debtPath = join(root, "ui-debt.json");

const RULES = {
  screenCss: { says: "screens are laid out with src/ui components and token utilities, not their own CSS file", finds: (path) => path.startsWith("src/screens/") && path.endsWith(".module.css") },
  rawControls: { says: "screens use src/ui controls, not raw <button>, <input>, <select> or <textarea>", finds: (path, text) => path.startsWith("src/screens/") && path.endsWith(".tsx") && /<(button|input|select|textarea)\b/.test(text) },
  rawSizes: { says: "spacing, text sizes and corners come from tokens.json, not px or numbers written in place", finds: (path, text) => !TOKEN_FILES.has(path) && /\.(css|tsx)$/.test(path) && (WRITTEN_SIZE.test(text) || WRITTEN_SIZE_PROP.test(text)) },
  mantine: { says: "the app uses src/ui, not Mantine", finds: (path, text) => /\.tsx?$/.test(path) && /from "@mantine\//.test(text) },
  radix: { says: "the app uses src/ui, not Radix", finds: (path, text) => /\.tsx?$/.test(path) && /from "radix-ui"/.test(text) },
  rawColours: { says: "colours come from tokens.json, not hex, rgb() or hsl() written in place", finds: (path, text) => !TOKEN_FILES.has(path) && !path.startsWith(MOCK_CONTENT) && !path.startsWith(COLOUR_PICKER) && /\.(css|tsx?)$/.test(path) && /#[0-9a-fA-F]{3,8}\b|\b(rgba?|hsla?)\(/.test(text) },
};
const WRITTEN_SIZE = /(?<![\w-])(?:font-size|row-gap|column-gap|gap|padding(?:-[a-z]+)?|margin(?:-[a-z]+)?|border-radius)\s*:\s*[^;"}`]*?(?<![\w.])[1-9]\d*(?:\.\d+)?px/;
const WRITTEN_SIZE_PROP = /\b(?:gap|rowGap|columnGap|p[xytblr]?|m[xytblr]?|fz|radius)=\{[1-9][\d.]*\}|\b(?:gap|rowGap|columnGap|padding|margin|fontSize|borderRadius)(?:Top|Bottom|Left|Right|Inline|Block)?: [1-9][\d.]*\b/;
const UI_LIBRARY = "src/ui/";
/** Tailwind classes such as p-[13px] or bg-[#fff] that bypass the tokens */
const ARBITRARY_VALUE = /(?<![\w$-])((?:[a-z]+-)+\[[^\]\s"'`]+\])(?![\w:-])/g;
/** Odd fixed sizes, such as a 26px tag, are allowed inside a component; colours and spacing never are */
const COMPONENT_SIZE = /^(?:min-|max-)?(?:w|h|size)-\[\d+(?:\.\d+)?px\]$/;
/** Mock mode draws pretend keyboard content: pictures, not app colours */
const MOCK_CONTENT = "src/mock/";
/** The colour picker draws the colours themselves (a hue spectrum, black to white), not app colours */
const COLOUR_PICKER = "src/ui/colorField.";
const TOKEN_FILES = new Set(["src/tokens.json", "src/ui/tokens.css", "src/tokenVariables.ts", "src/bindings.ts"]);

function files(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? files(join(dir, e.name)) : [join(dir, e.name)]));
}

const found = Object.fromEntries(Object.keys(RULES).map((rule) => [rule, []]));
for (const file of files(src)) {
  const path = relative(root, file).replaceAll("\\", "/");
  const text = readFileSync(file, "utf8");
  for (const [rule, { finds }] of Object.entries(RULES)) if (finds(path, text)) found[rule].push(path);
}

if (process.argv.includes("--write-debt")) {
  writeFileSync(debtPath, JSON.stringify(found, null, 2) + "\n");
  process.exit(0);
}

const debt = JSON.parse(readFileSync(debtPath, "utf8"));
if (process.argv.includes("--prune")) {
  for (const rule of Object.keys(RULES)) debt[rule] = (debt[rule] ?? []).filter((path) => found[rule].includes(path));
  writeFileSync(debtPath, JSON.stringify(debt, null, 2) + "\n");
}
const problems = [];
if (readFileSync(TOKENS_CSS, "utf8") !== tokensCss()) problems.push("src/ui/tokens.css: is stale, run pnpm tokens");
for (const file of files(src).filter((f) => /\.tsx?$/.test(f))) {
  const path = relative(root, file).replaceAll("\\", "/");
  const text = readFileSync(file, "utf8");
  if (!path.startsWith(UI_LIBRARY) && /from "react-aria-components"/.test(text)) problems.push(`${path}: React Aria is used through src/ui, not directly`);
  for (const [, value] of text.matchAll(ARBITRARY_VALUE)) if (!(path.startsWith(UI_LIBRARY) && COMPONENT_SIZE.test(value))) problems.push(`${path}: ${value} is a value written in place; use a token utility`);
}
for (const file of files(src).filter((f) => f.endsWith(".tsx") || f.endsWith(".ts"))) {
  for (const [, css] of readFileSync(file, "utf8").matchAll(/from "(\.{1,2}\/[^"]+\.css)"/g))
    if (!existsSync(join(dirname(file), css))) problems.push(`${relative(root, file).replaceAll("\\", "/")}: imports ${css}, which does not exist`);
}
for (const [rule, { says }] of Object.entries(RULES)) {
  const listed = new Set(debt[rule] ?? []);
  for (const path of found[rule]) if (!listed.has(path)) problems.push(`${path}: ${says}`);
  for (const path of listed) if (!found[rule].includes(path)) problems.push(`${path}: is clean now, take it out of ui-debt.json "${rule}"`);
}
const tokenNames = new Set([...(await buildDesignSystem()).files["tokens.css"].matchAll(/^\s+--([a-z0-9-]+):/gm)].map((m) => m[1]));
for (const file of files(join(root, "design")).filter((f) => /\.(css|html)$/.test(f))) {
  const text = readFileSync(file, "utf8");
  const own = new Set([...text.matchAll(/--([a-zA-Z0-9-]+)\s*:/g)].map((m) => m[1]));
  for (const [, name] of text.matchAll(/var\(--([a-zA-Z0-9-]+)/g))
    if (!tokenNames.has(name) && !own.has(name)) problems.push(`${relative(root, file).replaceAll("\\", "/")}: --${name} is not a design token`);
}
if (problems.length) {
  console.error(problems.join("\n"));
  process.exit(1);
}
console.log(`UI check passed. Still to move: ${Object.entries(found).map(([rule, list]) => `${list.length} ${rule}`).join(", ")}.`);
