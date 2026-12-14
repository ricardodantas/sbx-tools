// The docs pages as data, for their Markdown twins, llms.txt and
// llms-full.txt (D-W24). Each twin is the page's own Markdown source.
import { getCollection, type CollectionEntry } from "astro:content";
import { SITE_URL } from "../data/site";
import { docsNav } from "../data/docs-nav";
import type { DocsPageMarkdown } from "./markdown";

export type DocsEntry = CollectionEntry<"docs">;

/** "docs" → "/docs.md", "docs/install" → "/docs/install.md": the page's path plus ".md". */
export const docsTwinPath = (id: string): string => `/${id}.md`;

/** The page's HTML path: "docs" → "/docs/". */
export const docsPagePath = (id: string): string => `/${id}/`;

const NAV_ORDER: readonly string[] = docsNav.flatMap((g) => g.slugs);

/** Every docs page, in sidebar order. Fails the build on a page missing from the sidebar. */
export async function getDocs(): Promise<DocsEntry[]> {
  const entries = await getCollection("docs");
  const missing = entries.filter((e) => !NAV_ORDER.includes(e.id)).map((e) => e.id);
  if (missing.length) throw new Error(`docs: not in src/data/docs-nav.ts: ${missing.join(", ")}`);
  const absent = NAV_ORDER.filter((id) => !entries.some((e) => e.id === id));
  if (absent.length) throw new Error(`docs: in the sidebar but no page: ${absent.join(", ")}`);
  return entries.sort((a, b) => NAV_ORDER.indexOf(a.id) - NAV_ORDER.indexOf(b.id));
}

const ASIDE_LABELS: Record<string, string> = { note: "Note", tip: "Tip", caution: "Caution", danger: "Danger" };

/**
 * A docs page as plain Markdown: the title as H1, the description as a
 * quote, then the body with Starlight asides turned into quotes and site
 * links made absolute, so the file reads the same anywhere.
 */
export function docsMarkdown(entry: DocsEntry): string {
  const body = (entry.body ?? "")
    .replace(/^:::(note|tip|caution|danger)(?:\[([^\]]*)\])?\n([\s\S]*?)^:::[ \t]*$/gm, (_m, kind: string, title: string | undefined, text: string) => {
      const lines = text.trimEnd().split("\n");
      return [`> **${title || ASIDE_LABELS[kind]}:** ${lines[0]}`, ...lines.slice(1).map((l) => (l ? `> ${l}` : ">"))].join("\n");
    })
    .replace(/\]\((\/[^)\s]*)\)/g, (_m, path: string) => `](${new URL(path, SITE_URL).href})`);
  return `# ${entry.data.title}\n\n> ${entry.data.description}\n\n${body.trim()}\n`;
}

/** Every docs page's Markdown, in sidebar order, for llms.txt and llms-full.txt. */
export async function getDocsMarkdown(): Promise<DocsPageMarkdown[]> {
  return (await getDocs()).map((entry) => ({
    title: entry.data.title,
    description: entry.data.description ?? "",
    markdownPath: docsTwinPath(entry.id),
    markdown: docsMarkdown(entry),
  }));
}
