import { defineConfig } from "astro/config";
import starlight from "@astrojs/starlight";
import { satteri } from "@astrojs/markdown-satteri";
import { docsForSite } from "./src/markdown/docs-for-site.ts";
import { BASE, ICON_FILE, REPO, SITE, guidePages } from "./src/pages.ts";

export default defineConfig({
  site: SITE,
  base: BASE,
  trailingSlash: "always",
  // Compression drops the line break between text and a link on the next line, which the
  // hand-written pages rely on for the space between them.
  compressHTML: false,
  markdown: {
    processor: satteri({ mdastPlugins: [docsForSite] }),
  },
  vite: {
    // The published Markdown lives in the repository, outside the project root.
    server: { fs: { allow: [".."] } },
  },
  integrations: [
    starlight({
      title: "Rekey",
      description:
        "Rekey makes a Mac keyboard on Windows work the way it does on a Mac.",
      titleDelimiter: "·",
      favicon: `/${ICON_FILE}`,
      disable404Route: true,
      markdown: { processedDirs: [".."] },
      social: [{ icon: "github", label: "GitHub", href: REPO }],
      customCss: ["./src/styles/starlight.css"],
      components: {
        Header: "./src/components/starlight/Header.astro",
        Footer: "./src/components/starlight/Footer.astro",
      },
      routeMiddleware: "./src/page-language.ts",
      sidebar: [
        { label: "Download and install", link: "/#download" },
        { label: "Shortcuts", link: "/shortcuts/" },
        {
          label: "Guides",
          items: Object.values(guidePages)
            .filter(({ label }) => label)
            .map(({ label, slug }) => ({ label, slug })),
        },
        { label: "Design", slug: "design" },
        { label: "Security", slug: "security" },
      ],
    }),
  ],
});
