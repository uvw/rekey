import { BASE, LATEST_RELEASE, REPO } from "./pages.ts";

export interface NavLink {
  label: string;
  href: string;
}

/** The header's links, on the home page and on every docs page. */
export const navLinks: NavLink[] = [
  { label: "Shortcuts", href: `${BASE}shortcuts/` },
  { label: "Download", href: `${BASE}#download` },
  { label: "Design", href: `${BASE}design/` },
  { label: "Security", href: `${BASE}security/` },
];

export const footerLinks: NavLink[] = [
  { label: "Guides", href: `${BASE}#guides` },
  { label: "GitHub", href: REPO },
  { label: "Releases", href: LATEST_RELEASE },
  { label: "Questions and ideas", href: `${REPO}/discussions` },
  { label: "Report a problem", href: `${REPO}/issues` },
  { label: "Contributing", href: `${REPO}/blob/main/docs/contributing.md` },
  { label: "Privacy", href: `${BASE}privacy/` },
];
