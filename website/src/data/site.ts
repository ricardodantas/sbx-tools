// Every command, route, tool, diff line and link the site shows (D-W9).
// Components and the Markdown twins (D-W15, D-W16) only render this file;
// scripts/check-content.mjs compares it with the repo.
//
// Plain, erasable TypeScript with no imports, so Node can load it directly
// (type stripping) in scripts/check-content.mjs.

export const SITE_URL = "https://sbxtools.dev";
export const REPO_URL = "https://github.com/ricardodantas/sbx-tools";
const BLOB = `${REPO_URL}/blob/main`;
const RAW = "https://raw.githubusercontent.com/ricardodantas/sbx-tools/main";

export interface Link {
  readonly label: string;
  readonly href: string;
}

export interface PageMeta {
  /** Route path of the HTML page, e.g. "/" */
  readonly path: string;
  /** Path of its Markdown twin, or null for pages without one (404). */
  readonly markdownPath: string | null;
  readonly title: string;
  readonly description: string;
}

export const site = {
  name: "sbx-tools",
  tagline: "Kits, templates and a CLI for Docker Sandboxes.",
  license: { name: "Apache-2.0", url: "https://www.apache.org/licenses/LICENSE-2.0" },
  licenseLine: "Apache-2.0. The Docker images also contain third-party software under their own licenses.",
  docsUrl: "/docs/", // the Starlight docs (D-W18)
  author: { name: "Ricardo Dantas", url: "https://ricardodantas.me" },
} as const;

export const pages = {
  home: {
    path: "/",
    markdownPath: "/index.md",
    title: "sbx-tools: sandboxed agents, with your setup",
    description:
      "sbx-tools runs any Docker Sandboxes agent with your skills, subagents, MCP servers and toolchain. Open source, Apache-2.0.",
  },
  notFound: {
    path: "/404",
    markdownPath: null,
    title: "Nothing at this path · sbx-tools",
    description: "This page does not exist on sbxtools.dev.",
  },
} as const satisfies Record<string, PageMeta>;

export const hero = {
  headline: "Sandboxed agents, with your setup.",
  lead: "sbx-tools runs any Docker Sandboxes agent with your skills, subagents, MCP servers and toolchain.",
  primary: { label: "All install routes", href: "#install" },
  secondary: { label: "Read the source", href: REPO_URL },
} as const;

export type InstallRouteId = "curl" | "brew" | "mise" | "cargo";

export interface InstallRoute {
  readonly id: InstallRouteId;
  /** The command as the README writes it (D-W9 a). */
  readonly base: string;
  /** What the hero tab shows and copies: one line that leaves a working install (D-W8). */
  readonly oneLine: string;
}

const SETUP = "sbx-tools setup";
const CURL = `curl -fsSL ${RAW}/install.sh | sh`;

export const install = {
  setupCommand: SETUP,
  routes: [
    { id: "curl", base: CURL, oneLine: CURL },
    { id: "brew", base: "brew install ricardodantas/tap/sbx-tools", oneLine: `brew install ricardodantas/tap/sbx-tools && ${SETUP}` },
    {
      id: "mise",
      base: "mise use -g --postinstall 'sbx-tools setup' 'github:ricardodantas/sbx-tools[version_prefix=cli-v]'",
      oneLine: "mise use -g --postinstall 'sbx-tools setup' 'github:ricardodantas/sbx-tools[version_prefix=cli-v]'",
    },
    { id: "cargo", base: "cargo binstall sbx-tools", oneLine: `cargo binstall sbx-tools && ${SETUP}` },
  ],
  sbxVersion: "v0.56",
} as const satisfies { setupCommand: string; routes: readonly InstallRoute[]; sbxVersion: string };

/** A command split into the part set plain and the part set in the accent. */
export interface Command {
  readonly base: string;
  readonly arg: string;
}

export const commandText = (c: Command): string => `${c.base} ${c.arg}`;

