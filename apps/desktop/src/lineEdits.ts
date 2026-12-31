/** `text` with `edit` made to each of its lines, and how many lines that changed. */
export function editLines(text: string, edit: (line: string) => string): { text: string; lines: number } {
  const before = text.split("\n");
  const after = before.map(edit);
  return { text: after.join("\n"), lines: after.filter((line, i) => line !== before[i]).length };
}
