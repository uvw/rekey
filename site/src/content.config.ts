import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { defineCollection } from "astro:content";
import type { AstroIntegrationLogger } from "astro";
import type { Loader } from "astro/loaders";
import { z } from "astro/zod";
import { docsSchema } from "@astrojs/starlight/schema";
import { aroundTable } from "./keys.ts";
import {
  headingSlug,
  markdownPages,
  pageSource,
  pageTitle,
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
    async load({
      store,
      parseData,
      renderMarkdown,
      generateDigest,
      watcher,
      logger,
    }) {
      const sync = async () => {
        const entries = [];
        for (const [path, page] of Object.entries(markdownPages)) {
          const body = pageSource(path);
          const data = await parseData({
            id: page.slug,
            data: { title: pageTitle(path), description: page.description },
          });
          const fileURL = pathToFileURL(join(repoRoot, path));
          const rendered = await renderMarkdown(body, { fileURL });
          entries.push({
            id: page.slug,
            data,
            body,
            rendered,
            digest: generateDigest(body),
          });
        }
        store.clear();
        for (const entry of entries) store.set(entry);
      };
      await sync();
      const files = Object.keys(markdownPages).map((path) =>
        join(repoRoot, path),
      );
      for (const file of files) watcher?.add(file);
      watcher?.on("change", (changed) => {
        if (files.includes(changed))
          void sync().catch((error) => keepLastGood(logger, error));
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
    async load({ store, renderMarkdown, generateDigest, watcher, logger }) {
      const file = join(repoRoot, "docs", "design.md");
      const fileURL = pathToFileURL(file);
      const sync = async () => {
        const texts: [string, string][] = [["intro", aroundTable("").before]];
        for (const heading of KEYS_SECTIONS) {
          const { before, after } = aroundTable(heading);
          texts.push(
            [`${headingSlug(heading)}-before`, before],
            [`${headingSlug(heading)}-after`, after],
          );
        }
        const entries = [];
        for (const [id, markdown] of texts) {
          const body = markdown.replaceAll("](#", "](design.md#");
          const rendered = await renderMarkdown(body, { fileURL });
          entries.push({
            id,
            data: {},
            body,
            rendered,
            digest: generateDigest(body),
          });
        }
        store.clear();
        for (const entry of entries) store.set(entry);
      };
      await sync();
      watcher?.add(file);
      watcher?.on("change", (changed) => {
        if (changed === file)
          void sync().catch((error) => keepLastGood(logger, error));
      });
    },
  };
}

/**
 * A file another tool is still saving can read as empty or half written. In
 * dev, the pages keep the last good version until the next save reloads them.
 */
function keepLastGood(logger: AstroIntegrationLogger, error: unknown) {
  logger.warn(
    `Kept the last good version: ${error instanceof Error ? error.message : error}`,
  );
}

export const collections = {
  docs: defineCollection({ loader: repoDocs(), schema: docsSchema() }),
  keys: defineCollection({ loader: keysText(), schema: z.object({}) }),
};
