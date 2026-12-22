import { existsSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import process from "node:process";

export const SITE = "https://uvw.github.io";
export const BASE = "/rekey/";
export const REPO = "https://github.com/uvw/rekey";
export const LATEST_RELEASE = `${REPO}/releases/latest`;
export const STORE = "https://apps.microsoft.com/detail/9P8N5HWP4BBX";

/** The app icon every page and the favicon show, from public/. */
export const ICON_FILE = "assets/icon.svg";
export const ICON = `${BASE}${ICON_FILE}`;

// From the working directory, which must be site/. The built pages run from site/dist/, so
// import.meta.url would point there.
export const repoRoot = resolve(process.cwd(), "..");
if (!existsSync(join(repoRoot, "site", "astro.config.mjs"))) {
  throw new Error(`Run the site's scripts from site/, not ${process.cwd()}`);
}

/** Reads a repository file, given its path from the repository root. */
export function readRepoFile(path: string): string {
  return readFileSync(join(repoRoot, path), "utf8").replaceAll("\r\n", "\n");
}

/**
 * The release the download links point at. The Pages workflow passes the
 * latest published release's version, so the site never links files that
 * aren't up yet. Other builds read the release-please manifest. With neither,
 * the links go to the latest release's page.
 */
export const version: string | undefined =
  process.env.REKEY_RELEASE_VERSION || manifestVersion();

function manifestVersion(): string | undefined {
  const found = JSON.parse(
    readRepoFile(".github/release-please-manifest.json"),
  )["."];
  return typeof found === "string" ? found : undefined;
}

/**
 * A release file, such as `Rekey_VERSION_x64-setup.exe`, or the release page when no version is
 * known.
 */
export function releaseFile(name: string): string {
  if (!version) return LATEST_RELEASE;
  return `${REPO}/releases/download/v${version}/${name.replaceAll("VERSION", version)}`;
}

/** The files a release ships, which the home page links. */
export const downloads = {
  setup: releaseFile("Rekey_VERSION_x64-setup.exe"),
  msi: releaseFile("Rekey_VERSION_x64.msi"),
  portable: releaseFile("Rekey_VERSION_x64_portable.zip"),
};

export interface DocPage {
  /** The page's path under the base, without slashes. */
  slug: string;
  /** Replaces the title taken from the file's first heading. */
  title?: string;
  description: string;
  /** `##` sections the site leaves out, by heading. Each must exist. */
  omit?: string[];
  /** `##` sections whose body the site replaces, by heading. Each must exist. */
  replace?: Record<string, string>;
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
    // The shortcuts page draws this section's tables as key caps, so the design page sends
    // readers there instead of repeating them as plain tables.
    replace: {
      Keys: `The [Shortcuts](${BASE}shortcuts/) page lists every key rule, shortcut, and group.`,
    },
  },
  "docs/security.md": {
    slug: "security",
    description:
      "How to report a vulnerability in Rekey, what it sends over the network, and how to check a download.",
  },
  "docs/privacy.md": {
    slug: "privacy",
    description:
      "What Rekey stores on your PC and what it sends over the network: its version, and nothing about you.",
  },
};

export interface GuidePage extends DocPage {
  /** The guide's short name in the sidebar. A guide without one isn't listed there. */
  label?: string;
  /** The page's language, when it isn't English. */
  lang?: "ru";
  /** The same guide in another language, by path from the repository root. */
  translation?: string;
}

/** The guides, which only the site publishes, by path from the repository root. */
export const guidePages: Record<string, GuidePage> = {
  "site/src/guides/mac-keyboard-on-windows.md": {
    slug: "mac-keyboard-on-windows",
    label: "Mac keyboard on Windows",
    description:
      "Make Cmd+C copy on Windows 11 with a Mac keyboard: what Cmd does by default, what Windows, PowerToys, and SharpKeys can change, and how to set up Rekey.",
    translation: "site/src/guides/ru/mac-keyboard-on-windows.md",
  },
  "site/src/guides/kvm-switch.md": {
    slug: "kvm-switch",
    label: "Mac and PC on a KVM switch",
    description:
      "Share one keyboard between a Mac and a Windows PC: why shortcuts change when you switch, where to fix that, and how to avoid stuck keys.",
  },
  "site/src/guides/compare.md": {
    slug: "compare",
    label: "Other remappers",
    description:
      "When to use Rekey, PowerToys Keyboard Manager, SharpKeys, or AutoHotkey to remap keys on Windows, with each tool's limits and links to its docs.",
  },
  "site/src/guides/ru/mac-keyboard-on-windows.md": {
    slug: "ru/mac-keyboard-on-windows",
    description:
      "Как в Windows 11 переключать язык клавишей Caps Lock, набирать символы раскладки Бирмана левым Option и вернуть Cmd+C на клавиатуре Mac.",
    lang: "ru",
    translation: "site/src/guides/mac-keyboard-on-windows.md",
  },
};

/** The guide at a site path, or undefined for any other page. */
export function guideAt(pathname: string): GuidePage | undefined {
  return Object.values(guidePages).find(
    ({ slug }) => pathname === `${BASE}${slug}/`,
  );
}

/** Every Markdown file the site renders as a page. */
export const markdownPages: Record<string, DocPage> = {
  ...docPages,
  ...guidePages,
};

/** A published file's Markdown, without the sections its page omits or replaces. */
export function pageSource(path: string): string {
  const source = readRepoFile(path);
  const omit = markdownPages[path]?.omit ?? [];
  const replace = markdownPages[path]?.replace ?? {};
  const [head = "", ...sections] = source.split(/^(?=## )/m);
  const heading = (section: string) =>
    section.slice(3, section.indexOf("\n")).trim();
  for (const name of [...omit, ...Object.keys(replace)]) {
    if (!sections.some((section) => heading(section) === name)) {
      throw new Error(`${path} has no "## ${name}" section`);
    }
  }
  return [
    head,
    ...sections
      .filter((section) => !omit.includes(heading(section)))
      .map((section) => {
        const text = replace[heading(section)];
        return text === undefined
          ? section
          : `## ${heading(section)}\n\n${text}\n\n`;
      }),
  ].join("");
}

/** Every file the site renders Markdown from, whole or in sections. */
export const renderedFiles = Object.keys(markdownPages);

/** The site path of a published file, or undefined for any other file. */
export function pageUrl(path: string): string | undefined {
  const page = markdownPages[path];
  return page && `${BASE}${page.slug}/`;
}

/** The page title of a published file: its title in markdownPages, or its first heading. */
export function pageTitle(path: string): string {
  const page = markdownPages[path];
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
