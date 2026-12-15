// Markdown twins of the pages and llms.txt (D-W15, D-W16), rendered from the
// same data as the HTML so the two can't drift.
import {
  SITE_URL,
  REPO_URL,
  site,
  pages,
  hero,
  install,
  commandIndex,
  commandText,
  sandboxDiff,
  secrets,
  delegation,
  sbxenvSample,
  installBand,
  footer,
  agentDocs,
  type Segment,
} from "../data/site";

const absolute = (href: string): string => new URL(href, SITE_URL).href;
const fence = (lang: string, body: string): string => `\`\`\`${lang}\n${body}\n\`\`\``;
const consoleBlock = (commands: readonly string[]): string => fence("console", commands.map((c) => `$ ${c}`).join("\n"));
const plain = (line: readonly Segment[]): string => line.map(([, text]) => text).join("");
/** Escapes the characters that would break a Markdown table cell. */
const cell = (text: string): string => text.replaceAll("|", "\\|");

/** The home page as Markdown. One section per HTML section, in the same order. */
export function homeMarkdown(): string {
  const routeNames: Record<(typeof install.routes)[number]["id"], string> = {
    curl: "Install script",
    brew: "Homebrew",
    mise: "mise",
    cargo: "Cargo",
  };

  const parts = [
    `# ${site.name}: ${hero.headline}`,
    `> ${hero.lead}`,
    `${pages.home.description} Source: ${REPO_URL}. HTML version: ${absolute(pages.home.path)}.`,

    "## Install",
    installBand.requirement,
    ...install.routes.flatMap((r) => [`### ${routeNames[r.id]}`, consoleBlock([r.oneLine])]),
    `Each line leaves a working install: the install script and mise run \`${install.setupCommand}\` themselves, and the Homebrew and Cargo lines run it after installing.`,

    `## ${commandIndex.heading}`,
    commandIndex.intro,
    "| Command | What it does |\n| --- | --- |\n" +
      commandIndex.rows.map((r) => `| \`${cell(commandText(r))}\` | ${cell(r.what)} |`).join("\n"),

    `## ${sandboxDiff.heading}`,
    sandboxDiff.intro,
    fence(
      "diff",
      [
        sandboxDiff.from,
        sandboxDiff.to,
        ...sandboxDiff.lines.map((l) => (l.kind === "hunk" ? l.text : `${l.kind === "add" ? "+" : "-"} ${l.text}`)),
      ].join("\n"),
    ),

    `## ${secrets.heading}`,
    secrets.intro,
    secrets.facts.map((f) => `- ${f.before}${f.code ? `\`${f.code}\`` : ""}${f.after}`).join("\n"),
    fence("text", secrets.diagram.map(plain).join("\n")),

    `## ${delegation.heading}`,
    delegation.intro,
    consoleBlock(delegation.commands.map(commandText)),
    "| Tool | What it does |\n| --- | --- |\n" +
      delegation.tools.map((t) => `| \`${t.name}\` | ${cell(t.what)} |`).join("\n"),

    "## Save a project's setup",
    `\`${commandText(installBand.session.init)}\` writes an \`sbxenv.yaml\`, and \`${installBand.session.run}\` starts the sandbox from it.`,
    consoleBlock([commandText(installBand.session.init), installBand.session.cat]),
    fence("yaml", sbxenvSample),
    consoleBlock([installBand.session.run]),

    "## Links",
    footer.columns
      .map((col) => [`### ${col.heading}`, col.links.map((l) => `- [${l.label}](${absolute(l.href)})`).join("\n")].join("\n\n"))
      .join("\n\n"),
    "### For agents",
    [...footer.agentLinks.map((l) => `- [${l.label}](${absolute(l.href)})`), `- ${footer.author.prefix} [${footer.author.label}](${footer.author.href})`].join("\n"),

    `---\n\n${site.licenseLine.replace(footer.license.label, `[${footer.license.label}](${footer.license.href})`)}`,
  ];
  return `${parts.join("\n\n")}\n`;
}

/** Every landing page with a Markdown twin, for llms.txt and llms-full.txt. */
const markdownPages = [{ meta: pages.home, render: homeMarkdown }] as const;

/** A docs page as llms.txt and llms-full.txt need it (src/lib/docs.ts). */
export interface DocsPageMarkdown {
  title: string;
  description: string;
  /** The twin's path, such as /docs/install.md */
  markdownPath: string;
  markdown: string;
}

/** llms.txt, following https://llmstxt.org: H1, summary quote, then link lists. */
export function llmsTxt(docs: readonly DocsPageMarkdown[]): string {
  const parts = [
    `# ${site.name}`,
    `> ${pages.home.description}`,
    `${hero.lead} Install with \`${install.routes[0].oneLine}\`. Every page here has a Markdown version at the same path with \`.md\` added; ${absolute("/llms-full.txt")} has all of them in one file.`,
    "## Pages",
    markdownPages.map((p) => `- [${p.meta.title}](${absolute(p.meta.markdownPath)}): ${p.meta.description}`).join("\n"),
    "## Docs",
    docs.map((d) => `- [${d.title}](${absolute(d.markdownPath)}): ${d.description}`).join("\n"),
    "## Optional",
    [
      ...agentDocs.map((d) => `- [${d.label}](${d.href}): ${d.what}`),
      `- [Source code](${REPO_URL}): the repository on GitHub`,
      `- [Releases](${REPO_URL}/releases): CLI binaries and checksums`,
    ].join("\n"),
  ];
  return `${parts.join("\n\n")}\n`;
}

/** llms-full.txt: the landing page's Markdown, then every docs page's, one after another. */
export function llmsFullTxt(docs: readonly DocsPageMarkdown[]): string {
  return [...markdownPages.map((p) => p.render()), ...docs.map((d) => d.markdown)].join("\n---\n\n");
}

export const markdownHeaders = { "Content-Type": "text/markdown; charset=utf-8" } as const;
export const textHeaders = { "Content-Type": "text/plain; charset=utf-8" } as const;
