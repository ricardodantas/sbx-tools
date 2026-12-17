#!/usr/bin/env node
// Fails when the docs pages drift from the code (D-W25), or when the docs
// theme strays from the design system's tokens (D-W21).
//
//   node scripts/check-docs.mjs [--root DIR] [--docs DIR]
//
// DIR for --root is the repo root (default: ..); --docs is the folder of
// docs pages (default: src/content/docs). Reads cli/src/main.rs, run.rs,
// mcp.rs, init.rs, stage.rs and macos/mod.rs and README.md in the repo, and
// src/styles/*.css here.
// Prints each problem with the page it is in. No dependencies.
import { readFileSync, readdirSync, statSync } from "node:fs";
import { resolve, dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const site = resolve(here, "..");
const args = process.argv.slice(2);
let root = resolve(site, "..");
let docsDir = join(site, "src", "content", "docs");
for (let i = 0; i < args.length; i++) {
  if (args[i] === "--root") root = resolve(args[++i] ?? "");
  else if (args[i] === "--docs") docsDir = resolve(args[++i] ?? "");
  else {
    console.error(`usage: check-docs.mjs [--root DIR] [--docs DIR] (unknown argument ${args[i]})`);
    process.exit(2);
  }
}

const read = (path) => {
  try {
    return readFileSync(path, "utf8");
  } catch {
    console.error(`check-docs: cannot read ${path}`);
    process.exit(2);
  }
};
const failures = [];
const fail = (where, msg) => failures.push(`${where}: ${msg}`);

// --- What the code defines -------------------------------------------------

const mainRs = read(join(root, "cli/src/main.rs"));
const runRs = read(join(root, "cli/src/run.rs"));
const mcpRs = read(join(root, "cli/src/mcp.rs"));
const readme = read(join(root, "README.md"));
const initRs = read(join(root, "cli/src/init.rs"));
const stageRs = read(join(root, "cli/src/stage.rs"));
const macosRs = read(join(root, "cli/src/macos/mod.rs"));

const kebab = (s) => s.replace(/([a-z0-9])([A-Z])/g, "$1-$2").replace(/_/g, "-").toLowerCase();

/** Variant names of a clap `enum NAME { ... }`, kebab-cased, honouring `#[command(name = "...")]`. */
function subcommands(enumName) {
  const body = new RegExp(`enum ${enumName} \\{([\\s\\S]*?)\\n\\}`).exec(mainRs)?.[1];
  if (!body) throw new Error(`check-docs: no enum ${enumName} in cli/src/main.rs`);
  const names = [];
  let rename = null;
  for (const line of body.split("\n")) {
    const named = /#\[command\(name = "([^"]+)"/.exec(line);
    if (named) rename = named[1];
    const variant = /^ {4}([A-Z][A-Za-z]*)\b/.exec(line);
    if (variant) {
      names.push(rename ?? kebab(variant[1]));
      rename = null;
    }
  }
  return names;
}
// clap adds `help` (`sbx-tools help run`); `run` can't take --help itself.
const commands = new Set([...subcommands("Cmd"), "help"]);
const subOf = { mcp: new Set(subcommands("McpAction")), macos: new Set(subcommands("MacosAction")) };

/**
 * Every flag clap derives in main.rs, plus the ones run.rs parses by hand.
 * Hidden flags (`hide = true`: old ones kept so old registrations parse)
 * are left out, so the docs may not name them.
 */
const flags = new Set(["--help", "-h", "--version", "-V"]);
const argRe = /#\[arg\(([^\]]*)\)\]\s*\n\s*(?:pub )?([a-z_]+):/g;
for (const [, attrs, field] of mainRs.matchAll(argRe)) {
  if (/\bhide = true\b/.test(attrs)) continue;
  if (/\blong\b/.test(attrs)) flags.add(`--${/long = "([^"]+)"/.exec(attrs)?.[1] ?? kebab(field)}`);
  if (/\bshort\b/.test(attrs)) flags.add(`-${/short = '(.)'/.exec(attrs)?.[1] ?? field[0]}`);
}
const runFlags = new Set([...runRs.matchAll(/^\s*"(--[a-z-]+)" =>/gm)].map((m) => m[1]));
for (const f of runFlags) flags.add(f);
if (runFlags.size < 4) throw new Error("check-docs: found too few run flags in cli/src/run.rs; did its parser change?");
// `run macos` parses its own flags too.
const macosFlags = new Set([...macosRs.matchAll(/^\s*"(--[a-z-]+)" =>/gm)].map((m) => m[1]));
for (const f of macosFlags) flags.add(f);
if (macosFlags.size < 4) throw new Error("check-docs: found too few run macos flags in cli/src/macos/mod.rs; did its parser change?");

const tools = new Set([...mcpRs.matchAll(/"name": "([a-z_]+)"/g)].map((m) => m[1]));
if (tools.size < 4) throw new Error("check-docs: found too few MCP tools; did mcp.rs change?");
/** The strings of a Rust `const NAME: [&str; N] = [...]`. */
function stringArray(source, name, file) {
  const body = new RegExp(`const ${name}: \\[&str; \\d+\\] = \\[([\\s\\S]*?)\\];`).exec(source)?.[1];
  if (!body) throw new Error(`check-docs: no string array ${name} in ${file}`);
  return [...body.matchAll(/"([^"]+)"/g)].map((m) => m[1]);
}
// Every agent `sbx-tools run` takes: this repo's templates, then sbx's own.
const agents = [
  ...stringArray(stageRs, "TEMPLATES", "cli/src/stage.rs"),
  ...stringArray(initRs, "BUILTIN_AGENTS", "cli/src/init.rs"),
];
if (agents.length < 4) throw new Error("check-docs: found too few agents; did init.rs or stage.rs change?");

// op_* are the 1Password server's tools, removed in 1.17.0: a page that
// still names one fails here.
const toolLike = /^(op_[a-z_]+|delegate|delegation_result|list_delegations|remove_delegation|answer_delegation)$/;

// --- The pages ---------------------------------------------------------------

const walk = (dir) =>
  readdirSync(dir).flatMap((name) => {
    const p = join(dir, name);
    return statSync(p).isDirectory() ? walk(p) : [p];
  });
const pages = walk(docsDir).filter((p) => /\.mdx?$/.test(p));
if (!pages.length) fail(docsDir, "no docs pages");

/** Fenced code lines and inline code spans: the places commands are written. */
function codeOf(markdown) {
  const fenced = [...markdown.matchAll(/^ *(?:> )?```[^\n]*\n([\s\S]*?)^ *(?:> )?```/gm)].flatMap((m) =>
    m[1]
      .split("\n")
      .map((l) => l.replace(/^ *(?:> )?/, ""))
      .filter((l) => !l.startsWith("#")), // comment lines are prose
  );
  const prose = markdown.replace(/^ *(?:> )?```[\s\S]*?^ *(?:> )?```/gm, "");
  const inline = [...prose.matchAll(/`([^`\n]+)`/g)].map((m) => m[1]);
  return { fenced, inline, all: [...fenced, ...inline] };
}

/** First cells of table rows that start with inline code. */
const firstCells = (markdown) => [...markdown.matchAll(/^\| `([^`]+)`/gm)].map((m) => m[1]);
const flagsIn = (text) => [...text.matchAll(/(?:^|[\s[])(--?[a-zA-Z][\w-]*)/g)].map((m) => m[1]);

let cliPage = null;
let toolsPage = null;
let agentsPage = null;
for (const page of pages) {
  const where = relative(site, page);
  const text = read(page);
  const front = /^---\n([\s\S]*?)\n---\n/.exec(text)?.[1] ?? "";
  if (!/^title: \S/m.test(front)) fail(where, "no title in the frontmatter");
  if (!/^description: \S/m.test(front)) fail(where, "no description in the frontmatter (llms.txt lists it)");
  if (page.endsWith(".mdx")) fail(where, "is MDX; docs pages are plain .md so their Markdown twin is the source (D-W24)");
  if (page.endsWith(join("reference", "cli.md"))) cliPage = text;
  if (page.endsWith(join("reference", "mcp-tools.md"))) toolsPage = text;
  if (page.endsWith(join("reference", "agents.md"))) agentsPage = text;

  const code = codeOf(text);
  // (a) every `sbx-tools <command> [<sub>] --flag` names a real command and flags
  for (const line of code.all) {
    for (const m of line.matchAll(/\bsbx-tools[ \t]+([a-z][\w-]*)(?:[ \t]+([a-z][\w-]*))?([^|#;&`]*)/g)) {
      const [, cmd, sub, rest] = m;
      if (!commands.has(cmd)) {
        fail(where, `"sbx-tools ${cmd}": no such command in cli/src/main.rs`);
        continue;
      }
      let tail = rest;
      if (sub && subOf[cmd]?.has(sub)) tail = rest;
      else if (sub && subOf[cmd]) fail(where, `"sbx-tools ${cmd} ${sub}": no such subcommand in cli/src/main.rs`);
      else if (sub) tail = ` ${sub}${rest}`;
      const beforeAgentArgs = tail.split(/(?:^|\s)--(?:\s|$)/)[0];
      for (const flag of flagsIn(beforeAgentArgs)) {
        if (!flags.has(flag)) fail(where, `"sbx-tools ${cmd}" with ${flag}: no such flag in cli/src/main.rs or run.rs`);
      }
    }
  }
  // (b) every MCP tool name in code exists
  for (const span of code.inline) {
    if (toolLike.test(span) && !tools.has(span)) fail(where, `MCP tool \`${span}\` is not in cli/src/mcp.rs`);
  }
  // (c) install commands are the README's
  for (const line of code.fenced) {
    const cmd = /^\$ ((?:curl -fsSL|brew install|mise use|cargo (?:binstall|install)) .*?)(?:\s+#.*)?$/.exec(line)?.[1];
    if (cmd && !readme.includes(cmd)) fail(where, `install command not in README.md: ${cmd}`);
  }
}

// (d) the CLI reference covers every flag, and its tables name only real ones
if (!cliPage) fail("reference/cli.md", "missing");
else {
  for (const flag of flags) {
    if (["--help", "-h", "--version", "-V"].includes(flag)) continue;
    if (!new RegExp(`\`${flag}[\\s\`]`).test(cliPage)) fail("reference/cli.md", `does not list ${flag}`);
  }
  for (const cell of firstCells(cliPage)) {
    for (const flag of flagsIn(cell)) if (!flags.has(flag)) fail("reference/cli.md", `lists ${flag}, which the CLI doesn't have`);
  }
}
// (e) the MCP tools reference lists every tool
if (!toolsPage) fail("reference/mcp-tools.md", "missing");
else {
  const listed = new Set(firstCells(toolsPage));
  for (const tool of tools) if (!listed.has(tool)) fail("reference/mcp-tools.md", `does not list \`${tool}\``);
}

// (f) the supported-agents page has one row per agent in each of its
// tables, and no row for an agent the CLI doesn't take. The paths in those
// rows are checked against cli/src/agents.rs by a Rust test.
/** Markdown tables: runs of lines starting with `|`, as arrays of rows. */
const tablesOf = (markdown) =>
  markdown
    .split(/\n(?!\|)/)
    .map((block) => block.split("\n").filter((l) => l.startsWith("|")))
    .filter((rows) => rows.length > 2);
const known = new Set(agents);
if (!agentsPage) fail("reference/agents.md", "missing");
else {
  const agentTables = tablesOf(agentsPage).filter((rows) => /^\| Agent \|/.test(rows[0]));
  if (!agentTables.length) fail("reference/agents.md", 'no table whose first column is "Agent"');
  for (const rows of agentTables) {
    const header = rows[0];
    const names = rows.slice(2).map((r) => /^\| `([^`]+)` \|/.exec(r)?.[1] ?? r);
    for (const name of names) if (!known.has(name)) fail("reference/agents.md", `row ${name} in "${header}": not an agent in TEMPLATES or BUILTIN_AGENTS`);
    for (const name of agents) {
      const count = names.filter((n) => n === name).length;
      if (count !== 1) fail("reference/agents.md", `"${header}" has ${count} rows for ${name}, not 1`);
    }
  }
}
// (g) the README's supported-agents section names every agent
const readmeAgents = /^(#{2,3}) Supported agents\n([\s\S]*?)(?=^#{1,3} )/m.exec(readme);
if (!readmeAgents) fail("README.md", "no Supported agents section");
else {
  const named = new Set([...readmeAgents[2].matchAll(/`([a-z-]+)`/g)].map((m) => m[1]));
  for (const name of agents) if (!named.has(name)) fail("README.md", `Supported agents doesn't name \`${name}\``);
}

// --- The docs theme follows the design system's tokens (D-W21) -------------
//
// docs-tokens.css is the one file with literal colours: its dark block must
// repeat global.css's --color-* values (warn is the design system's own
// token), its light block must name the same tokens. Everywhere else in the
// docs theme, colours are var()s.

const DESIGN_SYSTEM_ONLY = new Set(["warn"]);
const globalCss = read(join(site, "src/styles/global.css"));
const siteTokens = new Map(
  [...globalCss.matchAll(/--color-([a-z0-9-]+):\s*([^;]+);/g)].map((m) => [m[1], m[2].trim()]),
);
const tokensFile = join(site, "src/styles/docs-tokens.css");
const tokensCss = read(tokensFile).replace(/\/\*[\s\S]*?\*\//g, "");
const tokenBlock = (selector) => {
  const m = selector.exec(tokensCss);
  if (!m) return null;
  const body = tokensCss.slice(m.index + m[0].length, tokensCss.indexOf("}", m.index));
  return new Map([...body.matchAll(/--([a-z0-9-]+):\s*([^;]+);/g)].map((t) => [t[1], t[2].trim()]));
};
const dark = tokenBlock(/:root\s*\{/);
const light = tokenBlock(/:root\[data-theme="light"\]\s*\{/);
const tokensWhere = relative(site, tokensFile);
if (!dark || !light) fail(tokensWhere, "needs a :root block and a :root[data-theme=\"light\"] block");
else {
  for (const [name, value] of dark) {
    if (DESIGN_SYSTEM_ONLY.has(name)) continue;
    const siteValue = siteTokens.get(name) ?? (name === "accent-deep" ? siteTokens.get("glyph-7") : undefined);
    if (!siteValue) fail(tokensWhere, `--${name} (dark) has no --color-${name} in global.css`);
    else if (siteValue !== value) fail(tokensWhere, `--${name} (dark) is ${value}, global.css has ${siteValue}`);
  }
  for (const name of dark.keys()) if (!light.has(name)) fail(tokensWhere, `--${name} has no light value`);
  for (const name of light.keys()) if (!dark.has(name)) fail(tokensWhere, `--${name} has no dark value`);
}

const literalColour = /(?<=[\s:(,])#[0-9a-fA-F]{3,8}\b|\b(?:rgba?|hsla?|hwb|lab|lch|oklab|oklch)\(/g;
const themed = [join(site, "src/styles/docs.css"), ...walk(join(site, "src/components/docs"))];
for (const file of themed) {
  const where = relative(site, file);
  const css = read(file).replace(/\/\*[\s\S]*?\*\//g, "");
  for (const m of css.matchAll(literalColour)) fail(where, `${m[0]}: use a docs-tokens.css var() for colours`);
}
themed.push(tokensFile);

if (failures.length) {
  for (const f of failures) console.error(`check-docs: ${f}`);
  console.error(`check-docs: ${failures.length} failed (repo root ${root}, docs ${docsDir})`);
  process.exit(1);
}
console.log(
  `check-docs: ok (${pages.length} pages, ${commands.size} commands, ${flags.size} flags, ${tools.size} MCP tools, ${agents.length} agents, ${themed.length} theme files)`,
);
