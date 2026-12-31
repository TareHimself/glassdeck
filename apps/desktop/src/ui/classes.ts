import { extendTailwindMerge } from "tailwind-merge";
import tokens from "../tokens.json" with { type: "json" };

const names = (group: Record<string, unknown>) => Object.keys(group);

/** Knows our token names, so it can tell text-md (a size) from text-muted (a colour). */
const merge = extendTailwindMerge({
  extend: {
    theme: {
      color: [...names(tokens.color), "transparent", "current", "inherit"],
      spacing: [...names(tokens.space), ...names(tokens.controlHeight).map((k) => `control-${k}`), "0", "px"],
      radius: [...names(tokens.radius), "none"],
      text: names(tokens.fontSize),
      "font-weight": names(tokens.fontWeight),
      shadow: names(tokens.shadow),
      leading: ["none", "normal", "tight"],
      tracking: ["tight"],
      container: ["cards-2", "cards-3", "cards-4"],
    },
  },
});

/** Joins class names; where two set the same thing, the later one wins. */
export function classes(...names: (string | false | null | undefined)[]): string {
  return merge(...names);
}
