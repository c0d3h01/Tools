/*
 * Project facts used across the site: links, licence, the build's version
 * and the dates printed on the legal pages. Change them here and every page
 * follows.
 */
import { version } from "../../package.json";

const commit = typeof __BUILD_COMMIT__ === "string" ? __BUILD_COMMIT__ : "";

/** The release this build belongs to (package.json) and the commit it was built from. */
export const BUILD = {
  version,
  commit: commit.slice(0, 7),
  commitUrl: commit ? `https://github.com/c0d3h01/tools/commit/${commit}` : "",
} as const;

export const SITE = {
  name: "Tools",
  tagline: "PDF tools that run on your device",
  repo: "https://github.com/c0d3h01/tools",
  issues: "https://github.com/c0d3h01/tools/issues",
  newIssue: "https://github.com/c0d3h01/tools/issues/new/choose",
  discussions: "https://github.com/c0d3h01/tools/discussions",
  securityReport: "https://github.com/c0d3h01/tools/security/advisories/new",
  releases: "https://github.com/c0d3h01/tools/releases",
  sponsor: "https://github.com/sponsors/c0d3h01",
  license: "Apache-2.0",
  licenseUrl: "https://github.com/c0d3h01/tools/blob/master/LICENSE",
  copyrightHolder: "Harshal Sawant and Tools contributors",
  /** When the legal pages last changed in substance. */
  legalUpdated: "2026-12-05",
} as const;

export const LEGAL_PAGES = [
  { href: "/privacy/", label: "Privacy policy" },
  { href: "/terms/", label: "Terms of use" },
  { href: "/cookies/", label: "Cookies and storage" },
  { href: "/acceptable-use/", label: "Acceptable use" },
  { href: "/copyright/", label: "Copyright and takedown" },
  { href: "/security/", label: "Security" },
  { href: "/accessibility/", label: "Accessibility" },
  { href: "/licenses/", label: "Open-source licences" },
] as const;

export function formatDate(iso: string): string {
  return new Date(`${iso}T00:00:00Z`).toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric", timeZone: "UTC" });
}
