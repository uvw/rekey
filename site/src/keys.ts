import { readRepoFile } from "./pages.ts";

const DESIGN = "docs/design.md";

/** The `###` subsections of design.md's `## Keys`, by heading, plus its intro under "". */
export function keysSections(): Map<string, string> {
  const design = readRepoFile(DESIGN);
  const start = design.indexOf("\n## Keys\n");
  if (start === -1) throw new Error(`${DESIGN} has no "## Keys" section`);
  const body = design.slice(start + "\n## Keys\n".length);
  const end = body.search(/^## /m);
  const keys = end === -1 ? body : body.slice(0, end);

  const [intro = "", ...rest] = keys.split(/^(?=### )/m);
  const sections = new Map([["", intro.trim()]]);
  for (const section of rest) {
    const heading = section.slice(4, section.indexOf("\n")).trim();
    sections.set(heading, section.slice(section.indexOf("\n") + 1).trim());
  }
  return sections;
}

export function keysSection(heading: string): string {
  const section = keysSections().get(heading);
  if (section === undefined)
    throw new Error(`${DESIGN} has no "### ${heading}" under "## Keys"`);
  return section;
}

/** A subsection's text around its table, which the shortcuts page draws itself. */
export function aroundTable(heading: string): {
  before: string;
  after: string;
} {
  const lines = keysSection(heading).split("\n");
  const first = lines.findIndex((line) => line.startsWith("|"));
  if (first === -1) return { before: lines.join("\n").trim(), after: "" };
  let last = first;
  while (lines[last + 1]?.startsWith("|")) last++;
  return {
    before: lines.slice(0, first).join("\n").trim(),
    after: lines
      .slice(last + 1)
      .join("\n")
      .trim(),
  };
}

export type Row = Record<string, string>;

/** A column of a shortcut table on the site. */
export interface Column {
  /** The design.md column the cell comes from. */
  key: string;
  /** The header the site shows, when it differs from the design.md column. */
  label?: string;
  /** "mac" and "windows" draw the cell as keys, and "code" as a config key. */
  kind: "mac" | "windows" | "text" | "code";
}

/**
 * The rows of the table in a subsection of `## Keys`, keyed by column. Fails
 * the build when the columns differ from the ones the site draws.
 */
function table(heading: string, columns: string[]): Row[] {
  const lines = keysSection(heading)
    .split("\n")
    .filter((line) => line.startsWith("|"));
  const cells = (line: string) =>
    line
      .slice(1, -1)
      .split(/(?<!\\)\|/)
      .map((cell) => cell.trim().replaceAll("\\|", "|"));
  const [header, , ...body] = lines;
  const found = header ? cells(header) : [];
  if (found.join("|") !== columns.join("|")) {
    throw new Error(
      `The table under "### ${heading}" in ${DESIGN} has columns ${found.join(", ")}; the site expects ${columns.join(", ")}`,
    );
  }
  return body.map((line) => {
    const row: Row = {};
    cells(line).forEach((cell, i) => (row[columns[i]!] = cell));
    return row;
  });
}

export const MAC = "Mac shortcut";
export const DOES = "What it does on a Mac";
export const SENDS = "Rekey sends";

export const cmdShortcuts = table("Cmd shortcuts that differ from Ctrl", [
  MAC,
  DOES,
  SENDS,
]);
export const optionShortcuts = table("Option shortcuts", [MAC, SENDS]);
export const appShortcuts = table("Per-app shortcuts", [
  "App",
  MAC,
  SENDS,
  "Why",
]);
export const groups = table("Groups", ["Group", "What it covers"]);

/** The row whose Mac shortcut cell is exactly `mac`. */
export function row(rows: Row[], mac: string): Row {
  const found = rows.find((r) => r[MAC] === mac);
  if (!found) throw new Error(`${DESIGN} has no shortcut row for ${mac}`);
  return found;
}

export interface Key {
  /** What the key cap shows. */
  cap: string;
  /** What a screen reader says, when it differs from the cap. */
  name?: string;
}

export type Part = { text: string } | { keys: Key[] };

const MODIFIERS = "Cmd|Ctrl|Shift|Option|Alt|Win";
const NAMED =
  "Caps Lock|CapsLock|Print Screen|PrtScn|Page Up|Page Down|Spacebar|Esc|Tab|Space|Home|End|Enter|Delete|Backspace|F\\d{1,2}";
const KEY = `${MODIFIERS}|${NAMED}|Left|Right|Up|Down|click|arrows|[A-Z0-9]|[\`\\[\\].]`;
const COMBO = new RegExp(
  [
    `(?<![\\w+])(?:(?:${MODIFIERS})\\+)+(?:${KEY})(?![\\w+])`,
    `(?<![\\w+])(?:${MODIFIERS}|${NAMED})(?![\\w+])`,
    // Modifiers before a phrase, as in "Ctrl+Shift+the same arrow".
    `(?<![\\w+])(?:(?:${MODIFIERS})\\+)+(?=[a-z])`,
  ].join("|"),
  "g",
);

const MAC_CAPS: Record<string, string> = {
  Cmd: "⌘",
  Option: "⌥",
  Shift: "⇧",
  Ctrl: "⌃",
};

const ARROWS: Record<string, string> = {
  Left: "←",
  Right: "→",
  Up: "↑",
  Down: "↓",
};

function keyCap(name: string, mac: boolean): Key {
  const glyph = (mac && MAC_CAPS[name]) || ARROWS[name];
  if (glyph) return { cap: glyph, name };
  if (name === "click") return { cap: "Click" };
  // Caps show the key's printed label; the screen reader name is the prose spelling.
  if (name === "CapsLock") return { cap: "Caps Lock" };
  if (name === "Print Screen") return { cap: "PrtScn", name };
  if (name === "Spacebar") return { cap: "Space", name };
  if (name === "arrows") return { cap: "Arrows" };
  return { cap: name };
}

/**
 * Splits a design.md cell into text and key combos. On the Mac side the
 * modifiers show as the Mac's symbols.
 */
export function parseKeys(cell: string, side: "mac" | "windows"): Part[] {
  const text = cell.replace(/\\(.)/g, "$1");
  const parts: Part[] = [];
  let at = 0;
  for (const match of text.matchAll(COMBO)) {
    if (match.index > at) parts.push({ text: text.slice(at, match.index) });
    const combo = match[0];
    const names = combo.split(/\+(?=.)/).filter((name) => name !== "");
    parts.push({
      keys: names.map((name) =>
        keyCap(name.replace(/\+$/, ""), side === "mac"),
      ),
    });
    if (combo.endsWith("+")) parts.push({ text: " + " });
    at = match.index + combo.length;
  }
  if (at < text.length) parts.push({ text: text.slice(at) });
  return parts;
}
