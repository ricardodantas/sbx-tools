#!/usr/bin/env node
// Fails when the site's commands drift from the repo (D-W9).
//
//   node scripts/check-content.mjs [--root DIR]
//
// DIR is the repo root (default: ..). Reads README.md, install.sh,
// sbxenv.yaml and cli/src/mcp.rs there, and src/data/site.ts here. Prints
// each missing string with the file it was looked for in. No dependencies:
// Node strips the types from site.ts itself.
import { readFileSync } from "node:fs";
import { resolve, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const args = process.argv.slice(2);
let root = resolve(here, "..", "..");
for (let i = 0; i < args.length; i++) {
  if (args[i] === "--root") root = resolve(args[++i] ?? "");
  else {
    console.error(`usage: check-content.mjs [--root DIR] (unknown argument ${args[i]})`);
    process.exit(2);
  }
}

const data = await import(join(here, "..", "src", "data", "site.ts"));
const { install, commandIndex, delegation, sbxenvSample, commandText } = data;

const read = (rel) => {
  try {
    return readFileSync(join(root, rel), "utf8");
  } catch {
    console.error(`check-content: cannot read ${join(root, rel)}`);
    process.exit(2);
  }
};
const files = {
  "README.md": read("README.md"),
  "install.sh": read("install.sh"),
  "sbxenv.yaml": read("sbxenv.yaml"),
  "cli/src/mcp.rs": read("cli/src/mcp.rs"),
};

const failures = [];
const expect = (file, needle, what) => {
  if (!files[file].includes(needle)) failures.push({ file, needle, what });
};

// (a) every install route's base command, and the setup command, in the README
for (const route of install.routes) expect("README.md", route.base, `install route "${route.id}"`);
expect("README.md", install.setupCommand, "setup command");
// (b) the curl line is install.sh's own usage line
const curl = install.routes.find((r) => r.id === "curl");
expect("install.sh", `#   ${curl.base}`, "usage line for the curl route");
// (c) the six index commands and the two delegation commands
for (const row of commandIndex.rows) expect("README.md", commandText(row), "command index row");
for (const cmd of delegation.commands) expect("README.md", commandText(cmd), "delegation command");
// (d) every MCP tool, as the server declares it
for (const tool of delegation.tools) expect("cli/src/mcp.rs", `"name": "${tool.name}"`, "MCP tool name");
// (e) the session's YAML is sbxenv.yaml without its comment lines
const yaml = files["sbxenv.yaml"]
  .split("\n")
  .filter((line) => !line.startsWith("#"))
  .join("\n")
  .trim();
if (yaml !== sbxenvSample.trim()) failures.push({ file: "sbxenv.yaml", needle: sbxenvSample, what: "sbxenv.yaml sample (comment lines removed)" });
// (f) the sbx version requirement
expect("README.md", `${install.sbxVersion} or later`, "sbx version requirement");

if (failures.length) {
  for (const f of failures) console.error(`check-content: ${f.what} not found in ${f.file}:\n  ${f.needle.replaceAll("\n", "\n  ")}`);
  console.error(`check-content: ${failures.length} failed (repo root ${root})`);
  process.exit(1);
}
console.log(`check-content: ok (${install.routes.length} routes, ${commandIndex.rows.length} index rows, ${delegation.tools.length} tools, repo root ${root})`);
