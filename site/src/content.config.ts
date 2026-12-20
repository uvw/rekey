import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { defineCollection } from "astro:content";
import type { Loader } from "astro/loaders";
import { z } from "astro/zod";
import { docsSchema } from "@astrojs/starlight/schema";
import { aroundTable } from "./keys.ts";
import {
  docPages,
  headingSlug,
  pageTitle,
  readRepoFile,
  repoRoot,
} from "./pages.ts";

/** The `## Keys` subsections the shortcuts page shows, in its order. */
export const KEYS_SECTIONS = [
  "Rules",
  "Cmd shortcuts that differ from Ctrl",
  "Option shortcuts",
  "Per-app shortcuts",
  "Groups",
];

/**
 * Loads the published repository files, which have no frontmatter, and adds
 * each one's title and description. Rendering with each file's own URL lets
 * docs-for-site.ts rewrite its links.
 */
function repoDocs(): Loader {
  return {
    name: "rekey-repo-docs",
    async load({ store, parseData, renderMarkdown, generateDigest, watcher }) {
      const sync = async () => {
        store.clear();
        for (const [path, page] of Object.entries(docPages)) {
          const body = readRepoFile(path);
          const data = await parseData({
            id: page.slug,
            data: { title: pageTitle(path), description: page.description },
          });
          const fileURL = pathToFileURL(join(repoRoot, path));
          const rendered = await renderMarkdown(body, { fileURL });
          store.set({
            id: page.slug,
            data,
            body,
            rendered,
            digest: generateDigest(body),
          });
        }
      };
      await sync();
      const files = Object.keys(docPages).map((path) => join(repoRoot, path));
      for (const file of files) watcher?.add(file);
      watcher?.on("change", (changed) => {
        if (files.includes(changed)) void sync();
      });
    },
  };
}

/**
 * Loads the text of design.md's `## Keys` that the shortcuts page shows around
 * its tables. Each subsection gives two entries, `<slug>-before` and
 * `<slug>-after`, and the intro is `intro`. A link to a heading in design.md
 * goes to the design page, since these render on the shortcuts page.
 */
function keysText(): Loader {
  return {
    name: "rekey-keys-text",
    async load({ store, renderMarkdown, generateDigest, watcher }) {
      const file = join(repoRoot, "docs", "design.md");
      const fileURL = pathToFileURL(file);
      const add = async (id: string, markdown: string) => {
        const body = markdown.replaceAll("](#", "](design.md#");
        const rendered = await renderMarkdown(body, { fileURL });
        store.set({
          id,
          data: {},
          body,
          rendered,
          digest: generateDigest(body),
        });
      };
      const sync = async () => {
        store.clear();
        await add("intro", aroundTable("").before);
        for (const heading of KEYS_SECTIONS) {
          const { before, after } = aroundTable(heading);
          await add(`${headingSlug(heading)}-before`, before);
          await add(`${headingSlug(heading)}-after`, after);
        }
      };
      await sync();
      watcher?.add(file);
      watcher?.on("change", (changed) => {
        if (changed === file) void sync();
      });
    },
  };
}

export const collections = {
  docs: defineCollection({ loader: repoDocs(), schema: docsSchema() }),
  keys: defineCollection({ loader: keysText(), schema: z.object({}) }),
};
