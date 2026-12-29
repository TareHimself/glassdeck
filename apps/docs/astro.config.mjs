import { readFileSync } from "node:fs";
import { defineConfig, passthroughImageService } from "astro/config";
import starlight from "@astrojs/starlight";
import { typeLinks } from "./src/type-links.mjs";

const codeTheme = JSON.parse(readFileSync(new URL("./src/code-theme.json", import.meta.url), "utf8"));
const reference = (label, folder) => ({ label, items: [{ autogenerate: { directory: `main/reference/${folder}` } }] });

export default defineConfig({
  site: "https://tarehimself.github.io",
  base: "/glassdeck",
  redirects: { "/": "/glassdeck/main/" },
  markdown: { smartypants: false },
  // The pictures are small PNGs already, so they're served as they are, without sharp.
  image: { service: passthroughImageService() },
  integrations: [
    starlight({
      title: "Glassdeck Docs",
      favicon: "/favicon.svg",
      social: [{ icon: "github", label: "GitHub", href: "https://github.com/TareHimself/glassdeck" }],
      customCss: ["./src/styles/glassdeck.css"],
      markdown: { headingLinks: false },
      routeMiddleware: "./src/route-data.ts",
      components: {
        Head: "./src/components/Head.astro",
        Header: "./src/components/Header.astro",
        Sidebar: "./src/components/Sidebar.astro",
        PageTitle: "./src/components/PageTitle.astro",
        Banner: "./src/components/Banner.astro",
        ThemeSelect: "./src/components/Empty.astro",
        ThemeProvider: "./src/components/Empty.astro",
      },
      expressiveCode: {
        themes: [codeTheme],
        useStarlightUiThemeColors: false,
        // A linked stylesheet comes in a moment after a page swap, and until then the copy buttons show unstyled and fade out.
        emitExternalStylesheet: false,
        plugins: [typeLinks()],
        defaultProps: { wrap: true },
        styleOverrides: {
          borderRadius: "12px",
          borderColor: "rgba(255, 255, 255, 0.08)",
          codeBackground: "#0a0c10",
          codeFontFamily: "var(--sl-font-mono)",
          codeFontSize: "14px",
          codeLineHeight: "1.7",
          codePaddingBlock: "14px",
          codePaddingInline: "18px",
          uiFontFamily: "var(--sl-font-mono)",
          uiFontSize: "12px",
          uiPaddingBlock: "8px",
          uiPaddingInline: "14px",
          frames: {
            shadowColor: "transparent",
            frameBoxShadowCssValue: "none",
            editorTabBarBackground: "#0a0c10",
            editorTabBarBorderColor: "rgba(255, 255, 255, 0.08)",
            editorActiveTabIndicatorHeight: "0px",
            editorTabBarBorderBottomColor: "rgba(255, 255, 255, 0.06)",
            editorActiveTabBackground: "#0a0c10",
            editorActiveTabForeground: "#a1abb9",
            editorActiveTabBorderColor: "transparent",
            editorActiveTabIndicatorTopColor: "transparent",
            editorActiveTabIndicatorBottomColor: "transparent",
            editorTabBorderRadius: "0",
            terminalBackground: "#0a0c10",
            terminalTitlebarBackground: "#0a0c10",
          },
        },
      },
      sidebar: [
        { label: "Guides", items: [{ label: "How it works", slug: "main" }, { autogenerate: { directory: "main/guides" } }] },
        {
          label: "Reference",
          items: [
            reference("Keyboard scripts", "keyboard"),
            reference("Key effects", "effects"),
            reference("Shader scripts", "shaders"),
            reference("Host scripts", "host"),
            reference("Everywhere", "everywhere"),
            { label: "Options", slug: "main/reference/options" },
            { label: "Key ids", slug: "main/reference/key-ids" },
            { label: "Luau built-ins", slug: "main/reference/luau" },
          ],
        },
      ],
    }),
  ],
});
