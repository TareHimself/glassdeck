import type Tokens from "./tokens.json";

const px = (n: number) => `${n}px`;
const group = (prefix: string, values: Record<string, number>) => Object.entries(values).map(([k, v]) => [`--${prefix}-${k}`, px(v)]);

/** Every token as a CSS variable: colours as --<name>, the rest as --<group>-<name>. The app and the design boards both use this list. */
export function tokenVariables(tokens: typeof Tokens): Record<string, string> {
  return Object.fromEntries([
    ...Object.entries(tokens.color).map(([k, v]) => [`--${k}`, v]),
    ...group("radius", tokens.radius),
    ...group("space", tokens.space),
    ...group("text", tokens.fontSize),
    ...group("control", tokens.controlHeight),
    ...Object.entries(tokens.shadow).map(([k, v]) => [`--shadow-${k}`, v]),
    ...Object.entries(tokens.fontWeight).map(([k, v]) => [`--weight-${k}`, String(v)]),
    ["--line-height", String(tokens.lineHeight)],
    ["--font", tokens.font.body],
    ["--mono", tokens.font.mono],
  ]) as Record<string, string>;
}
