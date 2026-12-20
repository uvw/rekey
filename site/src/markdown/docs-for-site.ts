import { statSync } from "node:fs";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import type { MdastPluginEntry } from "satteri";
import {
  REPO,
  docPages,
  pageTitle,
  pageUrl,
  renderedFiles,
  repoRoot,
} from "../pages.ts";

// A path from the site root, such as /rekey/shortcuts/, is already a site address.
const external = /^[a-z][a-z0-9+.-]*:|^\/|^#/i;

const publishedFiles = new Set(
  renderedFiles.map((path) => join(repoRoot, path)),
);

/**
 * Maps a link in a published file to its address on the site. A link to
 * another published file goes to that page, and a link to any other repository
 * file goes to GitHub. The fragment carries over, since the site and GitHub
 * give headings the same anchors.
 */
export function siteLink(url: string, fromFile: string): string {
  if (external.test(url)) return url;
  const hashAt = url.indexOf("#");
  const path = hashAt === -1 ? url : url.slice(0, hashAt);
  const hash = hashAt === -1 ? "" : url.slice(hashAt);
  if (path === "") return url;

  const target = resolve(dirname(fromFile), decodeURI(path));
  const fromRepo = relative(repoRoot, target).split(sep).join("/");
  if (fromRepo.startsWith("..")) {
    throw new Error(`${fromFile} links outside the repository: ${url}`);
  }

  const page = pageUrl(fromRepo);
  if (page) return page + hash;

  const kind = isDirectory(target) ? "tree" : "blob";
  return `${REPO}/${kind}/main/${fromRepo}${hash}`;
}

function isDirectory(path: string): boolean {
  try {
    return statSync(path).isDirectory();
  } catch {
    return false;
  }
}

/**
 * Prepares the published files for the site. Starlight shows the page title
 * from the frontmatter, so the file's own top heading is dropped, and links are
 * rewritten with siteLink. Other Markdown passes through untouched.
 */
export const docsForSite: MdastPluginEntry = ({ fileURL }) => {
  if (!fileURL) return null;
  const file = fileURLToPath(fileURL);
  if (!publishedFiles.has(file)) return null;

  let titleDropped = false;
  return {
    name: "rekey-docs-for-site",
    heading(node, ctx) {
      if (node.depth !== 1 || titleDropped) return;
      titleDropped = true;
      ctx.removeNode(node);
    },
    link(node, ctx) {
      const url = siteLink(node.url, file);
      ctx.setProperty(node, "url", url);
      // A link labeled with its own path, such as [security.md](security.md), reads as the page
      // title on the site.
      const [label] = node.children;
      const linkPath = node.url.split("#")[0];
      if (
        node.children.length === 1 &&
        label &&
        "value" in label &&
        label.value === linkPath
      ) {
        const target = Object.keys(docPages).find((path) => {
          const page = pageUrl(path);
          return page !== undefined && url.startsWith(page);
        });
        if (target)
          ctx.setProperty(node, "children", [
            { type: "text", value: pageTitle(target) },
          ]);
      }
    },
    definition(node, ctx) {
      ctx.setProperty(node, "url", siteLink(node.url, file));
    },
  };
};
