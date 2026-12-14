#!/usr/bin/env node
// Checks every link the built site points at, served from dist/ (step 1.1,
// D-W17). Links to sbxtools.dev are rewritten to the local server, so the
// canonical, the Markdown twins and llms.txt are checked before the first
// deploy. Every other host is skipped; step 4.3 opens those by hand.
//
//   node scripts/links.mjs [--dist DIR]
import { createServer } from "node:net";
import { readFileSync } from "node:fs";
import { resolve, join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { LinkChecker } from "linkinator";

const here = dirname(fileURLToPath(import.meta.url));
const args = process.argv.slice(2);
const dist = args[0] === "--dist" && args[1] ? resolve(args[1]) : resolve(here, "..", "dist");

const freePort = () =>
  new Promise((ok, fail) => {
    const srv = createServer().once("error", fail);
    srv.listen(0, "127.0.0.1", () => {
      const { port } = srv.address();
      srv.close(() => ok(port));
    });
  });

const port = await freePort();
const local = `http://127.0.0.1:${port}`;
// llms.txt is plain text, which linkinator doesn't parse: start a crawl at
// each sbxtools.dev URL it lists instead.
const llms = readFileSync(join(dist, "llms.txt"), "utf8");
const llmsPaths = [...llms.matchAll(/https:\/\/sbxtools\.dev(\/[^\s)>"'`]*)?/g)].map((m) => (m[1] || "/").replace(/^\//, ""));

const checker = new LinkChecker();
let broken = 0;
const verbose = process.env.LINKS_VERBOSE === "1";
checker.on("link", (link) => {
  if (verbose && link.state !== "SKIPPED") console.log(`links: [${link.status}] ${link.url}`);
  if (link.state === "BROKEN") {
    broken++;
    console.error(`links: [${link.status}] ${link.url} (from ${link.parent ?? "start"})`);
  }
});
let result;
try {
  result = await checker.check({
    path: ["", ...new Set(llmsPaths)],
    serverRoot: dist,
    port,
    recurse: true,
    markdown: true,
    urlRewriteExpressions: [{ pattern: /^https:\/\/sbxtools\.dev/, replacement: local }],
    linksToSkip: [`^(?!${local.replaceAll(".", "\\.")}[/?#]|${local.replaceAll(".", "\\.")}$)`],
  });
} catch (error) {
  // linkinator refuses a start path that isn't in dist/, such as a missing llms.txt target
  console.error(`links: ${error instanceof Error ? error.message : error}`);
  process.exit(1);
}
const checked = result.links.filter((l) => l.state !== "SKIPPED").length;
if (!result.passed || broken) {
  console.error(`links: ${broken} broken of ${checked} checked`);
  process.exit(1);
}
console.log(`links: ok, ${checked} checked, ${result.links.length - checked} external skipped`);
