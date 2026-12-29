import { expect, test } from "@playwright/test";
import { withShortLists } from "../src/lsp/shortLists";

test("a long list of texts in an error is cut short", () => {
  for (const last of ['"', '"... *TRUNCATED*', "... *TRUNCATED*", '" | ... *TRUNCATED*']) {
    const problem = `Expected this to be '"A" | "B" | "C" | "D" | "E" | "F" | "G${last}', but got '"X"'`;
    expect(withShortLists(problem)).toBe(`Expected this to be '"A" | "B" | "C" | "D" | "E" | ...', but got '"X"'`);
  }
  for (const short of [`Expected this to be '"A" | "B"', but got 'number'`, "Unknown global 'x'"]) expect(withShortLists(short)).toBe(short);
});
