import { defineConfig } from "astro/config";
import starlight from "@astrojs/starlight";

export default defineConfig({
  site: "https://tarehimself.github.io",
  base: "/glassdeck",
  redirects: { "/": "/glassdeck/main/" },
  markdown: { smartypants: false },
  integrations: [
    starlight({
      title: "Glassdeck scripting",
      favicon: "/favicon.svg",
      logo: { src: "./public/favicon.svg" },
      social: [{ icon: "github", label: "GitHub", href: "https://github.com/TareHimself/glassdeck" }],
      customCss: ["@fontsource-variable/inter", "@fontsource-variable/jetbrains-mono", "./src/styles/glassdeck.css"],
      expressiveCode: {
        defaultProps: { wrap: true },
        styleOverrides: { borderRadius: "8px" },
      },
      sidebar: [
        { label: "Introduction", slug: "main" },
        { label: "Guides", items: [{ autogenerate: { directory: "main/guides" } }] },
        { label: "Reference", items: [{ autogenerate: { directory: "main/reference" } }] },
      ],
    }),
  ],
});
