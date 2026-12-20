import { existsSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import process from "node:process";

export const SITE = "https://uvw.github.io";
export const BASE = "/rekey/";
export const REPO = "https://github.com/uvw/rekey";
export const LATEST_RELEASE = `${REPO}/releases/latest`;

/** The app icon every page and the favicon show, from public/. */
export const ICON_FILE = "assets/icon.svg";
export const ICON = `${BASE}${ICON_FILE}`;

// Found from the working directory, which Astro sets to site/, since the built pages run from
// site/dist/ and import.meta.url would point there.
export const repoRoot = resolve(process.cwd(), "..");
if (!existsSync(join(repoRoot, "site", "astro.config.mjs"))) {
  throw new Error(`Run the site's scripts from site/, not ${process.cwd()}`);
}

/** Reads a repository file, given its path from the repository root. */
export function readRepoFile(path: string): string {
  return readFileSync(join(repoRoot, path), "utf8").replaceAll("\r\n", "\n");
}

export interface DocPage {
  /** The page's path under the base, without slashes. */
  slug: string;
  /** Replaces the title taken from the file's first heading. */
  title?: string;
  description: string;
  /** `##` sections the site leaves out, by heading. Each must exist. */
  omit?: string[];
}

/**
 * The repository files the site publishes, by path from the repository root.
 * Any other link from these files into the repository goes to GitHub.
 */
export const docPages: Record<string, DocPage> = {
  "docs/design.md": {
    slug: "design",
    title: "Design",
    description:
      "How Rekey works: the key rules, game pausing, the engine, the Windows side, the config, and the limits.",
    omit: ["Approaches", "Calls made for the first version"],
  },
  "SECURITY.md": {
    slug: "security",
    description:
      "How to report a vulnerability in Rekey, and how to check a download.",
  },
};

/** A published file's Markdown, without the sections its page omits. */
export function pageSource(path: string): string {
  const source = readRepoFile(path);
  const omit = docPages[path]?.omit ?? [];
  const [head = "", ...sections] = source.split(/^(?=## )/m);
  const heading = (section: string) =>
    section.slice(3, section.indexOf("\n")).trim();
  for (const name of omit) {
    if (!sections.some((section) => heading(section) === name)) {
      throw new Error(`${path} has no "## ${name}" section to omit`);
    }
  }
  return [
    head,
    ...sections.filter((section) => !omit.includes(heading(section))),
  ].join("");
}

/** Every file the site renders Markdown from, whole or in sections. */
export const renderedFiles = Object.keys(docPages);

/** The site path of a published file, or undefined for any other file. */
export function pageUrl(path: string): string | undefined {
  const page = docPages[path];
  return page && `${BASE}${page.slug}/`;
}

/** The page title of a published file: its title in docPages, or its first heading. */
export function pageTitle(path: string): string {
  const page = docPages[path];
  if (!page) throw new Error(`The site doesn't publish ${path}`);
  if (page.title) return page.title;
  return readRepoFile(path).match(/^# (.+)$/m)?.[1] ?? page.slug;
}

/** The anchor GitHub and the site give a heading. */
export function headingSlug(heading: string): string {
  return heading
    .toLowerCase()
    .replace(/[^\p{L}\p{N}\s_-]/gu, "")
    .replace(/\s/g, "-");
}
