import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { compile } from "tailwindcss";
import * as look from "../src/ui/looks.ts";

const APP = join(dirname(fileURLToPath(import.meta.url)), "..");

/** A recipe's classes with one state prefix taken off, for boards that mark the state with a class such as .on */
const unprefixed = (recipe, prefix) => recipe.replaceAll(prefix, "");

const BUTTON_DEFAULT = ":where(:not(.quiet, .filled, .attention, .warn-outline, .danger, .done))";

/** Each board class and the app recipe it is drawn with. */
const BOARD_CLASSES = [
  [".btn", [look.BUTTON_BASE, look.BUTTON_SIZE.md]],
  [`.btn${BUTTON_DEFAULT}`, [look.BUTTON_VARIANT.secondary, look.BUTTON_WEIGHT.secondary]],
  [".btn.quiet", [look.BUTTON_VARIANT.quiet, look.BUTTON_WEIGHT.quiet]],
  [".btn.filled", [look.BUTTON_VARIANT.primary, look.BUTTON_WEIGHT.primary]],
  [".btn.filled.saved", [look.BUTTON_VARIANT.saved, look.BUTTON_WEIGHT.saved]],
  [".btn.attention", [look.BUTTON_VARIANT.attention, look.BUTTON_WEIGHT.attention]],
  [".btn.warn-outline", [look.BUTTON_VARIANT.warnOutline, look.BUTTON_WEIGHT.warnOutline]],
  [".btn.danger", [look.BUTTON_VARIANT.danger, look.BUTTON_WEIGHT.danger]],
  [".btn.danger.solid", [look.BUTTON_VARIANT.dangerSolid, look.BUTTON_WEIGHT.dangerSolid]],
  [".btn.done", [look.BUTTON_VARIANT.done, look.BUTTON_WEIGHT.done]],
  [".btn.small", [look.BUTTON_SIZE.sm]],
  [".btn.compact", [look.BUTTON_SIZE.compact]],
  [".btn.row", [look.BUTTON_SIZE.row, look.ROW_WEIGHT]],
  [".icon-btn", [look.ICON_BUTTON_BASE, look.ICON_LOOK.quiet, look.ICON_SIZE.xs]],
  [".icon-btn.boxed", [look.ICON_LOOK.boxed, look.ICON_SIZE.sm]],
  [".input", [look.INPUT_BASE, look.INPUT_VARIANT.plain]],
  [".input.compact", [look.INPUT_VARIANT.compact]],
  [".input.code", [look.INPUT_VARIANT.code]],
  [".search-box", [look.SEARCH_BOX]],
  [".search-input", [look.SEARCH_INPUT]],
  [".segments", [look.SEGMENT_TRACK]],
  [".segment", [look.SEGMENT, look.SEGMENT_SIZE.normal]],
  [".segments.compact .segment", [look.SEGMENT_SIZE.compact]],
  [".segment.on, .segment[aria-selected=\"true\"], .segment[aria-pressed=\"true\"]", [unprefixed(look.SEGMENT_PICKED, "data-selected:")]],
  [".segments.fill", ["self-stretch"]],
  [".segments.fill .segment", ["flex-1"]],
  [".card", [look.SURFACE, look.CARD]],
  [".section-title", [look.SECTION_TITLE]],
  [".setting-label", [look.SETTING_LABEL]],
  [".back", [look.QUIET_LINK]],
];

/** The theme block from the app's tokens, the part that names the utilities. */
function themeBlock() {
  const tokens = readFileSync(join(APP, "src/ui/tokens.css"), "utf8");
  const start = tokens.indexOf("@theme");
  if (start < 0) throw new Error("src/ui/tokens.css has no @theme block");
  return tokens.slice(start);
}

/** The boards' component classes, compiled by Tailwind from the same recipes as the app's components. */
export async function boardClassesCss() {
  const rules = BOARD_CLASSES.map(([selector, recipes]) => `${selector} { @apply ${recipes.join(" ")}; }`);
  const compiler = await compile(`${themeBlock()}\n${rules.join("\n")}`, {
    base: APP,
    loadStylesheet: async (id) => {
      throw new Error(`board classes import nothing, but asked for ${id}`);
    },
  });
  return compiler.build([]);
}