export const commandIndex = {
  heading: "The sbx you know.",
  intro: "The first run creates the sandbox. Every run after that re-attaches to it.",
  rows: [
    { base: "sbx run", arg: "claude", what: "Claude Code, with your skills, subagents and MCP servers." },
    { base: "sbx run", arg: "codex", what: "Codex, or any other sbx agent, the same way: its own skills, subagents and MCP servers." },
    { base: "sbx run", arg: "omp", what: "Oh My Pi, a template sbx-tools adds, with your skills and settings." },
    { base: "sbx run", arg: "agy", what: "Antigravity, the other template, signed in once for every project." },
    { base: "sbx-tools", arg: "init", what: "Saves the project setup in sbxenv.yaml." },
    { base: "sbx-tools", arg: "mcp", what: "Hands tasks between sandboxes." },
  ],
} as const satisfies { heading: string; intro: string; rows: readonly (Command & { what: string })[] };

export type DiffKind = "hunk" | "del" | "add";

export const sandboxDiff = {
  heading: "What a new sandbox starts with.",
  intro: "Plain sbx starts every agent clean. sbx-tools brings what it already had on your machine.",
  label: "A diff of a new sandbox, before and after sbx-tools",
  from: "--- a/sbx run <agent>",
  to: "+++ b/sbx run <agent>, with sbx-tools",
  lines: [
    { kind: "hunk", text: "@@ a first run in my-project @@" },
    { kind: "del", text: "an empty ~/.claude, ~/.codex, ~/.omp, ..." },
    { kind: "del", text: "none of your MCP servers" },
    { kind: "add", text: "your skills, subagents and MCP servers for that agent" },
    { kind: "add", text: "a mise toolchain that follows .mise.toml" },
    { kind: "add", text: "the same sandbox again tomorrow" },
  ],
} as const satisfies { lines: readonly { kind: DiffKind; text: string }[] } & Record<string, unknown>;

/** A line of typed art: segments, each plain, muted or accent. */
export type Tone = "plain" | "muted" | "accent" | "prompt";
export type Segment = readonly [Tone, string];

export const secrets = {
  heading: "Secrets stay on the host.",
  intro: "An allowlist of your config is copied in, through a read-only mount.",
  facts: [
    { before: "Tokens, sessions and agent databases stay behind unless you pass ", code: "--with-credentials", after: "." },
    { before: "Literal tokens in MCP headers and URLs are left out; a reference such as ", code: "${GITHUB_TOKEN}", after: " stays." },
  ],
  diagramLabel:
    "Diagram of config sync: host config is copied through an allowlist to a staging folder, mounted read-only into the sandbox, then copied to the agent's home; tokens, sessions and databases stay on the host",
  diagram: [
    [["muted", "host"], ["plain", "                                 "], ["muted", "sandbox"]],
    [],
    [["plain", "~/.claude  ~/.codex  ~/.omp           /home/agent"]],
    [["plain", "    |                                      ^"]],
    [["plain", "    | "], ["accent", "allowlist copy"], ["plain", "                       | "], ["accent", "sbx-config-sync"]],
    [["plain", "    v                                      |"]],
    [["plain", "~/.cache/sbx-tools/<name>/config  --ro-->  /run/host-config"]],
    [],
    [["muted", "not copied: tokens   sessions   databases"]],
  ],
} as const satisfies { diagram: readonly (readonly Segment[])[] } & Record<string, unknown>;

export const delegation = {
  heading: "Agents hand work to agents.",
  intro: "Every sandbox sbx-tools makes can hand a task to omp, agy, claude, codex or any other sbx agent in a sandbox of its own and get the answer back. Nothing to set up: just ask.",
  commands: [
    { base: "sbx run claude", arg: "# then: ask codex to review the changes here" },
  ],
  tools: [
    { name: "delegate", what: "Starts a task" },
    { name: "delegation_result", what: "Waits for the answer" },
    { name: "list_delegations", what: "Lists its sandboxes" },
    { name: "remove_delegation", what: "Removes one" },
    { name: "answer_delegation", what: "Answers a question asked in your chat" },
  ],
} as const satisfies { commands: readonly Command[]; tools: readonly { name: string; what: string }[] } & Record<string, unknown>;

