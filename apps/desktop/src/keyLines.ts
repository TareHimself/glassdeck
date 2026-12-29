export type LineRange = { from: number; to: number };

const indentOf = (line: string) => line.length - line.trimStart().length;

/** A statement's lines: to the `end` at its own indent when it opens a function, else just its own. */
function statementAt(lines: string[], at: number): LineRange {
  const line = lines[at] ?? "";
  if (!/\bfunction\b[^\n]*\)\s*(:.*)?$/.test(line)) return { from: at + 1, to: at + 1 };
  const close = lines.findIndex((other, i) => i > at && indentOf(other) === indentOf(line) && /^\s*end\b/.test(other));
  return { from: at + 1, to: (close < 0 ? at : close) + 1 };
}

/** Where a scripted key is declared in `config.luau`, and everything about it in `keyboard.luau`. */
export function keyLines(text: string, key: string): LineRange[] {
  const lines = text.split("\n");
  const declared = new RegExp(`^\\s*action\\(\\s*["']${key}["']`);
  const named = new RegExp(`\\bscript\\.actions\\.${key}\\b`);
  const variable = lines.map((line) => new RegExp(`^\\s*local\\s+(\\w+)\\s*=\\s*script\\.actions\\.${key}\\s*$`).exec(line)?.[1]).find(Boolean);
  const onVariable = variable ? new RegExp(`^\\s*${variable}\\.on_\\w+\\(`) : null;
  return lines.flatMap((line, i) => (declared.test(line) || named.test(line) || onVariable?.test(line) ? [statementAt(lines, i)] : []));
}
