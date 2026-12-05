import { ExpressiveCodeAnnotation, definePlugin } from "@astrojs/starlight/expressive-code";
import { h } from "@astrojs/starlight/expressive-code/hast";

class TypeLink extends ExpressiveCodeAnnotation {
  constructor(href, inlineRange) {
    super({ inlineRange, renderPhase: "latest" });
    this.href = href;
  }

  render({ nodesToTransform }) {
    return nodesToTransform.map((node) => h("a", { href: this.href }, node));
  }
}

/** Links the type names in a reference signature; glassdeck-docs writes each as `link="line:start-end href"`. */
export const typeLinks = () =>
  definePlugin({
    name: "type-links",
    hooks: {
      annotateCode: ({ codeBlock }) => {
        for (const option of codeBlock.metaOptions.getStrings("link")) {
          const [, line, start, end, href] = option.match(/^(\d+):(\d+)-(\d+) (\S+)$/) ?? [];
          const shown = codeBlock.getLine(Number(line));
          const name = shown?.text.slice(Number(start), Number(end));
          if (!href || !/^\w+$/.test(name ?? "")) throw new Error(`link="${option}" isn't a type name in:\n${codeBlock.code}`);
          shown.addAnnotation(new TypeLink(href, { columnStart: Number(start), columnEnd: Number(end) }));
        }
      },
    },
  });
