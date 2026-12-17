import { readFileSync, writeFileSync } from "node:fs";
import { tokenVariables } from "../src/tokenVariables.ts";

const out = process.argv[2];
if (!out) throw new Error("usage: node scripts/board-tokens.mjs <path to tokens.css>");
const tokens = JSON.parse(readFileSync(new URL("../src/tokens.json", import.meta.url), "utf8"));
const lines = Object.entries(tokenVariables(tokens)).map(([name, value]) => `  ${name}: ${value};`);
writeFileSync(out, `/* Made from apps/desktop/src/tokens.json by scripts/board-tokens.mjs. */\n:root {\n${lines.join("\n")}\n}\n`);
