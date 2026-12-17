import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const [dir, ...flags] = process.argv.slice(2);
if (!dir) throw new Error("usage: node scripts/check-boards.mjs <canvas folder> [--write-debt | --prune]");
const debtPath = join(dir, "board-debt.json");
const SHARED = new Set(["tokens.css", "ui.css"]);
const COLOUR = /#[0-9a-fA-F]{3,8}\b|\b(rgba?|hsla?)\(/g;

const found = {};
for (const name of readdirSync(dir).filter((n) => n.endsWith(".dc.html") && !SHARED.has(n))) {
  const text = readFileSync(join(dir, name), "utf8");
  const count = text.match(COLOUR)?.length ?? 0;
  const linked = text.includes("./tokens.css") && text.includes("./ui.css");
  found[name] = { colours: count, linked };
}

if (flags.includes("--write-debt")) {
  writeFileSync(debtPath, JSON.stringify(Object.fromEntries(Object.entries(found).filter(([, f]) => f.colours > 0).map(([n, f]) => [n, f.colours])), null, 1) + "\n");
  process.exit(0);
}

const debt = JSON.parse(readFileSync(debtPath, "utf8"));
if (flags.includes("--prune")) {
  for (const [name, { colours }] of Object.entries(found)) if (colours < (debt[name] ?? 0)) debt[name] = colours;
  for (const name of Object.keys(debt)) if (!debt[name]) delete debt[name];
  writeFileSync(debtPath, JSON.stringify(debt, null, 1) + "\n");
}
const problems = [];
for (const [name, { colours, linked }] of Object.entries(found)) {
  if (!linked) problems.push(`${name}: link ./tokens.css and ./ui.css`);
  const allowed = debt[name] ?? 0;
  if (colours > allowed) problems.push(`${name}: ${colours} written colours, ${allowed} allowed; use tokens.css variables`);
  if (colours < allowed) problems.push(`${name}: down to ${colours} written colours, lower board-debt.json to match`);
}
if (problems.length) {
  console.error(problems.join("\n"));
  process.exit(1);
}
const left = Object.values(found).reduce((n, f) => n + f.colours, 0);
console.log(`Board check passed. ${left} written colours left in ${Object.values(found).filter((f) => f.colours).length} boards.`);
