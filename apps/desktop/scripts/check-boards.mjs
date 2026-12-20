import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { buildDesignSystem, NAMESPACE } from "./design-system.mjs";

const [dir, ...flags] = process.argv.slice(2);
if (!dir) throw new Error("usage: node scripts/check-boards.mjs <canvas folder> [--write-debt | --prune]");
const debtPath = join(dir, "board-debt.json");
const COPY = join(dir, "ds", NAMESPACE);
const LINKS = [`./ds/${NAMESPACE}/tokens.css`, `./ds/${NAMESPACE}/components/bundle.css`];
const OLD_LINKS = ['href="./tokens.css"', 'href="./ui.css"'];
const COLOUR = /#[0-9a-fA-F]{3,8}\b|\b(rgba?|hsla?)\(/g;
/** A size written in px where a token belongs: text size, line height, spacing and corners. */
const SIZE = /(?:font-size|line-height|gap|row-gap|column-gap|padding(?:-[a-z]+)?|margin(?:-[a-z]+)?|border-radius)\s*:\s*[^;"}]*?\b\d+(?:\.\d+)?px/g;
const KINDS = ["colours", "sizes"];

const problems = [];
const { files } = (await buildDesignSystem());
for (const path of ["tokens.css", "components/bundle.css"]) {
  let copy = null;
  try {
    copy = readFileSync(join(COPY, path), "utf8");
  } catch {
    problems.push(`ds/${NAMESPACE}/${path} is missing: copy the design system onto the canvas`);
    continue;
  }
  if (copy !== files[path]) problems.push(`ds/${NAMESPACE}/${path} is older than the code: run scripts/design-system.mjs, update the design system and copy it onto the canvas`);
}
for (const path of Object.keys(files).filter((p) => p.startsWith("fonts/"))) {
  if (!existsSync(join(COPY, path))) problems.push(`ds/${NAMESPACE}/${path} is missing: copy the design system onto the canvas`);
}
const tokenNames = new Set([...files["tokens.css"].matchAll(/^\s+--([a-z0-9-]+):/gm)].map((m) => m[1]));

const found = {};
for (const name of readdirSync(dir).filter((n) => n.endsWith(".dc.html"))) {
  const text = readFileSync(join(dir, name), "utf8");
  const own = new Set([...text.matchAll(/--([a-zA-Z0-9-]+)\s*:/g)].map((m) => m[1]));
  const unknown = [...new Set([...text.matchAll(/var\(--([a-zA-Z0-9-]+)/g)].map((m) => m[1]))].filter((v) => !tokenNames.has(v) && !own.has(v));
  found[name] = {
    colours: text.match(COLOUR)?.length ?? 0,
    sizes: text.match(SIZE)?.length ?? 0,
    linked: LINKS.every((l) => text.includes(l)) && !OLD_LINKS.some((l) => text.includes(l)),
    unknown,
  };
}

const counts = (f) => Object.fromEntries(KINDS.map((k) => [k, f[k]]).filter(([, n]) => n > 0));
if (flags.includes("--write-debt")) {
  writeFileSync(debtPath, JSON.stringify(Object.fromEntries(Object.entries(found).map(([n, f]) => [n, counts(f)]).filter(([, c]) => Object.keys(c).length)), null, 1) + "\n");
  process.exit(0);
}

const debt = JSON.parse(readFileSync(debtPath, "utf8"));
const allowed = (name, kind) => debt[name]?.[kind] ?? 0;
if (flags.includes("--prune")) {
  for (const [name, f] of Object.entries(found)) for (const kind of KINDS) if (f[kind] < allowed(name, kind)) debt[name][kind] = f[kind];
  for (const name of Object.keys(debt)) {
    for (const kind of KINDS) if (!debt[name][kind]) delete debt[name][kind];
    if (!Object.keys(debt[name]).length) delete debt[name];
  }
  writeFileSync(debtPath, JSON.stringify(debt, null, 1) + "\n");
}
for (const [name, f] of Object.entries(found)) {
  if (!f.linked) problems.push(`${name}: link ${LINKS.join(" and ")}, and nothing else of the shared styles`);
  if (f.unknown.length) problems.push(`${name}: ${f.unknown.map((v) => `--${v}`).join(", ")} is not a design token`);
  for (const kind of KINDS) {
    const limit = allowed(name, kind);
    if (f[kind] > limit) problems.push(`${name}: ${f[kind]} written ${kind}, ${limit} allowed; use the design system's tokens`);
    if (f[kind] < limit) problems.push(`${name}: down to ${f[kind]} written ${kind}, lower board-debt.json to match`);
  }
}
if (problems.length) {
  console.error(problems.join("\n"));
  process.exit(1);
}
const left = (kind) => Object.values(found).reduce((n, f) => n + f[kind], 0);
console.log(`Board check passed. The canvas copy matches the code. ${left("colours")} written colours and ${left("sizes")} written sizes left in ${Object.values(found).filter((f) => f.colours || f.sizes).length} boards.`);
