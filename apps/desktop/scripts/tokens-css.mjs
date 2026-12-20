import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const root = new URL("..", import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1");
export const TOKENS_CSS = join(root, "src", "ui", "tokens.css");
const HEADER = "/* Generated from src/tokens.json by scripts/tokens-css.mjs. Run `pnpm tokens` after changing tokens.json. */";

const px = (n) => `${n}px`;
const entries = (group) => Object.entries(group);

/** Token variables, and a Tailwind theme of only those: radii, text sizes and shadows share Tailwind's names. */
export function tokensCss(tokens = JSON.parse(readFileSync(join(root, "src", "tokens.json"), "utf8"))) {
  const own = [
    ...entries(tokens.color).map(([k, v]) => [`--${k}`, v]),
    ...entries(tokens.space).map(([k, v]) => [`--space-${k}`, px(v)]),
    ...entries(tokens.controlHeight).map(([k, v]) => [`--control-${k}`, px(v)]),
    ...entries(tokens.fontWeight).map(([k, v]) => [`--weight-${k}`, String(v)]),
    ["--font", tokens.font.body],
    ["--mono", tokens.font.mono],
    ["--line-height", String(tokens.lineHeight)],
  ];
  const theme = [
    ...entries(tokens.color).map(([k]) => [`--color-${k}`, `var(--${k})`]),
    ["--color-transparent", "transparent"],
    ["--color-current", "currentColor"],
    ["--color-inherit", "inherit"],
    ["--spacing-0", "0px"],
    ["--spacing-px", "1px"],
    ...entries(tokens.space).map(([k]) => [`--spacing-${k}`, `var(--space-${k})`]),
    ...entries(tokens.controlHeight).map(([k]) => [`--spacing-control-${k}`, `var(--control-${k})`]),
    ["--radius-none", "0px"],
    ...entries(tokens.radius).map(([k, v]) => [`--radius-${k}`, px(v)]),
    ...entries(tokens.fontSize).flatMap(([k, v]) => [
      [`--text-${k}`, px(v)],
      [`--text-${k}--line-height`, "var(--line-height)"],
    ]),
    ...entries(tokens.fontWeight).map(([k]) => [`--font-weight-${k}`, `var(--weight-${k})`]),
    ["--font-body", "var(--font)"],
    ["--font-mono", "var(--mono)"],
    ["--leading-none", "1"],
    ["--leading-normal", "var(--line-height)"],
    ...entries(tokens.shadow).map(([k, v]) => [`--shadow-${k}`, v]),
    ["--leading-tight", "1.1"],
    ["--tracking-tight", "-0.02em"],
    ["--container-cards-2", "680px"],
    ["--container-cards-3", "1020px"],
    ["--container-cards-4", "1360px"],
  ];
  const block = (list) => list.map(([k, v]) => `  ${k}: ${v};`).join("\n");
  return `${HEADER}\n:root {\n${block(own)}\n}\n\n@theme static {\n  --*: initial;\n${block(theme)}\n}\n`;
}

if (process.argv[1] && import.meta.url.endsWith(process.argv[1].replaceAll("\\", "/").split("/").pop())) {
  writeFileSync(TOKENS_CSS, tokensCss());
  console.log(`wrote ${TOKENS_CSS}`);
}
