#!/usr/bin/env node
// Checks the built site in dist/ (D-W15 to D-W17, step 3.3). Run after
// `astro build`; `pnpm run build:ci` does.
//
//   node scripts/check-dist.mjs [--dist DIR]
//
// Fails when an HTML page lacks its Markdown twin or the <link rel="alternate">
// to it, when llms.txt links a sbxtools.dev URL that isn't in dist/, when the
// sitemap lists anything but HTML pages, when robots.txt doesn't name the
// sitemap, when the font preload doesn't match the @font-face URL, when a
// host path leaks into the output, or when a docs code block's copy button
// would copy the `$ ` prompt (D-W23), or when a docs page lacks "Copy as
// Markdown" or "Copy URL for Agents" for its own twin (D-W27), or when a
// page's footer doesn't link llms.txt and llms-full.txt (D-W28). Redirect
// stubs (the meta-refresh pages Astro writes for astro.config.mjs's
// `redirects`) are not pages: they must point at a built page that isn't a
// stub itself and stay out of the sitemap.
import { readFileSync, readdirSync, existsSync, statSync } from "node:fs";
import { join, relative, resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const SITE = "https://sbxtools.dev";
const here = dirname(fileURLToPath(import.meta.url));
const args = process.argv.slice(2);
let dist = resolve(here, "..", "dist");
if (args[0] === "--dist" && args[1]) dist = resolve(args[1]);
else if (args.length) {
  console.error("usage: check-dist.mjs [--dist DIR]");
  process.exit(2);
}
if (!existsSync(dist)) {
  console.error(`check-dist: ${dist} not found; run astro build first`);
  process.exit(2);
}

const walk = (dir) =>
  readdirSync(dir).flatMap((name) => {
    const p = join(dir, name);
    return statSync(p).isDirectory() ? walk(p) : [p];
  });
const files = walk(dist).map((p) => relative(dist, p));
const read = (rel) => readFileSync(join(dist, rel), "utf8");
const failures = [];
const fail = (msg) => failures.push(msg);

/** dist path for a site URL path: "/" → index.html, "/x/" → x/index.html, "/x.md" → x.md */
const distPathOf = (urlPath) => {
  const p = decodeURIComponent(urlPath.split(/[?#]/)[0]).replace(/^\//, "");
  if (p === "" || p.endsWith("/")) return `${p}index.html`;
  return files.includes(p) ? p : `${p}/index.html`;
};

/** The target of an Astro redirect stub (`<meta http-equiv="refresh" content="0;url=...">`), or null. */
const redirectTarget = (html) => /<meta http-equiv="refresh" content="\d+;url=([^"]+)"/.exec(html)?.[1] ?? null;
const htmlFiles = files.filter((f) => f.endsWith(".html") && f !== "404.html");
const redirects = new Map(htmlFiles.map((f) => [f, redirectTarget(read(f))]).filter(([, to]) => to !== null));

// 0. a redirect stub points at a built page that isn't another stub
for (const [stub, to] of redirects) {
  if (!to.startsWith("/")) fail(`${stub}: redirects to ${to}, not to a path on this site`);
  else {
    const target = distPathOf(to);
    if (!files.includes(target)) fail(`${stub}: redirects to ${to}, which is not in dist/`);
    else if (redirects.has(target)) fail(`${stub}: redirects to ${to}, which is itself a redirect`);
  }
  if (!read(stub).includes('<meta name="robots" content="noindex">')) fail(`${stub}: redirect stub is not noindex`);
}

// 1. every HTML page except the 404 and redirect stubs has a Markdown twin and advertises it
const htmlPages = htmlFiles.filter((f) => !redirects.has(f));
if (!htmlPages.length) fail("no HTML pages in dist/");
for (const page of htmlPages) {
  const twin = page === "index.html" ? "index.md" : page.replace(/\/index\.html$/, ".md").replace(/\.html$/, ".md");
  if (!files.includes(twin)) fail(`${page}: no Markdown twin ${twin}`);
  else if (!read(twin).trim().startsWith("# ")) fail(`${twin}: does not start with an H1`);
  const alt = `<link rel="alternate" type="text/markdown" href="${SITE}/${twin}"`;
  if (!read(page).includes(alt)) fail(`${page}: missing ${alt}>`);
}

// 2. llms.txt and llms-full.txt exist; every sbxtools.dev link in them is built
for (const f of ["llms.txt", "llms-full.txt"]) if (!files.includes(f)) fail(`missing ${f}`);
if (files.includes("llms.txt")) {
  const llms = read("llms.txt");
  if (!/^# \S/.test(llms)) fail("llms.txt: must start with an H1");
  if (!/^> \S/m.test(llms)) fail("llms.txt: needs a > summary line");
  const links = [...llms.matchAll(/https:\/\/sbxtools\.dev(\/[^\s)>"'`]*)?/g)].map((m) => m[1] || "/");
  if (!links.length) fail("llms.txt: links no page");
  for (const path of links) if (!files.includes(distPathOf(path))) fail(`llms.txt links ${SITE}${path}, which is not in dist/`);
}

// 3. the sitemap lists HTML pages only
const sitemap = files.filter((f) => /^sitemap-\d+\.xml$/.test(f)).map(read).join("\n");
const locs = [...sitemap.matchAll(/<loc>([^<]+)<\/loc>/g)].map((m) => m[1]);
if (!locs.length) fail("sitemap lists no URLs");
for (const loc of locs) {
  if (/\.(md|txt|xml)$|\/404/.test(loc)) fail(`sitemap lists ${loc}, which is not an HTML page`);
  else if (!files.includes(distPathOf(new URL(loc).pathname))) fail(`sitemap lists ${loc}, which is not in dist/`);
  else if (redirects.has(distPathOf(new URL(loc).pathname))) fail(`sitemap lists ${loc}, which is a redirect stub`);
}

// 4. robots.txt allows crawling and names the sitemap
if (!files.includes("robots.txt")) fail("missing robots.txt");
else {
  const robots = read("robots.txt");
  if (!robots.includes(`Sitemap: ${SITE}/sitemap-index.xml`)) fail("robots.txt does not name the sitemap");
  if (/^Disallow:\s*\/\s*$/m.test(robots)) fail("robots.txt blocks the whole site");
}

// 5. the font preload is the same file the @font-face loads (D-W5)
const css = files.filter((f) => f.endsWith(".css")).map(read).join("\n");
for (const page of htmlPages) {
  const preload = /<link rel="preload" href="([^"]+\.woff2)"/.exec(read(page))?.[1];
  if (!preload) fail(`${page}: no font preload`);
  else if (!css.includes(`url(${preload})`)) fail(`${page}: preload ${preload} matches no @font-face url() in the CSS`);
}

// 6. no host paths in text output (the public-repo guardrails). /home/agent
// is the sandbox's own home, shown in the config-sync diagram.
for (const f of files.filter((f) => /\.(html|md|txt|xml|css|js)$/.test(f))) {
  const m = /\/(Users|home)\/(?!agent\b)[A-Za-z]/.exec(read(f));
  if (m) fail(`${f}: contains a host path (${m[0]}…)`);
}

// 7. a console block's copy button copies commands, not the "$ " prompt (D-W23)
for (const page of htmlPages) {
  const prompted = /data-code="\$ /.exec(read(page));
  if (prompted) fail(`${page}: a copy button copies the "$ " prompt; is the copy plugin in astro.config.mjs?`);
}

// 7b. no two code blocks on a page share a name (axe landmark-unique, D-W23)
for (const page of htmlPages) {
  const names = [...read(page).matchAll(/<pre[^>]* aria-label="([^"]*)"/g)].map((m) => m[1]);
  const twice = names.filter((n, i) => names.indexOf(n) !== i);
  if (twice.length) fail(`${page}: code blocks share a name: ${[...new Set(twice)].join("; ")}`);
}

// 8. every docs page offers its twin to agents (D-W27): both controls,
// "Copy as Markdown" fetching the twin and "Copy URL for Agents" naming the
// same absolute URL as the <link rel="alternate">, both files in dist/
const docsPages = htmlPages.filter((p) => p === "docs/index.html" || p.startsWith("docs/"));
if (!docsPages.length) fail("no docs pages in dist/");
for (const page of docsPages) {
  const html = read(page);
  const twin = page.replace(/\/index\.html$/, ".md");
  const el = /<copy-page\b[^>]*>/.exec(html)?.[0];
  if (!el) {
    fail(`${page}: no <copy-page> (Copy as Markdown, Copy URL for Agents)`);
    continue;
  }
  const attr = (name) => new RegExp(`${name}="([^"]*)"`).exec(el)?.[1];
  if (attr("data-markdown") !== `/${twin}`) fail(`${page}: Copy as Markdown fetches ${attr("data-markdown")}, not /${twin}`);
  const link = attr("data-link");
  if (link !== `${SITE}/${twin}`) fail(`${page}: Copy URL for Agents copies ${link}, not ${SITE}/${twin}`);
  else if (!files.includes(distPathOf(new URL(link).pathname))) fail(`${page}: ${link} is not in dist/`);
  for (const [kind, label] of [["markdown", "Copy as Markdown"], ["link", "Copy URL for Agents"]]) {
    if (!new RegExp(`<button[^>]*data-copy="${kind}"[^>]*>\\s*${label}\\s*<svg[^>]*aria-hidden="true"`).test(html)) fail(`${page}: no "${label}" button with its icon after the label`);
    const href = kind === "markdown" ? `/${twin}` : `${SITE}/${twin}`;
    if (!new RegExp(`<a[^>]*href="${href.replace(/[.]/g, "\\.")}"[^>]*data-fallback="${kind}"[^>]*>\\s*${label}\\s*<svg`).test(html)) {
      fail(`${page}: no "${label}" link to ${href} for readers without JavaScript`);
    }
  }
  if (!/data-status[^>]*aria-live="polite"|aria-live="polite"[^>]*data-status/.test(html)) fail(`${page}: the copy status is not aria-live`);
}
if (htmlPages.some((p) => !docsPages.includes(p) && read(p).includes("<copy-page"))) fail("<copy-page> outside the docs");

// 9. agents find llms.txt and llms-full.txt from every page's footer (D-W28):
// the landing footer, and on docs pages a row with the page's own twin
for (const page of htmlPages) {
  const html = read(page);
  const isDocs = docsPages.includes(page);
  const row = isDocs ? /<nav class="sbx-agent-links"[\s\S]*?<\/nav>/.exec(html)?.[0] : /<footer[\s\S]*?<\/footer>/.exec(html)?.[0];
  if (!row) {
    fail(`${page}: no ${isDocs ? "agent links row in the footer" : "footer"}`);
    continue;
  }
  const want = ["/llms.txt", "/llms-full.txt"];
  if (isDocs) want.push(`/${page.replace(/\/index\.html$/, ".md")}`);
  for (const href of want) {
    if (!row.includes(`href="${href}"`)) fail(`${page}: the footer doesn't link ${href}`);
    else if (!files.includes(href.slice(1))) fail(`${page}: the footer links ${href}, which is not in dist/`);
  }
}

if (failures.length) {
  for (const f of failures) console.error(`check-dist: ${f}`);
  console.error(`check-dist: ${failures.length} failed`);
  process.exit(1);
}
console.log(
  `check-dist: ok (${htmlPages.length} page(s) with Markdown twins, ${docsPages.length} docs page(s) with copy controls, ${locs.length} sitemap URL(s), ${redirects.size} redirect(s))`,
);
