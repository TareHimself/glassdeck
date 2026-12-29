/** `problem` with each long list of texts, such as every key's id, cut to its first five. `with_short_lists` does the same for `check`. */
export function withShortLists(problem: string): string {
  return problem.replace(/((?:"[^"']*" \| ){5})(?:"[^"']*"(?: \| )?)*(?:[^']*\*TRUNCATED\*)?/g, "$1...");
}