/** `sbxenv.yaml` with its `#` comment lines removed (checked, D-W9 e). */
export const sbxenvSample = `schemaVersion: "1"
name: "claude-sbx"
agent: "claude"
kits:
  - "ghcr.io/ricardodantas/sbx-tools/mise:1"
workspace: .`;

export const installBand = {
  heading: "Install in one line.",
  requirement: `Needs the sbx CLI ${install.sbxVersion} or later, on macOS with Apple silicon or Linux with KVM.`,
  rows: [
    { base: `curl -fsSL ${RAW}/install.sh`, arg: "| sh" },
    { base: "brew install", arg: "ricardodantas/tap/sbx-tools" },
    { base: "cargo binstall", arg: "sbx-tools" },
  ],
  note: `After brew or cargo, run ${SETUP}.`,
  sessionLabel: "A session in the sbx-tools repo: sbx-tools init writes sbxenv.yaml, then sbx env run starts the sandbox",
  sessionPrompt: "~/sbx $ ",
  session: {
    init: { base: "sbx-tools init", arg: "--agent claude --kit mise --yes" },
    cat: "cat sbxenv.yaml",
    run: "sbx env run",
  },
} as const satisfies { rows: readonly Command[] } & Record<string, unknown>;

export const nav = {
  docs: { label: "Docs", href: site.docsUrl },
  github: { label: "GitHub", href: REPO_URL },
} as const satisfies Record<string, Link>;

export const footer = {
  columns: [
    {
      heading: "Docs",
      links: [
        { label: "Quick start", href: "/docs/quick-start/" },
        { label: "Running agents", href: "/docs/guides/running-agents/" },
        { label: "Config sync", href: "/docs/guides/config-sync/" },
        { label: "API keys", href: "/docs/guides/secrets/" },
        { label: "CLI reference", href: "/docs/reference/cli/" },
      ],
    },
    {
      heading: "Install",
      links: [
        { label: "Source", href: REPO_URL },
        { label: "install.sh", href: `${BLOB}/install.sh` },
        { label: "crates.io", href: "https://crates.io/crates/sbx-tools" },
        { label: "Releases", href: `${REPO_URL}/releases` },
        { label: "Agent skill", href: `${BLOB}/skills/sbx-tools/SKILL.md` },
      ],
    },
  ],
  /** Links the word that starts site.licenseLine. */
  license: { label: "Apache-2.0", href: `${BLOB}/LICENSE` },
  /** The bottom row's right end, on one line after the license line. */
  agentLinks: [
    // The home page's Markdown twin (D-W15), for agents that read the footer.
    { label: "For agents", href: pages.home.markdownPath },
    // The site index and every page in one file, for agents (D-W16).
    { label: "llms.txt", href: "/llms.txt" },
    { label: "llms-full.txt", href: "/llms-full.txt" },
  ],
  /** "by Ricardo Dantas", with only the name linked. */
  author: { prefix: "by", label: site.author.name, href: site.author.url },
} as const satisfies {
  columns: readonly { heading: string; links: readonly Link[] }[];
  license: Link;
  agentLinks: readonly Link[];
  author: Link & { prefix: string };
};

/** Raw files in the repo that llms.txt also points agents at (D-W16, D-W24). */
export const agentDocs = [
  { label: "Agent skill", href: `${RAW}/skills/sbx-tools/SKILL.md`, what: "The sbx-tools skill for coding agents" },
  { label: "README", href: `${RAW}/README.md`, what: "The repository's README" },
] as const satisfies readonly (Link & { what: string })[];
