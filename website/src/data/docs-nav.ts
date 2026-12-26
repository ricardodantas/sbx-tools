// The docs sidebar (D-W19), in reading order. astro.config.mjs builds
// Starlight's sidebar from it, and llms.txt lists the docs in the same order.
// Each slug is a page in src/content/docs/ (the leading "docs/" is the URL
// prefix, D-W18).
export interface DocsGroup {
  label: string;
  slugs: readonly string[];
}

export const docsNav = [
  { label: "Start here", slugs: ["docs", "docs/install", "docs/quick-start"] },
  {
    label: "Guides",
    slugs: [
      "docs/guides/running-agents",
      "docs/guides/projects",
      "docs/guides/mise-kit",
      "docs/guides/rex-kit",
      "docs/guides/config-sync",
      "docs/guides/delegation",
      "docs/guides/secrets",
      "docs/guides/macos-vms",
    ],
  },
  {
    label: "Reference",
    slugs: [
      "docs/reference/agents",
      "docs/reference/cli",
      "docs/reference/mcp-tools",
      "docs/reference/sbxenv",
      "docs/reference/templates",
    ],
  },
  { label: "Project", slugs: ["docs/project/releases", "docs/project/contributing"] },
] as const satisfies readonly DocsGroup[];
