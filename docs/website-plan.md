# Plan: the sbxtools.dev website

Status: the landing page is **built**, live at https://sbxtools.dev since 2026-12-14 (PR #1). The docs site (Phases 6 and 7) is **built**; Phase 8 (shipping it) is next.
Written 2026-12-14. Versions, DNS and the Pages settings below were
checked that day; each phase's result is recorded under its box.

The site is one landing page and a 404 page at
[https://sbxtools.dev](https://sbxtools.dev). It is built with Astro and
Tailwind CSS from `website/`, and deployed to GitHub Pages by a new
`website.yml` workflow. The approved design is the "sbx-tools brand:
website, logo and social" canvas (board "Website: landing page"), made
with the Hallmark skill: theme Terminal, Martian Mono everywhere, one
phosphor-green signal on a near-black green-cast ground.

## Goal

- Ship the approved landing page as a static site at `https://sbxtools.dev`,
  matching the mockup's tokens, sections and copy.
- Make the hero's install tabs and copy button work. In the mockup they are
  static.
- Keep the page's commands in step with the README, `install.sh`,
  `sbxenv.yaml` and the MCP server's tool names. A check fails the build
  when they drift apart.
- Deploy on every push to `main` that touches the site, without starting
  `release.yml`, `cli-release.yml` or `ci.yml`.
- Switch the README to the new logo and point the repo at the site.
- Serve agents as well as people: a Markdown version of every page at the
  same path plus `.md`, and an `llms.txt` (D-W15, D-W16), with SEO basics
  and a build check that keeps them complete (D-W17).

## Non-goals

- Docs on the site. "Docs" links go to `docs/` on GitHub, as in the
  mockup.
- Analytics, cookies, a blog, a changelog page, or more than one language.
- A UI framework. The page needs no React, Vue or Svelte (D-W6).
- Regenerating the glyph art. The rendered PNG is committed; how it was
  made is recorded under [Assets](#assets) in case it needs redoing.

## Checked on 2026-12-14

### Versions

| Package | Pinned | Source |
| --- | --- | --- |
| `astro` | 7.5.1 | `npm view astro version` (published 2026-12-11) |
| `tailwindcss` | 4.3.5 | `npm view tailwindcss version` |
| `@tailwindcss/vite` | 4.3.5 | `npm view @tailwindcss/vite version` |
| `@astrojs/sitemap` | 3.7.8 | `npm view @astrojs/sitemap version` |
| `@astrojs/check` | 0.9.12 | `npm view`; peer `typescript ^5 \|\| ^6` |
| `typescript` | 6.0.3 | the newest 6.x (`npm view typescript@6 version`). TypeScript 7.0.2 is out, but `@astrojs/check` doesn't accept it yet |
| `@fontsource-variable/martian-mono` | 5.3.1 | `npm view`; package contents checked (D-W5) |
| `linkinator` | 8.1.0 | `npm view linkinator version` |
| pnpm | 12.29.0 | `npm view pnpm version` |
| Node | 26 (mise) | Astro 7.5.1 needs Node `>=22.23.4` (`npm view astro engines`) |

| Action | Tag | Commit |
| --- | --- | --- |
| `actions/checkout` | v7.0.1 | `3d3c42e5aac5ba805825da76410c181273ba90b1` (already used by the other workflows) |
| `withastro/action` | v6.1.4 | `a8b97df764791eb61fbf3338ef713b0e61ae05c5` |
| `actions/deploy-pages` | v5.0.1 | `368f82528645a54fb793d4d04e342629a3f51346` |

Each tag is the one `gh api repos/<owner>/<repo>/releases/latest` returned,
and each commit is what `gh api repos/<owner>/<repo>/commits/<tag>` resolved
it to. `withastro/action` v6.1.4 already pins its own `pnpm/action-setup`,
`actions/setup-node` and `actions/upload-pages-artifact` (v5), so the
workflow doesn't list them.

These docs were read through Context7 (`/withastro/docs`,
`/tailwindlabs/tailwindcss.com`) and checked against the source files:

- **Astro's "Deploy to GitHub Pages" guide.** It uses `withastro/action` plus
  `actions/deploy-pages`, with `pages: write` and `id-token: write`, and
  `site` without `base` for a custom domain. It also adds a `public/CNAME`.
- **Tailwind in Astro.** Astro's styling guide sets up Tailwind 4 through the
  `@tailwindcss/vite` plugin in `vite.plugins` (which `astro add tailwind`
  does). It marks `@astrojs/tailwind` as deprecated.
- **Tailwind 4 theme variables.** Tailwind 4 is configured in CSS:
  `@import "tailwindcss"` and `@theme`, with namespaces such as `--color-*`
  and `--font-*`. Use `@theme inline` when a variable references another
  variable, and `--*: initial` to drop the default theme.
- **Astro's fonts API.** It is stable since Astro 6 (top-level `fonts`).
  Each family takes `weights`, `styles`, `subsets` and `fallbacks`, but has
  no option for a width axis (D-W5).

### Domain and Pages (read-only checks)

| Check | Result |
| --- | --- |
| `dig +short sbxtools.dev A` | `185.199.108.153`, `185.199.109.153`, `185.199.110.153`, `185.199.111.153` |
| `dig +short sbxtools.dev AAAA` | none |
| `dig +short www.sbxtools.dev CNAME` | `ricardodantas.github.io.` |
| `dig +short sbxtools.dev NS` | Cloudflare (`jay`, `kara`) |
| `gh api repos/ricardodantas/sbx-tools/pages` | enabled. `build_type: workflow`, `cname: sbxtools.dev`, `https_enforced: true`, certificate `approved` for `sbxtools.dev` (expires 2027-03-14). `status: null`, because nothing has been deployed yet |
| `curl -sI https://sbxtools.dev` | `404` from GitHub.com, which is expected before the first deploy |
| `curl -sI http://www.sbxtools.dev` | `301` from GitHub.com |

The A records are exactly GitHub's documented Pages IPs, and `www` points at
`ricardodantas.github.io` as GitHub documents. The A records answer with
GitHub's IPs, not Cloudflare's, so the Cloudflare records are DNS-only
(grey cloud). Keep them that way; GitHub can't renew the certificate
through Cloudflare's proxy.

No AAAA records are set; the site is served over IPv4, and the domain
setup is settled as it is. The one-time Pages setup is already done: the source is GitHub Actions, the
custom domain is `sbxtools.dev`, and HTTPS is enforced. Nothing in Settings
needs changing before the first deploy.

After the first deploy the certificate turned out to cover only the apex:
`https://www.sbxtools.dev` failed TLS instead of redirecting. Removing and
re-adding the custom domain in Settings › Pages made GitHub issue a new
certificate for both `sbxtools.dev` and `www.sbxtools.dev` (expires
2027-03-14), and HTTPS enforcement was turned back on. If `www` ever fails
TLS again, do the same.

## Decisions

| # | Question | Decision |
| --- | --- | --- |
| D-W1 | Where the site lives | **`website/`**, with its own `package.json`, `pnpm-lock.yaml` and `.gitignore` (`node_modules/`, `dist/`, `.astro/`). It is not a pnpm workspace and has no root `package.json`: the rest of the repo is Rust and shell, and a separate folder keeps the site out of every existing workflow's `paths`. `docs/` stays the Markdown docs. |
| D-W2 | Package manager and runtime | **pnpm 12.29.0**, pinned in `package.json` `"packageManager": "pnpm@12.29.0"`. `withastro/action` reads that field; without it, the action warns and uses the newest pnpm. `"engines": { "node": ">=22.23.4" }`. `website/.mise.toml` sets `node = "26"` (the same major as the root `.mise.toml`) and `pnpm = "12.29.0"`. The root `.mise.toml` stays as it is: mise merges the nested file when you work in `website/`. Exact versions in `package.json` (no `^`), and the lockfile committed. |
| D-W3 | Tailwind setup | Tailwind 4 through `@tailwindcss/vite` in `vite.plugins`, not `@astrojs/tailwind`. One stylesheet, `src/styles/global.css`: the Hallmark stamp lines first, then `@import "tailwindcss"`, then `@theme`. |
| D-W4 | Hallmark tokens in Tailwind | The mockup's `:root` tokens move into `@theme`, which starts with `--*: initial` so Tailwind's default palette, spacing and fonts don't exist and nothing can step outside the tokens. Most names already match a Tailwind namespace and keep their names: `--color-*` (paper, ink, muted, rule, accent and the rest), `--text-*` (xs to 3xl, display, display-s, section, title, lead), `--font-display`, `--ease-*`, `--radius-card`, `--shadow-card` and `--tracking-display`. Three are renamed: `--space-*` becomes `--spacing-*` (`p-lg`, `gap-xl`), `--glyph-0..7` becomes `--color-glyph-0..7`, and `--container` becomes `--container-page` (`max-w-page`). `--font-body: var(--font-display)` goes in `@theme inline`. Breakpoints are `--breakpoint-sm: 40rem` and `--breakpoint-md: 60rem`, the mockup's two, written mobile-first. Tokens outside Tailwind's namespaces (`--dur-*`, `--z-*`, `--gutter`, `--gap-columns`, `--section-gap*`, `--stretch-*`, `--display-weight`, `--rule-hair`) stay in a plain `:root` block in the same file, with the mockup's two media queries resizing `--gutter` and the section gaps. |
| D-W5 | Self-hosting Martian Mono | **`@fontsource-variable/martian-mono/wdth.css`**, imported in `global.css`, not Astro's fonts API. The design sets `font-stretch` to 75%, 87.5% and 112.5%, so it needs the width axis. `wdth.css` declares `font-weight: 100 800; font-stretch: 75% 112.5%`, and the Latin file is 38 KB (Latin Extended only loads for characters in its `unicode-range`). Astro's fonts API takes weights and styles but has no width option (only the Google provider has an experimental `variableAxis`), so with it the width axis isn't guaranteed. The family is `"Martian Mono Variable"`. `--font-display` becomes `"Martian Mono Variable", ui-monospace, monospace`. The layout preloads the Latin file, imported with `?url` from `@fontsource-variable/martian-mono/files/martian-mono-latin-wdth-normal.woff2`, so Vite gives the preload and the `@font-face` the same hashed URL. No Google Fonts request. |
| D-W6 | Interactivity | **No framework, and the tabs need no JavaScript.** The four install routes are a radio group: four visually hidden `<input type="radio" name="install">`, each with a `<label class="tab">`, and the four command panels as siblings. CSS sibling selectors (`#install-brew:checked ~ …`) show the checked panel and style its label like the mockup's `aria-pressed="true"` tab. Arrow keys, focus and screen-reader semantics come from the browser, and the tabs work with scripting off. Only the copy button needs JavaScript: a custom element `<copy-command>` in a processed `<script>`, as Astro's docs recommend. Astro bundles it and inlines it if small. |
| D-W7 | Copy button with scripting off | The button is always in the layout (so nothing shifts when the script loads), with `visibility: hidden` until the element's `connectedCallback` marks it ready. Copy uses `navigator.clipboard.writeText`. If that is missing or refused, the script selects the command text and the live region says "Selected. Press Cmd+C or Ctrl+C." On success, the icon swaps to a check for 1.5 s with a `steps(1)` change, and a visually hidden `aria-live="polite"` region says "Copied". The `$ ` prompt is never copied. |
| D-W8 | What each tab copies | Each tab copies a one-line command that leaves a working install. curl: the `install.sh` line (it runs `setup` itself). mise: the README's `mise use -g --postinstall 'sbx-tools setup' 'github:ricardodantas/sbx-tools[version_prefix=cli-v]'`. brew: `brew install ricardodantas/tap/sbx-tools && sbx-tools setup`. cargo: `cargo binstall sbx-tools && sbx-tools setup`. The README lists brew, cargo and setup as separate commands, so the joined lines are new. The install band keeps the mockup's three rows and its "After brew or cargo, run sbx-tools setup." note. |
| D-W9 | Keeping copy in step with the repo | **A data file plus a check.** `src/data/site.ts` holds every command, install route, MCP tool, diff line and footer link the page shows. The components only render it. `scripts/check-content.mjs` (plain Node, no dependencies) reads the repo files and fails with the missing string when any of these breaks: (a) each install route's base command and `sbx-tools setup` appear verbatim in `README.md`; (b) the curl URL is the `install.sh` usage line; (c) each of the six index commands and both delegation commands (`sbx mcp add sbx-tools --command sbx-tools --args mcp,--allow-root,$HOME/dev`, `sbx run omp --static-mcp sbx-tools`) appear in `README.md`; (d) each tool name appears as `"name": "<tool>"` in `cli/src/mcp.rs`; (e) the session's YAML equals `sbxenv.yaml` with its `#` comment lines removed; (f) `sbx CLI v0.56` matches the README's requirement line. `pnpm check` runs it, so CI runs it on every build. |
| D-W10 | Hero glyph art | The rendered PNG (2587 × 635, transparent, 446 KB) goes in `src/assets/`. It is rendered with Astro's `<Picture>` as AVIF and WebP at widths 720, 1312, 1968 and 2587, with `sizes="(min-width: 90rem) 1312px, 100vw"`. It is decorative (`alt=""` on an `aria-hidden` wrapper) and loads with `loading="eager" fetchpriority="high"`. The cursor is the mockup's absolutely positioned `<span class="caret">` at `left 57.143%; top 23.077%; width 7.143%; height 38.462%`, blinking with an opacity animation, `steps(1)`, five times. The global reduced-motion rule ends it visible. The PNG is used rather than live text art because the mockup was approved as a picture, and 5,000 coloured spans would cost more than the image. |
| D-W11 | `public/CNAME` | Add it, containing `sbxtools.dev`. Astro's guide asks for it. GitHub says Actions deploys ignore it, and that the Settings value (already `sbxtools.dev`) is the source of truth. It is harmless, and it records the domain in the repo. |
| D-W12 | Workflow shape | One file, `.github/workflows/website.yml`, in the repo's own style: `permissions: {}` at the top with grants per job, actions pinned by commit with the tag in a comment. It has two jobs. `build` runs on pull requests and on pushes: checkout, then `withastro/action` with `path: website`, `node-version: "26"`, `package-manager: pnpm@12.29.0` and `build-cmd: pnpm run build:ci`. That script runs check, then build, then the link check. `deploy` runs only on push or `workflow_dispatch` on `main`. It needs `build`, uses `environment: github-pages` with `pages: write` and `id-token: write`, and runs `actions/deploy-pages`. Concurrency is `group: website-${{ github.ref }}`, `cancel-in-progress: ${{ github.event_name == 'pull_request' }}`, so deploys queue and never cancel one another. |
| D-W13 | Workflow triggers | `push` to `main` and `pull_request`, both with `paths`: `website/**` and `.github/workflows/website.yml`, plus the content-check sources `README.md`, `install.sh`, `sbxenv.yaml` and `cli/src/mcp.rs`. Also `workflow_dispatch`. None of these paths is in `release.yml` (`kits/**`, `templates/**`) or `ci.yml` (`kits/**`, `templates/**`, `shared/**`). A change only under `website/` starts no other workflow. `install.sh` and `cli/src/mcp.rs` are already in `cli-release.yml`'s paths, so a change to them runs both workflows, as it should: the CLI is tested and the page re-checked. `website.yml` triggers nothing else. |
| D-W14 | Logo files for the README and crates.io | `README.md` gets a `<picture>`: `docs/assets/logo-lockup-dark.svg` (light ink, for dark mode) as the `prefers-color-scheme: dark` source, and `docs/assets/logo-lockup-light.svg` as the `<img>`, `alt="sbx-tools"`, `width="420"`. `docs/assets/logo.jpg` **stays in the repo**: `cli/README.md` links it by raw URL, and so does the README of every published crate version on crates.io. Deleting it would break those pages. `cli/README.md` switches to `docs/assets/logo-1024.png`, a PNG rather than an SVG because raw.githubusercontent.com doesn't serve SVG as an image. |
| D-W15 | Markdown twin of every page | **Each HTML page has a Markdown version at the same path plus `.md`** (`/` is `/index.md`; a future `/foo/` would be `/foo.md`). The 404 page has none. Astro has no built-in Markdown output for a site's pages (checked in its docs through Context7, `/withastro/docs`, 2026-12-14), so each twin is a [static file endpoint](https://docs.astro.build/en/guides/endpoints/#static-file-endpoints), the documented way to emit a non-HTML file at build time: `src/pages/index.md.ts` exports `GET` returning `new Response(markdown, { headers: { "Content-Type": "text/markdown; charset=utf-8" } })`, and Astro writes the body to `dist/index.md`. The output is static (the default), so no `prerender` export is needed. The Markdown comes from one renderer, `src/lib/markdown.ts`, that reads the same `src/data/site.ts` as the components, so the two can't drift: title and lead, the install commands as fenced `console` blocks, the command index and the delegation tools as Markdown tables, the diff as a `diff` block, the secrets section and its diagram, the `sbxenv.yaml` sample, and the footer links, all with absolute URLs. Each page's head advertises its twin with `<link rel="alternate" type="text/markdown" href="https://sbxtools.dev/index.md">`. |
| D-W16 | `llms.txt` and `llms-full.txt` | Astro documents nothing for this either (its own docs site publishes an `llms.txt`, but that is not a framework feature), so both are static file endpoints too, built by the same renderer from `site.ts`. `/llms.txt` follows the [llms.txt convention](https://llmstxt.org): an H1 with the name, a `>` summary, a line on how to install and where the Markdown lives, then `## Pages` (each page's `.md` URL), `## Docs` (raw GitHub URLs of the README, config sync, the kit and template docs and the agent skill) and `## Optional` (source, releases). `/llms-full.txt` is every page's Markdown joined, which costs one function. Both are served as `text/plain; charset=utf-8` from the endpoint, though GitHub Pages sets its own type by extension (4.3 records it). |
| D-W17 | SEO and agent checks | Titles and descriptions are per page in `site.ts` (`pages.home`, `pages.notFound`) and unique. One h1 per page and headings in order (the footer column heads are h2, not the mockup's h3, so the 404 page doesn't jump from h1 to h3). The canonical is `new URL(page.path, Astro.site)`, as Astro's API reference shows. `public/robots.txt` allows every user agent, search and AI crawlers alike, names the sitemap, and points agents at `llms.txt` in a comment. The sitemap lists HTML pages only: `@astrojs/sitemap` 3.7.8 already leaves out the 404 page and endpoints (tried without a filter), and the config's `filter` keeps it that way. `scripts/check-dist.mjs` runs after the build and fails when an HTML page lacks its `.md` twin or the alternate link, when `llms.txt` links a sbxtools.dev URL that isn't in `dist/`, when the sitemap lists anything but HTML pages, when `robots.txt` doesn't name the sitemap, when the font preload doesn't match the `@font-face` URL, or when a host path appears in the output. `pnpm run links` (`scripts/links.mjs`, linkinator's API) serves `dist/`, rewrites `https://sbxtools.dev` to that local server, renders the `.md` files (`markdown: true`) and starts a crawl at every sbxtools.dev URL in `llms.txt`, so the canonical, the twins and `llms.txt` are checked before the first deploy. |

## Page structure

The page follows the mockup's order, with one component per section in
`website/src/components/`. Copy comes from `src/data/site.ts` (D-W9).

| Component | Content | Notes |
| --- | --- | --- |
| `Masthead.astro` | "Docs" (left), mark and wordmark linking to `#top` (centre), "GitHub" (right) | `<header>`. `Logo.astro` holds the inline mark SVG (brackets `--color-ink-2`, cursor `--color-accent`) |
| `Hero.astro` | `GlyphArt.astro`; h1 "Sandboxed agents, with your setup."; the lead line; `InstallTabs.astro`; "All install routes" (`#install`) and "Read the source" | The headline, lead and primary action must be visible at 1280 × 800 |
| `InstallTabs.astro` | the curl, brew, mise and cargo routes (D-W6, D-W8), plus `<copy-command>` | `<fieldset>` with a visually hidden `<legend>Install with</legend>`, and 44 px targets |
| `CommandIndex.astro` | "The sbx you know." and six rows: `sbx run claude`, `omp`, `agy`, `codex --kit ghcr.io/ricardodantas/sbx-tools/mise:1`, `sbx-tools init`, `sbx-tools mcp` | `id="commands"` |
| `SandboxDiff.astro` | "What a new sandbox starts with." and the six-line diff | `role="figure"` with the mockup's `aria-label`. Line numbers are `aria-hidden` |
| `SecretsDiagram.astro` | "Secrets stay on the host.", the two facts, and the typed diagram (`~/.cache/sbx-tools/<name>/config --ro--> /run/host-config`) | `<figure role="img" aria-label>` with the `<pre>` `aria-hidden`, as in the mockup. Paths checked against `cli/src/run.rs` and `docs/config-sync.md` |
| `Delegation.astro` | "Agents hand work to agents.", the two register commands, and a table of `delegate`, `delegation_result`, `list_delegations`, `remove_delegation` | a real `<table>` with `scope="col"` |
| `InstallBand.astro` | "Install in one line.", the sbx v0.56 requirement, three routes, the setup note, and the `sbx-tools init` / `cat sbxenv.yaml` / `sbx env run` session | `id="install"`. The session's YAML comes from the check in D-W9 (e) |
| `Footer.astro` | mark and tagline, Docs, Install and Project columns, licence line | three `<nav aria-label>` columns, links as in the mockup |

Pages and layout:

- `src/layouts/Base.astro`: `<html lang="en">`, the head (below), a skip
  link to `#top` (visually hidden until focused), then the masthead, the
  slot and the footer.
- `src/pages/index.astro`: the sections in order.
- `src/pages/404.astro` builds to `dist/404.html`, which Pages serves for
  any missing path. It uses the same layout, an h1 "Nothing at this path.",
  one line, a link home and the GitHub link, and
  `<meta name="robots" content="noindex">`.

Head, set once in `Base.astro`:

- **Title and description.** `<title>sbx-tools: sandboxed agents, with your
  setup</title>`, plus the mockup's description.
- **Canonical URL.** `<link rel="canonical">` built from `Astro.site`.
- **Markdown twin.** `<link rel="alternate" type="text/markdown">` to the
  page's `.md` URL (D-W15). The 404 page has neither this nor a canonical.
- **Open Graph and Twitter.** `og:type website`, `og:url`, `og:title`,
  `og:description`, `og:image https://sbxtools.dev/og.png`,
  `og:image:width 1280`, `og:image:height 640` and `og:image:alt`, plus
  `twitter:card summary_large_image`.
- **Icons and colour.** `favicon.svg`, plus `favicon-32.png` and
  `favicon-16.png` as PNG fallbacks, `apple-touch-icon.png`,
  `theme-color #040805` (`--color-paper` in sRGB) and
  `color-scheme: dark`.
- **Structured data.** One JSON-LD `SoftwareApplication` with name,
  description, `applicationCategory: DeveloperApplication`,
  `operatingSystem: macOS, Linux`, `license` (Apache-2.0 URL) and
  `codeRepository`. No ratings or counts.
- **Font preload** (D-W5).

`astro.config.mjs`:

```js
import { defineConfig } from "astro/config";
import tailwindcss from "@tailwindcss/vite";
import sitemap from "@astrojs/sitemap";

export default defineConfig({
  site: "https://sbxtools.dev", // no `base`: the site is at the domain root
  integrations: [sitemap({ filter: (page) => !page.includes("/404") })],
  vite: { plugins: [tailwindcss()] },
});
```

`public/robots.txt` allows everything and names
`https://sbxtools.dev/sitemap-index.xml` (D-W17).

Agent-facing files, all static file endpoints rendered from `site.ts` by
`src/lib/markdown.ts` (D-W15, D-W16):

| Endpoint | Builds | Served as |
| --- | --- | --- |
| `src/pages/index.md.ts` | `/index.md` | `text/markdown` |
| `src/pages/llms.txt.ts` | `/llms.txt` | `text/plain` |
| `src/pages/llms-full.txt.ts` | `/llms-full.txt` | `text/plain` |

## Assets

Phase 1 copies these from the exported design files into the repo. Nothing
else from the export is committed. The scratch copies are temporary, so the
repo becomes the only source.

| Exported file | Goes to | Used by |
| --- | --- | --- |
| `hero-sandbox.png` (2587 × 635) | `website/src/assets/hero-sandbox.png` | hero glyph art (D-W10) |
| `github-social-1280x640.png` | `website/public/og.png` | Open Graph and Twitter image, and the GitHub social preview upload |
| `logo-mark.svg` (mark on the paper ground) | `website/public/favicon.svg` | favicon |
| `favicon-32.png`, `favicon-16.png` | `website/public/favicon-32.png`, `website/public/favicon-16.png` | PNG favicons |
| `favicon-180.png` | `website/public/apple-touch-icon.png` | iOS home screen |
| `logo-lockup-dark.svg`, `logo-lockup-light.svg` | `docs/assets/` (same names) | README `<picture>` (D-W14) |
| `logo-1024.png` | `docs/assets/logo-1024.png` | `cli/README.md`, shown on crates.io |

Carried over as text rather than files:

- **Tokens and stamp.** The mockup's `:root` block and its three Hallmark
  stamp comments go into `global.css` (D-W4).
- **Copy.** All the mockup's copy goes into `site.ts`.
- **Logo mark.** The inline SVG path
  (`M4 4H12V8H8V24H12V28H4Z M28 4H20V8H24V24H20V28H28Z`, cursor rect
  `x=13 y=14 w=6 h=10`) goes into `Logo.astro`.

Not committed:

- The mockup HTML. It depends on the canvas runtime and blob URLs.
- The build scripts. They hold machine-specific paths.
- `avatar-400.png`, `social-header-1500x500.png` and
  `logo-mark-transparent.svg`. These are for social profiles, not the site
  (open question 2, answered in 0.2).

Glyph art provenance, for a redo: the generator fills a 196 × 26 grid with
the README's own sentences, using `seed 11`, `sandBase 8`, `sandAmp 3`,
`dust 0.08` and a 14 × 10 cursor gap at column 112. It colours the grid
with `--glyph-0..7`, renders it in Martian Mono at 22 px with
`font-stretch: 75%`, and screenshots it with a transparent background.
Nobody has confirmed that the result was checked against anything beyond
this description. That is acceptable for a decorative image.

Before committing, open every copied SVG and check it has no comments,
metadata, paths or names beyond the drawing (the public-repo guardrails).
The two lockups and the mark were checked while writing this plan: each
holds only `<title>sbx-tools</title>`, paths and fills.

## Accessibility and performance

Hallmark's Floor rules hold in the built page. The ones this build can
break:

- **Colours and fonts.** Every colour and font comes from a token. No
  arbitrary Tailwind values with literal colours or fonts (`[#…]`,
  `[oklch(…)]`, `font-[…]`).
- **Motion.** No `transition-all`, and nothing animates `width`, `height`,
  `top` or `left`.
- **Overflow.** `overflow-x: clip` on `html` and `body`. Never `hidden`,
  never `100vw`.
- **Focus.** `:focus-visible` on every link, label and button, appearing
  instantly. For the radios, the outline goes on the label of the focused
  input.
- **Reduced motion.** `prefers-reduced-motion: reduce` turns off the caret
  blink and the transitions.
- **Scripting off.** With scripting off, everything shows and the tabs
  still work (D-W6).
- **Metrics.** No invented metrics, and no eyebrows or tracked capitals.
- **Width.** The container is capped at 1440 px.

Budget, checked on the built page:

| Thing | Budget |
| --- | --- |
| HTML (gzip) | ≤ 15 KB |
| CSS (gzip, all files) | ≤ 15 KB |
| JavaScript | ≤ 2 KB, the copy element only, no other script |
| Fonts | one request, the 38 KB Latin `wdth` file |
| Hero image | ≤ 120 KB for the variant a 1440 px desktop gets |
| First view, total transfer | ≤ 220 KB |
| Lighthouse, mobile, on the deployed URL | Performance ≥ 95; Accessibility, Best Practices, SEO 100 |
| CLS | ≤ 0.02 |

If axe flags the diff's line numbers (`--color-rule-2` on `--color-paper-2`)
for contrast, they move to `--color-muted`.

## Phases

### Phase 0: confirm before building

- [x] **0.1** Re-run the version checks in the tables above. If a newer
  Astro, Tailwind or `withastro/action` came out since 2026-12-14, take it
  and update the tables. Read the release notes of any major-version
  change before taking it.
  - Result: re-run on 2026-12-14 (`npm view` for every package, `gh api
    .../releases/latest` and `.../commits/<tag>` for the three actions).
    Nothing moved: every version and commit in the tables stands.
    TypeScript latest is still 7.0.2 and `@astrojs/check` 0.9.12 still
    peers on `^5 || ^6`, so 6.0.3 stays.
- [x] **0.2** Answer open questions 1 and 2 (they don't block Phase 1).
  - Result: (1) curl stays first and selected by default, with no
    platform detection. (2) The avatar, social header and transparent mark
    are not committed.

### Phase 1: scaffold and assets

- [x] **1.1** Create `website/` with `pnpm create astro@latest` (minimal
  template, no git, no install). Then `pnpm astro add tailwind sitemap`.
  Pin every version from the table exactly. Add `packageManager`,
  `engines`, `website/.mise.toml` and `website/.gitignore` (D-W1, D-W2).
  If `pnpm install` reports ignored build scripts (esbuild, sharp), approve
  them with `pnpm approve-builds` and commit the setting it writes.
  Scripts:
  - `dev`, `build` and `preview`.
  - `check`: `astro check && node scripts/check-content.mjs`.
  - `links`: `node scripts/links.mjs` (D-W17; it replaced
    `linkinator dist --recurse --skip "^https?://(?!sbxtools\\.dev)"`, whose
    pattern also skipped linkinator's own local server, so it checked 0
    links). External links are checked by hand in 4.3.
  - `check:dist`: `node scripts/check-dist.mjs` (D-W17).
  - `build:ci`: `pnpm run check && astro build && pnpm run check:dist && pnpm run links`.
  - Result: `create astro` refuses a non-empty folder, so it ran
    (`--template minimal --no-git --no-install --yes`) in a scratch folder
    and `package.json`, `astro.config.mjs`, `tsconfig.json` and
    `src/pages/index.astro` were copied in. The template's own
    `AGENTS.md`, `README.md`, `.vscode/` and default favicons were left
    out. `astro add tailwind sitemap --yes` wrote `^` ranges and a
    `src/styles/global.css`; every version is now exact, as in the table.
    pnpm 12.29.0 reported no ignored build scripts (sharp 0.35.6 ships
    prebuilt binaries), so there is no `approve-builds` setting to commit.
    The package is `"private": true`.
- [x] **1.2** Copy the assets in the [Assets](#assets) table, and check the
  SVGs for stray metadata.
  - Result: all eight files copied. `favicon.svg` and both lockups hold
    only `<svg>`, `<title>sbx-tools</title>`, `<g>`, `<path>` and `<rect>`;
    no comments, metadata or namespaces. No PNG carries a text chunk.
- [x] **1.3** Write `global.css`: the stamp, `@import "tailwindcss"`, the
  Fontsource `wdth.css` import, `@theme` with `--*: initial`, the plain
  `:root` tokens and base rules, and the shared component classes ported
  from the mockup (`.well`, `.btn`, `.tab`, `.icon-btn`, `.prompt`, `.arg`,
  `.muted`, `.typed`, `.container`).
  - Result: the token block is `@theme static`, not `@theme`. Tailwind
    only emits theme variables that a utility uses, and the component
    classes read most tokens directly, so `static` emits all of them to
    `:root`. Base rules sit in `@layer base` and the component classes in
    `@layer components`, so utilities still win. `--stretch-art: 75%` was
    added for the glyph art. Acceptance, checked in Chromium 160 on
    `pnpm preview`: `pnpm install --frozen-lockfile && pnpm build` passes,
    `astro check` 0 errors, `bg-paper text-ink font-display p-lg`
    computes to `oklch(0.125 0.012 150)`, `oklch(0.94 0.03 140)`, Martian
    Mono Variable and 24 px, and the same text at `font-stretch: 112.5%`
    is 480 px wide against 384 px at 75%.

Acceptance:

- `pnpm install --frozen-lockfile && pnpm build` passes in `website/`.
- `astro check` reports 0 errors.
- A test page using `bg-paper text-ink font-display p-lg` renders with the
  token values.
- A test element with `font-stretch: 112.5%` renders visibly wider than one
  with 75%.

### Phase 2: the page

- [x] **2.1** Write `site.ts` and `scripts/check-content.mjs` (D-W9). The
  check reads the repo from `--root DIR` (default `..`) and prints each
  failing string and the file it was looked for in.
  - Result: `site.ts` is plain, erasable TypeScript with no imports, so
    the check imports it directly; Node 22.18+ strips the types itself.
    The check needs no dependencies. It passes on the repo (4 routes, 6
    index rows, 4 tools). Pointed (`--root`) at a scratch copy of the repo
    files whose `mcp.rs` renames `delegation_result`, it exits 1 with
    `MCP tool name not found in cli/src/mcp.rs: "name": "delegation_result"`.
    The real `cli/src/mcp.rs` was not touched.
- [x] **2.2** Write the layout, then the masthead and hero first. Run the
  Hallmark skill's `sloplint.mjs` with `--render --stage hero --url
  http://localhost:4321/`, then build the remaining sections and the 404
  page.
  - Result: the hero stage first gave 1 FAIL (34) and 2 REFLEX (44c, the
    hero past the 1440 × 900 fold and its visual off-centre). Both
    REFLEXes came from one bug: Tailwind 4 ships a `container` utility
    (a max-width per breakpoint, so 960 px from `md` up) that beat the
    mockup's `.container` component class, so the page column was 832 px
    wide at 1440. The class is now `.wrap`. The FAIL is a sloplint limit:
    it doesn't follow Astro's frontmatter `import "../styles/global.css"`,
    so it can't see the `html, body { overflow-x: clip }` rule; `Base.astro`
    now also puts `overflow-x-clip` on `<html>` and `<body>`, which says
    the same thing where sloplint looks. At 375 px the masthead wordmark
    overlapped "Docs" and "GitHub"; it is `text-lg` below `sm` and
    `text-2xl` from there. Re-run: clean, 0 FAIL, 0 REFLEX. The hero
    `<Picture>` uses `quality={45}` (the 1312 px AVIF went from 124 KB to
    111 KB, under the 120 KB budget, with no visible change to the glyphs)
    and a `sizes` that subtracts the gutters
    (`(min-width: 90rem) 1312px, (min-width: 60rem) calc(100vw - 128px),
    (min-width: 40rem) calc(100vw - 48px), calc(100vw - 32px)`) instead
    of `100vw`, so a phone at DPR 1.75 takes the 720 px file, not the 1312.
    The 404 page's h1 is "Nothing at this path.", with "Go to the home
    page" and "Open the repo on GitHub".
  - Later change (after launch): the footer's Project column swaps the
    mockup's "Plan" link (`docs/plan.md`) for "For agents", which points
    at the home page's Markdown twin (`pages.home.markdownPath`,
    `/index.md`; absolute in the twin itself). Columns stay 5, 4 and 4
    links, 13 in all. `llms.txt` is not linked from the footer: it already
    lists the twin, and `robots.txt` points agents at it. `pnpm run
    build:ci` passes; `index.html`, `404.html` and `index.md` show the new
    link and no "Plan".
  - Later change (after launch): the Project column now also links
    `llms.txt` and `llms-full.txt`, after "For agents", reversing the
    line above that left `llms.txt` out: the user wants both reachable
    from the footer, on the landing page and in the docs (D-W28). Project
    has 8 links. `check-dist.mjs` fails when the landing footer misses
    either or links one that isn't in `dist/`.
  - Later change: the Project column is gone. Source is the first link in
    Install; the bottom row has the license line on the left, its
    "Apache-2.0" linking to `LICENSE` (`footer.license`), and on the right
    For agents, llms.txt, llms-full.txt (`footer.agentLinks`) and "by
    Ricardo Dantas" (`footer.author`, only the name linked), stacking
    below 40rem.
- [x] **2.3** Write `InstallTabs.astro` and the `<copy-command>` script
  (D-W6 to D-W8).
  - Result: the fieldset holds the four radios and labels, then the four
    panels, as siblings. Each panel is a `<copy-command>` (`display:
    contents`) with the command, the button and its own `aria-live`
    status, which is visually hidden for "Copied" and shown for the
    fallback. Astro inlines the script (no separate JS file).
- [x] **2.4** Write the Markdown twins and `llms.txt` (D-W15 to D-W17):
  `src/lib/markdown.ts`, the three endpoints, the alternate link,
  `robots.txt`, `scripts/check-dist.mjs` and `scripts/links.mjs`.
  - Result: `dist/` gets `index.md` (4.4 KB), `llms.txt` (1.7 KB) and
    `llms-full.txt`. `check-dist` passes (1 page with its twin, 1 sitemap
    URL). On a scratch copy of `dist/` without `index.md` and with an
    extra `llms.txt` link to `/missing.md`, it exits 1 naming all three
    problems. `pnpm run links`: 22 local URLs checked (the page, its
    assets, `index.md`, `llms-full.txt`, the sitemap), 40 external
    skipped. On a scratch `dist/` without `favicon-16.png` it exits 1 with
    `[404] favicon-16.png`; with the `/missing.md` link it exits 1 naming
    it.

Acceptance:

- **Content check.** `node scripts/check-content.mjs` passes. Then change
  one tool name in a scratch copy of `cli/src/mcp.rs` and point the script
  at it: it fails naming that tool.
- **Without JavaScript.** With JavaScript off in the browser, every section
  shows, all four tabs switch the command, and the copy button takes its
  space but is invisible.
- **With JavaScript.** Clicking copy on each tab puts exactly the D-W8
  command on the clipboard, with no `$ `, and the live region says "Copied".
  With clipboard permission denied, the text is selected and the fallback
  message shows.
- **Keyboard.** Tab reaches the skip link, the masthead links, the radio
  group (arrow keys switch routes), copy, both buttons and every footer
  link, each with a visible focus outline.
- **Reduced motion.** With reduced motion on, the caret shows without
  blinking.
- **Fold.** At 1280 × 800 the h1, lead line and the install well with
  "All install routes" are visible without scrolling. At 375 px wide
  nothing scrolls sideways.
- **Links.** `/does-not-exist` in `pnpm preview` shows the 404 page.
- **Agents.** `dist/index.md` exists and starts with an H1, `index.html`
  links it as `rel="alternate" type="text/markdown"`, every sbxtools.dev
  link in `llms.txt` is in `dist/`, and the sitemap lists only `/`
  (`check-dist`).

Result, checked with Playwright (Chromium 160) on `pnpm preview`: all of
the above pass. Without JavaScript every h1 and h2 renders, each of the
four labels shows its own D-W8 command, and the copy button is 44 × 44
with `visibility: hidden`. With clipboard permission, each tab's button
puts exactly its D-W8 command on the clipboard, the status reads
"Copied", the check icon shows and is gone after 1.5 s. With
`writeText` rejecting, the selection is exactly the command and "Selected.
Press Cmd+C or Ctrl+C." shows. Tab order: skip link, Docs, home, GitHub,
the curl radio, copy, both buttons, the 13 footer links, each with an
outline; ArrowRight on the radio switches to brew. Reduced motion: the
caret's animation has finished and its opacity is 1. At 1280 × 800 the
h1, lead, install well and primary button are all inside the viewport; at
375 px `scrollWidth` equals the viewport. `/does-not-exist` answers 404
with the 404 page and `noindex`.

### Phase 3: quality gates

- [x] **3.1** Run the Hallmark skill's `sloplint.mjs` against `website/src`
  with `--genre modern-minimal --render --url http://localhost:4321/`
  (dev server running). Fix every FAIL, and fix or waive every REFLEX. Put
  the waivers under the stamp in `global.css`, each with its reason.
  - Result: the first run gave 4 FAIL, all gate 50 ("display header word
    with no overflow-wrap") on the h2s of the index, diff, delegation and
    install sections, and nothing else. They were false positives: the
    gate read the unresolved expression `{commandIndex.heading}` as one
    19-letter word, and it only counts CSS rules in the same folder as the
    component, so it can't see the base `h1, h2, h3 { overflow-wrap:
    break-word; min-width: 0 }` in `global.css` (the same limit as gate 34
    in 2.2). No real heading has a word longer than 10 letters, and the
    render tier found no overflow at 375 px. The section components now
    destructure their data (`const { heading } = commandIndex`), and the
    re-run is clean: **0 FAIL, 0 REFLEX, 0 WARN**, and 1 DISMISSED (gate
    58, 89 words on the 1440 screen from y 600), which is the mockup's own
    dismissal carried over in the stamp. No waivers were needed, so none
    sit under the stamp. sloplint ran from a scratch folder, so its
    `.hallmark/` screenshots stayed out of the repo; the render tier used
    `puppeteer-core` and Playwright's Chromium 160 through
    `HALLMARK_PUPPETEER` and `CHROME_PATH`.
- [x] **3.2** Run axe (or Lighthouse's accessibility audit) on `/` and
  `/404`, and measure the budget table against `pnpm preview`.
  - Result: axe-core 4.14.1 at 1440 and 375 px: **0 violations** on `/`
    and `/404`. On `/`, axe leaves colour contrast "incomplete" for the
    six diff line numbers (one character, `aria-hidden`) and for text in
    the scrollable `<pre>` blocks, so it neither passes nor fails them.
    Measured by hand: the line numbers (`--color-rule-2` on
    `--color-paper-2`) are 1.98:1, and 1.70:1 on the added lines' wash.
    The rule above moves them to `--color-muted` only if axe flags them,
    and it doesn't, so they keep the mockup's colour; if they should meet
    4.5:1 anyway, `--color-muted` gives 5.90:1 and 5.06:1. Every other
    text pair passes (muted 5.06 to 6.14, ink-2 11.31, accent about 14).
    Lighthouse 13.8.0, mobile, on `pnpm preview`: `/` scores Performance
    100, Accessibility 100, Best Practices 100, SEO 100 (and Agentic
    Browsing 100), CLS 0, LCP 0.75 s, TBT 0. `/404` scores 100 on all but
    SEO, 63, from `is-crawlable`: that is the intended `noindex`. Budget,
    measured on the build: HTML 4.95 KB gzip (`index.html`, 19.0 KB raw);
    CSS 5.48 KB gzip, one file; JavaScript 763 bytes (440 gzip), the copy
    element only, inlined, no `.js` file; fonts one request, the 37.6 KB
    Latin `wdth` file; hero 111.7 KB at 1440 px (the 1312 px AVIF) and
    38.1 KB on a 412 px phone at DPR 1.75 (the 720 px AVIF); first view at
    1440 px, 4 requests, 160.3 KB; on the phone, 4 requests, 86.8 KB. All
    within budget.
- [x] **3.3** Check `dist/`:
  - `sitemap-index.xml` and `sitemap-0.xml` list only
    `https://sbxtools.dev/`.
  - `robots.txt`, `CNAME`, `og.png`, `404.html` and the favicons are at
    the root.
  - The font preload URL equals the `@font-face` URL in the built CSS.
  - `grep -rE '/Users/|/home/|@' dist` finds no paths or emails, apart from
    the expected `@` in CSS and the JSON-LD context.
  - Result: the sitemap lists only `https://sbxtools.dev/`. `robots.txt`,
    `CNAME` (`sbxtools.dev`; D-W11 had not been done in Phase 1 and was
    added here), `og.png`, `404.html`, the three favicons,
    `apple-touch-icon.png`, `index.md`, `llms.txt` and `llms-full.txt`
    are at the root. The preload and the `@font-face` both use
    `/_astro/martian-mono-latin-wdth-normal.1TqSgyfh.woff2`. The grep
    finds `/home/agent` (the sandbox's home in the config-sync diagram,
    in `index.html`, `index.md` and `llms-full.txt`) and `@` only in the
    JSON-LD (`@context`, `@type`), the diff's `@@` hunk line and CSS
    at-rules. No host paths, no emails. `check-dist` now runs all of this
    except the root-file list on every build.

Acceptance:

- sloplint: 0 FAIL, and every REFLEX fixed or waived on the record.
- axe: 0 violations.
- Lighthouse, mobile, on `pnpm preview`: at or above the budget.
- `pnpm run links`: 0 broken.
- `pnpm run check:dist`: passes.

Result: all pass. `pnpm install --frozen-lockfile && pnpm run build:ci`
passes from an empty `dist/`: `astro check` 0 errors, `check-content` ok,
the build, `check-dist` ok, and `links` 22 checked, 0 broken.

### Phase 4: workflow and deploy

- [x] **4.1** Write `.github/workflows/website.yml` (D-W12, D-W13) with the
  pinned actions from the table, and run `actionlint` (`scripts/test` runs
  it on every workflow).
  - Result: written as D-W12 and D-W13 say; `deploy` also names its
    environment URL from `deploy-pages`' `page_url` output. The `paths`
    list is repeated under `push` and `pull_request` (YAML anchors would
    work but no other workflow here uses them). `withastro/action` v6.1.4
    runs its own install (`pnpm install`, which is frozen on CI), restores
    the Astro image cache, runs `build-cmd` in `website/` and uploads
    `website/dist/` with `actions/upload-pages-artifact`, all pinned by
    commit inside the action. actionlint 1.7.12: no findings on all four
    workflows.
- [x] **4.2** Open a PR with the site. Only `website.yml` runs, as `build`
  without `deploy`. `ci.yml`, `release.yml` and `cli-release.yml` don't
  appear in its checks.
  Result: PR #1. Its checks were `website.yml` `build` (passed in 30 s) and
  `deploy` (skipped), plus the WIP app. No other workflow ran.
- [x] **4.3** Merge. `deploy` publishes.
  - Result: PR #1 merged as `97c9c5e`; its `website.yml` run built and
    deployed, and the `github-pages` deployment's status is `success`.
    `https://sbxtools.dev/` answers 200; `http://sbxtools.dev/`,
    `https://www.sbxtools.dev/` and `http://www.sbxtools.dev/` answer 301
    to `https://sbxtools.dev/` (after the certificate fix under "Domain and
    Pages"). `/nope` answers 404 with the site's 404 page. `og.png`,
    `sitemap-index.xml` and `robots.txt` answer 200.
    **Agent files:** `/index.md` comes as `text/markdown; charset=utf-8`,
    `/llms.txt` and `/llms-full.txt` as `text/plain; charset=utf-8`, so
    Pages' types match the endpoints' headers; the live `llms.txt` is
    byte-identical to `dist/llms.txt`.
    **Lighthouse 13.8.0, mobile, on the live URL:** Performance 100,
    Accessibility 100, Best Practices 100, SEO 100, CLS 0, LCP 1.03 s,
    TBT 0, 88.8 KB transferred.
    **Links:** every external link on the page opens (200): the GitHub
    repo, docs folder and the eight file links, releases, LICENSE,
    crates.io, ricardodantas.me, and the raw `install.sh` URL in the
    install command. crates.io answers 404 to a request without
    `Accept: text/html` (it serves its app by content type) and 200 to a
    browser; the crate exists in its API.
    **Open Graph:** the page's `og:` and `twitter:` tags carry the title,
    description, `https://sbxtools.dev/og.png` (1280 × 640, alt text set)
    and `summary_large_image`; the live `og.png` is a 1280 × 640 PNG,
    byte-identical to `website/public/og.png`. opengraph.xyz answered 429
    (rate limit), so the card was checked with Bluesky's card service
    (`cardyb.bsky.app/v1/extract`, what the Bluesky composer uses): it
    returns the title, description and the image, and its image proxy
    serves `og.png` as a 1280 × 640 PNG.

Acceptance:

- `curl -sI https://sbxtools.dev` answers `200`.
- `http://sbxtools.dev` and `https://www.sbxtools.dev` redirect to
  `https://sbxtools.dev/`.
- `https://sbxtools.dev/nope` answers `404` with the site's 404 page.
- The latest `github-pages` deployment's status is `success`:
  `gh api 'repos/ricardodantas/sbx-tools/deployments?environment=github-pages&per_page=1'`,
  then `gh api repos/ricardodantas/sbx-tools/deployments/<id>/statuses
  --jq '.[0].state'`. (The Pages API's `status` is `null` for Actions
  deploys, and its legacy builds endpoint answers 404.)
- The Open Graph card shows `og.png` in a card validator (opengraph.xyz or
  the X / Bluesky composer).
- The external links (GitHub, crates.io, raw `install.sh`,
  ricardodantas.me) open.
- Lighthouse on the live URL meets the budget.
- **Agent files.** `curl -sI https://sbxtools.dev/index.md` answers `200`
  with `content-type` `text/markdown` or `text/plain`, and
  `curl -s https://sbxtools.dev/llms.txt` returns the file that is in
  `dist/`. GitHub Pages picks the type by extension, not from the
  endpoint's header (D-W16): record the `content-type` it sends for
  `.md` and `.txt` here.

### Phase 5: README, repo settings, docs

- [x] **5.1** `README.md`: the `<picture>` logo (D-W14), and a website link
  above the badges row (`<a href="https://sbxtools.dev">sbxtools.dev</a>`).
  `cli/README.md`: `logo-1024.png` instead of `logo.jpg`, at
  `width="160"`. This edit starts `cli-release.yml`'s test job but releases
  nothing without a version bump. crates.io shows the new logo from the
  next CLI release on.
  - Result: done as written, `alt="sbx-tools"` in both. `logo.jpg` stays
    for the published crate pages. `pnpm run build:ci` still passes after
    the README edit (the content check reads it), and the relative paths
    resolve.
- [x] **5.2** After the deploy is verified, the repo homepage:
  `gh repo edit ricardodantas/sbx-tools --homepage https://sbxtools.dev`.
  - Result: done; `gh repo view --json homepageUrl` returns
    `https://sbxtools.dev`.
- [x] **5.3** By hand, on GitHub: Settings › General › Social preview ›
  upload `website/public/og.png` (1280 × 640, 298 KB, within GitHub's
  1 MB limit).
  - Result: uploaded on the repo settings page. GitHub's GraphQL API
    reports `usesCustomOpenGraphImage: true`, and the image at
    `openGraphImageUrl` is a 1280 × 640 PNG.
- [x] **5.4** `AGENTS.md`:
  - **Under "Status and source of truth":** add the bullet "the website
    (`website/`, Astro and Tailwind, deployed to https://sbxtools.dev by
    `website.yml`): docs/website-plan.md (linked). Copy and
    commands live in `website/src/data/site.ts`; `pnpm check` in
    `website/` compares them with `README.md`, `install.sh`, `sbxenv.yaml`
    and `cli/src/mcp.rs`, so change both in one PR."
  - **Under "Releases":** add a `website.yml` bullet.
  - Result: both added. The "Work in a git worktree" section, added
    meanwhile, is kept as it was.
- [x] **5.5** `docs/release-workflow.md`:
  - "Three workflows" becomes four, with a `website.yml` row in the table.
  - Add a "Website (`website.yml`)" section covering the triggers (D-W13),
    build on PRs, deploy on `main`, the content check, and the Pages
    settings already in place.
  - While there, the stale "Manual publish" description of this page in
    `docs/README.md` becomes "CI and automatic releases".
  - Result: done. The new section also says how to check a deploy (the
    deployment's status, since the Pages API's `status` is `null` for
    Actions deploys). `docs/README.md`'s row for this plan now says
    built.
- **Dependabot alerts (found after the merge, fixed in this phase).**
  After the merge, Dependabot opened seven medium alerts on
  `website/pnpm-lock.yaml`, one per advisory, on three build-time
  packages: `css-what` (GHSA-4x64-245j-54h4, GHSA-2xp8-p559-r942,
  GHSA-9j36-46c5-8qff), `glob` (GHSA-c6wh-w8c3-cv3g, GHSA-qxr8-q827-836c)
  and `minimatch` (GHSA-c859-jr93-m5j4, GHSA-g3hv-75wg-m249). Its three
  security-update runs failed with `security_update_not_possible`. Not
  a pnpm 12 problem: Dependabot detected pnpm 12.29.0 from
  `packageManager` and read the lockfile. Each package is transitive and
  its parent's range stops below the patched version:
  `css-what` 7.0.0 (patched 8.1.0) through `svgo` 4.1.0 (`^7.0.0`, via
  `astro` and `css-select` 6), and `glob` 13.0.7 (patched 14.0.6) and
  `minimatch` 10.2.6 (Dependabot's lowest safe version 11.0.10) through
  `linkinator` 8.1.0 (`glob ^13.0.0`). None of them reaches the browser; `svgo` runs only
  when Astro optimises SVGs, `linkinator` only in the link check. Fixed
  with `overrides` in `website/pnpm-workspace.yaml` (pnpm 12 reads
  settings there, not from `package.json`), each scoped to the
  vulnerable range: `css-what@<8.1.0` → `^8.1.0`, `glob@<14.0.6` →
  `^14.0.6`, `minimatch@<11.0.10` → `^11.0.10`. Resolved: css-what
  8.1.0, glob 14.0.9, minimatch 11.0.13. css-what 8 keeps the 7 API
  (same exports and types; it drops the CommonJS build), and svgo 4.1.0
  with it still applies a CSS selector rule (`inlineStyles` on
  `.a > rect[fill=red]:first-child`). `pnpm run build:ci` passes,
  including the link check on glob 14. No `.github/dependabot.yml`
  change is needed for these: security updates already run on
  `/website` without one. The alerts close when the lockfile on `main`
  has the patched versions. Drop each override once `svgo` and
  `linkinator` allow the patched ranges.
- [x] **5.6** This plan: change the status to built, and add each phase's
  result under its box, as in [plan.md](plan.md).
  - Result: status set to built, every box carries its result, and the
    open questions are marked answered (0.2).

Acceptance:

- On github.com, the README logo switches with the colour scheme.
- The repo's About box shows sbxtools.dev.
- A link shared on Bluesky shows the social preview.
- Relative links in the changed docs resolve.

## Risks

- **Copy drift.** The content check covers commands, tool names and the
  sample file, not prose. Changes to sentences ("Secrets stay on the host")
  still need a human eye. AGENTS.md tells agents to update both in one PR.
- **`withastro/action` bumps pinned tools.** Its v6 pins its own pnpm,
  Node setup and upload actions, so a future tag can change them. Pinning
  it by commit keeps that under our control, and updates come as deliberate
  bumps.
- **TypeScript 7.** `@astrojs/check` 0.9.12 accepts only TypeScript 5 or 6.
  Stay on 6.0.3 until it widens its peer range.
- **Fontsource layout.** The plan relies on `wdth.css` and the file name
  `martian-mono-latin-wdth-normal.woff2` in 5.3.1. A package update could
  rename them. The pinned version and the preload check in 3.3 catch it.
- **Cloudflare proxy.** Turning on the orange cloud for `sbxtools.dev` or
  `www` would break GitHub's certificate renewal (current certificate
  expires 2027-03-14). Keep both records DNS-only.
- **The brew and cargo one-liners** (D-W8) differ from the README's
  separate commands. If `setup` changes how it is invoked, the content
  check catches the command name but not the order. The order is
  install, then setup, and that is unlikely to change.

## Open questions

Both answered in 0.2: curl stays first and selected, and the brand files
stay out of the repo.

1. **Install tab order and default.** The mockup puts curl first and
   selected. Keep that, or pick the default from the visitor's platform?
   This plan keeps curl, which needs no script and works on every
   supported OS.
2. **Brand files.** Commit the avatar, social header and transparent mark
   to `docs/assets/brand/` for future posts? This plan leaves them out
   because neither the site nor the README uses them.

## Docs site (Starlight)

Added 2026-12-14. The masthead's "Docs" link and the footer's Docs column
pointed at Markdown files on GitHub. This section replaces them with a
documentation site at https://sbxtools.dev/docs/, built with
[Starlight](https://starlight.astro.build) inside the same Astro project,
styled with the site's design system, and readable by agents the same way
the landing page is.

### Checked on 2026-12-14 (docs)

- **Versions.** `@astrojs/starlight` 0.43.3 (latest; peer `astro ^7.2.10`,
  so Astro 7.5.1 fits). `@astrojs/starlight-tailwind` 5.0.0 (Tailwind 4).
  `starlight-llms-txt` 0.12.0 (by a Starlight maintainer, peer Starlight
  ≥ 0.41). Pagefind comes with Starlight (`pagefind` ^1.5.2).
- **Peer conflict.** Starlight 0.43.3 depends on
  `@astrojs/markdown-satteri` ^0.4, and the `@astrojs/mdx` it pulls in
  resolves to 8.2.0, which wants ^0.5 (Astro 7.5.1 itself is on 0.5).
  `pnpm peers check` fails. The fix upstream is
  withastro/starlight#4397 (open). Until it ships, `@astrojs/mdx` is pinned
  to 8.1.6, the last version whose peer range is ^0.4, in
  `website/pnpm-workspace.yaml`'s `overrides`.
- **Existing project, subpath.** Starlight's manual setup (Context7,
  `/withastro/starlight`, "Use Starlight at a subpath") puts the content in
  a subfolder of `src/content/docs/` to get a URL prefix:
  `src/content/docs/docs/**` builds to `/docs/**`. The collection is
  `docs` with `docsLoader()` and `docsSchema()` in `src/content.config.ts`.
  Starlight injects a `[...slug]` route; `src/pages/index.astro` keeps `/`
  because a static route beats a rest route. It also injects a 404 route
  unless `disable404Route: true`, which keeps ours.
- **Sitemap.** Starlight adds `@astrojs/sitemap` only when it isn't already
  configured (`dist/index.js`, `allIntegrations.find(...)`), so ours, with
  its filter, stays in charge and lists the docs pages.
- **Prefetch.** Starlight sets Astro's `prefetch` to `prefetchAll` unless
  the config sets it, which would add a prefetch script to the landing page
  too. `astro.config.mjs` sets `prefetch: false`: the landing page ships
  no new JS, and docs pages are small enough not to need it.
- **Tailwind's scan.** Tailwind 4 scans every source file, so words in the
  docs pages and scripts (`block`, `inline`, `relative`) added utilities to
  the landing page's CSS. `global.css` lists the docs folders and scripts
  under `@source not`; the landing CSS is byte-identical to main's.
- **Content cache.** Astro caches rendered Markdown in
  `node_modules/.astro`, keyed by content, so an Expressive Code config
  change (theme, plugin) doesn't show until `rm -rf node_modules/.astro`.
  CI builds from scratch, so only local builds see it.
- **Expressive Code frames.** With `useStarlightUiThemeColors`, Starlight
  writes its own frame colours (and window-dot opacity 0.75) into each
  theme, and those beat the global `styleOverrides.frames`. The design
  system's frame settings go in through `customizeTheme`, which Starlight
  calls after its own.
- **Spike.** A two-page spike built `/docs/`, `/docs/guides/x/`, their
  twins (`/docs.md`, `/docs/guides/x.md`) from one endpoint, and the
  landing page byte-for-byte as before; `check-dist` failed the docs pages
  for the missing alternate link and font preload, as it should.
- **Design system.** The docs follow the **"sbx-tools design system"**
  artifact (claude.ai, slug `86b02a57-5850-4bd3-8e77-c13d866f0511`): its
  tokens (dark = the landing page's `global.css` values, light = its
  reading theme), its Starlight mapping and its component specs (DocsHeader,
  Sidebar, TableOfContents, PageTitle, Prose, CodeBlock, Tabs, Aside,
  Steps, LinkCard, Table, Badge, Pagination). Every Starlight selector it
  names (`.sidebar-content`, `.group-label .large`, `starlight-tabs`,
  `.starlight-aside--*`, `.starlight-aside__title`, `.sl-link-card`,
  `.pagination-links`, `.sl-steps`, `.sl-badge`, `site-search`,
  `starlight-theme-select`, `starlight-toc`) exists in Starlight 0.43.3.

### Decisions (docs)

| # | Question | Decision |
| --- | --- | --- |
| D-W18 | Where the docs live | **Starlight in the same Astro project, under `/docs/`**, from `website/src/content/docs/docs/`. One build, one deploy, one domain, one sitemap; the landing page and its checks don't change. A second Astro project would duplicate the fonts, tokens, checks and workflow. Starlight is the documented Astro docs framework, and it brings the sidebar, table of contents, search, pagination, edit links, light and dark themes and accessible components. `disable404Route: true` keeps our 404; `prefetch: false` keeps the landing page's JS as it was. |
| D-W19 | Information architecture | Four sidebar groups, in this order. **Start here:** Overview (`/docs/`), Install, Quick start. **Guides:** Running agents (claude, omp, agy, codex), Projects and `sbxenv.yaml`, The mise kit, The Rex kit (from CLI 1.34.0), Config sync and secrets, Delegation (MCP), API keys for agents (1Password for agents until CLI 1.21.0; `/docs/guides/1password/` redirects to `/docs/guides/secrets/`). **Reference:** CLI commands and flags, MCP tools, `sbxenv.yaml`, Templates (omp, agy). **Project:** How releases work, Contributing (links to the design docs on GitHub). The sidebar is written out in `src/data/docs-nav.ts`, not autogenerated, so the order is deliberate; `getDocs()` fails the build when a page and the sidebar disagree. |
| D-W20 | Content source | **User docs written for the site**, from the README, `docs/config-sync.md`, `docs/kits/mise.md`, `docs/templates/*.md`, `docs/secrets.md` (`docs/1password.md` from CLI 1.17.0 to 1.20.0, `docs/1password-mcp.md` before), `skills/sbx-tools/SKILL.md` and the clap help in `cli/src/main.rs`. Each page answers one user task; build details (Dockerfile stages, digests, sizes, descriptor internals) stay in the repo's `docs/`, which remain the contributor and design docs, linked from the Contributing page. The README keeps its install and usage sections; its Docs list gains a link to the site. Pages are plain `.md` (no MDX): titles of seven words or fewer, descriptions of twelve or fewer (the design system's PageTitle rule). |
| D-W21 | Styling | **The sbx-tools design system, in plain CSS on Starlight's `--sl-*` variables.** `src/styles/docs-tokens.css` holds the design system's colour tokens for both themes and is the only file with literal colours; `src/styles/docs.css` maps them onto `--sl-*` and adds the rules variables can't reach (heading width, dotted links, focus ring, asides, sidebar, table of contents, tables, square corners, reduced motion). Both go in `customCss` after the Fontsource file. Not `@astrojs/starlight-tailwind`: the site's `global.css` resets Tailwind's theme (`--*: initial`) and styles bare elements in `@layer base`, which would fight Starlight's own layers, and the docs need no utility classes. Starlight follows the system theme, with its theme select: dark is the landing page's Terminal palette, light is the design system's reading theme. `scripts/check-docs.mjs` fails when a dark token differs from `global.css` (`warn`, for cautions, is the design system's one new token), when the light block names different tokens, or when `docs.css` or a docs component writes a literal colour. Font: Martian Mono Variable everywhere (`--sl-font`, `--sl-font-mono`), headings at 112.5% width, body 87.5%, the table of contents 75%; the same Fontsource file as the landing page, preloaded. Weights 400, 500 and 600 only. Its OFL licence ships at `/licenses/martian-mono-OFL.txt`, linked from the Contributing page. |
| D-W22 | Shared chrome | Override Starlight's `SiteTitle` with the sbx-tools mark and wordmark plus a "docs" tag (the landing page's `Logo` drawn with the tokens, since docs pages don't load Tailwind); `PageTitle` to show the frontmatter description under the title (Starlight keeps it in `<meta>` only); and `Head` to add the Markdown alternate link, the font preload and the PNG favicons. `editLink.baseUrl` points at `website/src/content/docs/` on GitHub. `social` has the GitHub link. The header keeps Starlight's search and theme select. The landing page's masthead "Docs" link and the footer's Docs column point at `/docs/` pages. |
| D-W23 | Code blocks | Expressive Code with two themes built from `docs-tokens.css` in `src/lib/code-theme.ts` (tinycolor has no `oklch()`, so tokens become hex): comments `muted`, keys `ink-2`, strings `accent`, the rest `ink`, on `paper-2`. Frames per the design system's CodeBlock, set through `customizeTheme` (see "Checked"): square, no shadow, no window dots, title bars and tabs from the tokens; a terminal block shows its title bar only when it has a title. `console` blocks get the copy button, and our plugin `src/lib/code-copy.ts` makes it copy the commands only: `$ ` prompts, comments and output are left out, `\` continuations kept (Expressive Code alone copies the prompt). It also names each code block (`aria-label`, from its first command), because Expressive Code makes a block that scrolls a `region` landmark and axe wants landmarks told apart. `check-dist` fails a page whose copy text starts with `$ `. |
| D-W24 | Agent output for the docs | **Our own endpoints, like D-W15 and D-W16, not `starlight-llms-txt`.** That plugin injects `/llms.txt` and `/llms-full.txt` itself, which would clash with the existing endpoints that also cover the landing page, and it writes no per-page Markdown. Instead: (1) one endpoint, `src/pages/[...slug].md.ts`, writes every docs page's Markdown twin at its path plus `.md` (`/docs/` is `/docs.md`, `/docs/install/` is `/docs/install.md`), from the entry's own source: the title as H1, the description as a quote, then the body with site links made absolute and Starlight's `:::note`/`tip`/`caution`/`danger` asides turned into `> **Title:**` quotes. (2) `llms.txt` gains a `## Docs` list with every docs twin and its description, in sidebar order, and keeps the agent skill and the raw README under Optional; `llms-full.txt` appends every docs page after the home page. (3) Each docs page's head has the `rel="alternate" type="text/markdown"` link. `check-dist` already fails a page without a twin or the link. |
| D-W25 | Checking the docs against the code | A separate script, `scripts/check-docs.mjs`, run by `pnpm check` after `check-content.mjs`. It reads every docs page and fails when: an `sbx-tools <command> [subcommand]` names a command that isn't in `cli/src/main.rs`'s `Cmd` or `McpAction` (`OpMcpAction` until CLI 1.17.0); a `--flag` on an `sbx-tools` line isn't a clap flag in `cli/src/main.rs` or a flag `cli/src/run.rs` parses; an MCP tool name in inline code isn't in `cli/src/mcp.rs` (or `cli/src/op_mcp.rs` until CLI 1.17.0; since then an `op_` tool name fails as gone); the CLI reference page misses a flag or lists one that doesn't exist; the MCP tools page misses a tool; an install command isn't in the README; a page lacks a title or description, or is `.mdx`. It also holds the colour rules of D-W21. `website.yml` gains `cli/src/main.rs`, `cli/src/run.rs` and `cli/src/mcp.rs` in its `paths` (and `cli/src/op_mcp.rs` until CLI 1.17.0), so a CLI change re-checks the docs. |
| D-W26 | Budgets for docs pages | Lighthouse mobile on `/docs/` and the longest page: Performance ≥ 95, Accessibility, Best Practices and SEO 100, CLS ≤ 0.02. JavaScript: Starlight's own scripts (search dialog, table of contents, mobile menu, theme) up to **25 KB gzip** on first load; Pagefind's UI and index load only when search opens and don't count. CSS ≤ 30 KB gzip. One font file, the same as the landing page. axe: 0 violations in both themes. Hallmark sloplint's static gates on `website/src` and its render tier on every docs page. |
| D-W27 | Markdown twin from the page | Every docs page has **Copy as Markdown** and **Copy URL for Agents** under the title (`PageTitle` override), small quiet secondary buttons in the design system (13 px text, 32 px high), each with a 14 px square icon after the label (copy, link) that turns into a check for 2 s after a copy. Markdown is **fetched from the twin on click**, not embedded: the longest twin is 14 KB, which would grow every page's HTML for a click few make; the twin is same-origin, already built and cached. A `ClipboardItem` built from the fetch keeps Safari's user-gesture rule; `writeText` is the fallback. The link is the absolute twin URL, the same as the `<link rel="alternate" type="text/markdown">`. Without JavaScript both are links to the twin; `<copy-page>` swaps in buttons of the same size (no layout shift). A polite live region says "Markdown copied." or "URL copied." for 2 s; a failure stays, in `--error`, with a link to the file. `check-dist.mjs` fails on a docs page without both controls or whose link isn't its own built twin. Not on `/`. |
| D-W28 | Agent links in the docs footer | A `Footer` override keeps Starlight's footer (edit link, pagination) and adds one row of plain links under a hairline: **For agents** (the page's own twin, D-W24), **llms.txt** and **llms-full.txt** (D-W16). Muted body-face labels, `--accent` on hover, the shared `:focus-visible` ring; no JavaScript. The landing footer's bottom row links the same two files (right end). `check-dist.mjs` fails on a page whose footer misses one or links a file not in `dist/`. |

### Phase 6: docs site

- [x] **6.1** Install Starlight 0.43.3 (exact), pin `@astrojs/mdx` (see
  "Checked"), add `src/content.config.ts`, the Starlight integration
  (`disable404Route`, sidebar per D-W19, `editLink`, `social`,
  `customCss`, component overrides) and the twin endpoint.
  Result: `pnpm install --frozen-lockfile` and `pnpm peers check` ("No peer
  dependency issues found") pass with the `@astrojs/mdx` 8.1.6 override.
  `prefetch: false` and the `@source not` lines keep the landing page's JS
  and CSS exactly as on main (the CSS file is byte-identical,
  `Base.CcX7ezul.css`; the HTML differs only in the Docs links).
- [x] **6.2** Write the theme (D-W21), the `SiteTitle`, `PageTitle` and
  `Head` overrides (D-W22) and the Expressive Code themes and copy plugin
  (D-W23).
  Result: `docs-tokens.css` and `docs.css` follow the design system's
  Starlight mapping and component specs. Asides carry a typed glyph
  (`[i]` `[+]` `[!]` `[x]`), the title word and their own border (solid,
  accent, dashed, 2px); the current page is in inverse video; the table of
  contents marks the current heading with an accent block. Deviations from
  the design system, each for a check: table names wrap instead of staying
  on one line (a scrolling table fails axe `scrollable-region-focusable`;
  the 1Password troubleshooting table's first column holds long error
  text), the search button's Ctrl K hint is hidden (visible text outside
  the button's accessible name fails WCAG 2.5.3; `aria-keyshortcuts`
  still announces it), and untitled terminal frames drop the empty title
  bar. `data-code` on every `console` block holds the commands without
  `$ `.
- [x] **6.3** Write the pages (D-W19, D-W20).
  Result: 15 pages, all plain Markdown, in the sidebar order of D-W19.
  Headings were shortened to fit the 225px table-of-contents column
  ("Install script", "Claude and MCP servers", "Several servers", "How
  secrets stay safe", "Delegation (mcp)", "1Password (op-mcp)") and
  descriptions to twelve words or fewer.
  - Later change (after launch): a reader couldn't tell whether delegation
    works with any agent or only omp and agy. The Delegation guide gains a
    "Which agents" section that separates the two sides. The agent that
    does the task is `omp` or `agy` only (`TEMPLATES` in `cli/src/stage.rs`,
    the `delegate` schema enum and `bail!` in `cli/src/mcp.rs`, and the unit
    test that rejects `"agent": "claude"`), and it starts with
    `--static-mcp none`. The agent that asks is any agent whose sandbox
    loads sbx's MCP gateway. omp and agy do (plan 6.2), tested with omp
    asking (plan 6.3). Docker's MCP gateway docs name the integrations that
    register it at startup as Claude Code, Codex, Devin, Kiro and OpenCode;
    those are documented but untested with sbx-tools, and plan 9.1 saw
    sbx's `mcp-gateway` in `claude mcp list`. Docker's docs say nothing
    either way for copilot, cursor, docker-agent and droid, so the page
    says how to check. The MCP tools reference, Overview, Quick start,
    README and skill say the same; the landing page's line ("One sandbox
    starts omp or agy in another") already named the receivers and is
    unchanged. `pnpm install --frozen-lockfile && pnpm run build:ci` passes
    (`check-docs` ok, `links: ok, 60 checked`, including the new
    `#which-agents` anchor) and `scripts/test` passes.
  - Later change (plan Phase 10): the agent that does the task can be any
    agent sbx runs (all but `shell`), so "Which agents" gains a per-agent
    table (sign-in, what was tested) and the MCP tools reference a table of
    the command each agent runs. The landing line now reads "One sandbox
    starts omp, agy, claude, codex or any other sbx agent in another".
  - Later change (after launch): the 1Password guide didn't say how else
    to give the server its token, or when to use each flag. It gains "Give
    it the token" (a 1Password item with `--token-ref`, recommended; a 0600
    file with `--token-file`; `OP_SERVICE_ACCOUNT_TOKEN`), with an example
    and a "pick it when" line for each, and "Choose the flags", one
    runnable scenario per flag, replacing "Writes and Environments" and
    "Several servers". Sources: `load_token` and `add` in
    `cli/src/op_mcp.rs`, `OpServeArgs`/`OpAddArgs` in `cli/src/main.rs`
    (`add` requires one of the two token flags), D-OP1 and probe 0.1 in
    the 1Password plan. The environment variable is the sbx daemon's
    environment from when it started; `sbx mcp add` has no option to set
    one for a `--command` server, and neither `sbx daemon restart --help`
    nor Docker's MCP gateway page says whether a restart takes the
    caller's environment, so the page says that, tells how to notice it
    (the tools don't show up), and recommends the item or the file. The
    variable is the natural route when another MCP client starts
    `sbx-tools op-mcp` (a stdio server with no subcommand), shown with a
    Claude Code `.mcp.json` `env` block. The CLI reference gains a "When to
    use it" column, and README, the skill and `docs/1password-mcp.md` name
    the three options the same way. `pnpm install --frozen-lockfile && pnpm
    run build:ci` passes (`check-docs: ok (15 pages, 8 commands, 35 flags,
    13 MCP tools, 5 theme files)`, `links: ok, 60 checked`) and
    `scripts/test` passes.
- [x] **6.4** Agent output and checks: the twin endpoint (D-W24),
  `llms.txt` and `llms-full.txt`, `check-docs.mjs` (D-W25), and the
  `website.yml` paths.
  Result: 15 twins, each starting with its H1, with no `:::` or
  component left; `llms.txt` lists all 15 in sidebar order;
  `llms-full.txt` holds the home page and every docs page. `check-docs`
  reads 8 commands, 35 flags and 13 MCP tools from the source. On scratch
  copies it failed, as it should, on `sbx-tools run omp --turbo`,
  `sbx-tools teleport`, `sbx-tools op-mcp remove`, `op_read_secret`,
  `brew install someone/tap/sbx-tools`, a made-up `--fake-flag` row in the
  CLI reference, the CLI reference without `--rex`, a dark token changed
  from its `global.css` value, a token with no light value, and literal
  `#ff0000` and `oklch()` colours in `docs.css`.
  - Later change (after launch): "Copy as Markdown" and "Copy link for
    agents" under every docs page's title (D-W27), in `PageTitle.astro`
    with a `<copy-page>` element (inline, 0.6 KB gzip; first-load JS on
    `/docs/` is now about 4.0 KB, under the 25 KB budget) and styles in
    `docs.css`. `check-dist.mjs` gains two checks: both controls on all 15
    docs pages, pointing at the page's own twin, and no two code blocks on
    a page with the same name. The second found two pairs on main
    (`running-agents`: two blocks starting `sbx run omp`; `1password`: the
    same `op-mcp add` command three times), which fail axe
    `landmark-unique` when the blocks scroll. Code block names now take up
    to three commands, with output and aligned `# comments` left out, and
    the 1Password page's repeated blocks differ. Checked: `build:ci`
    passes; axe-core 4.14.1 on all 15 docs pages, dark and light, 1440 and 390 px,
    60 runs, 0 violations; Playwright clicks on `/docs/` and
    `/docs/guides/1password/` put exactly the twin's text and its absolute
    URL on the clipboard, the status clears after 2 s, a failing fetch
    shows the error with the link, and without JavaScript the two links
    show with the same box as the buttons; Lighthouse mobile on `/docs/`
    and `/docs/guides/1password/`: 100 in all four, CLS 0, TBT 0; Hallmark
    sloplint `--render --scope app` on both: 0 FAIL, one REFLEX (26b, no
    `:disabled` styling) waived, since these buttons are never disabled.
  - Later change (after launch): PR #12 failed in CI only, with
    `check-dist: docs/guides/running-agents/index.html: code blocks share
    a name: console code: sbx run omp`. `withastro/action` restored
    `website/node_modules/.astro` from `main`, and Astro's content layer
    reused the stored render of the unchanged `running-agents.md`, made
    with the old `blockName`. Astro documents that it reuses rendered
    Markdown "until `src/content.config.ts`, your Astro config, or your
    version of Astro changes", so an edit to a plugin module the config
    imports doesn't count. Reproduced locally: a build with `main`'s
    `code-copy.ts`, then a plain `astro build` of this branch on the same
    `node_modules/.astro`, kept both blocks named `sbx run omp` and failed
    `check-dist`; `astro build --force` named them apart and passed.
    `build:ci` now runs `astro build --force`, which clears only the
    content layer cache (Astro's CLI reference), not the image cache, so
    the action's cache stays useful; this beats `cache: false` on the
    action step. A full `build:ci` takes about 4 s here.
  - Later change (after launch): the two buttons are smaller, carry an
    icon after the label, and the second reads "Copy URL for Agents" (the
    user's wording and casing; its status is "URL copied."). 13 px text
    (`--sl-text-xs`), 32 px high (WCAG 2.5.8 asks for 24), 0.625rem
    padding. Icons are inline SVG, 14 px, `currentColor`, `aria-hidden`,
    square caps and mitre joins at 1.5 px on screen (`vector-effect:
    non-scaling-stroke`): a copy icon and a link icon, each turning into a
    `--success` check for 2 s after its copy. At 1440 px they sit side by
    side (179 and 205 px wide); at 390 px they stack, since together they
    need 392 px of the 358 px column, and only a narrower font width would
    fit them. `check-dist.mjs` now expects the label followed by the icon
    in both the button and the no-JS link. Checked: `build:ci` passes;
    axe-core 4.14.1 on `/docs/` and `/docs/guides/1password/`, dark and
    light, 1440 and 390 px, 8 runs, 0 violations; Playwright clicks copy
    exactly the twin and its URL, show the check, and clear after 2 s;
    without JavaScript the links have the same boxes as the buttons;
    Lighthouse mobile on `/docs/` 100 in all four, CLS 0; sloplint
    `--render --scope app` 0 FAIL, the same waived REFLEX 26b. The script
    is 0.7 KB gzip.
  - Later change (after launch): the docs footer gains a row of links
    for agents (D-W28): this page's twin, `llms.txt` and `llms-full.txt`,
    in `src/components/docs/Footer.astro` (Starlight's `Footer` wrapped,
    so the edit link and pagination stay) with styles in `docs.css`.
    Starlight's footer had no links of ours before. `check-dist.mjs`
    checks the row on all 15 docs pages and the two links on the landing
    footer, and that each target is in `dist/`; the link checker visits
    `/llms.txt` and `/llms-full.txt` (61 checked). Checked: `build:ci`
    passes; axe-core 4.14.1 on `/` and `/docs/install/`, dark and light,
    1440 and 390 px, 8 runs, 0 violations; without JavaScript the row
    shows its three links.
- [x] **6.5** Point the landing page at the docs: masthead "Docs" to
  `/docs/`, the footer's Docs column to docs pages, `agentDocs` to the
  skill and the raw README; README's Docs list links the site.
  Result: done; `AGENTS.md` and `docs/release-workflow.md` describe the
  docs, `check-docs` and the new `website.yml` paths.

Acceptance:

- [x] `pnpm install --frozen-lockfile && pnpm run build:ci` passes, and
  `pnpm peers check` reports no issues. (`astro check` 0 errors, 0
  warnings, 0 hints; `check-content`, `check-docs` and `check-dist` ok;
  `links: ok, 60 checked`.)
- [x] `/`, `/index.md`, `/llms.txt`, `/llms-full.txt` and `/404` work as
  before; the landing page's checks and budgets still pass (Lighthouse
  mobile on `/`: 100 in all four, CLS 0; axe 0 violations).
- [x] Every page in D-W19 builds, has a `.md` twin that starts with its H1
  and has no component syntax left, and carries the alternate link;
  `llms.txt` lists every twin, and `llms-full.txt` contains every docs
  page.
- [x] The sitemap lists `/`, `/docs/` and every docs page (16 URLs), and
  nothing else.
- [x] The docs check passes, and fails on scratch copies with a made-up
  flag, subcommand, tool name and colour (see 6.4).
- [x] `pnpm run links` passes over the docs (internal links, anchors and
  the twins).
- [x] Search finds "allow-root" (6 results, Delegation and MCP tools) and
  "op_describe_item" (4 results, 1Password and MCP tools) in `pnpm
  preview`.

### Phase 7: docs quality gates

- [x] **7.1** Hallmark sloplint on `website/src` (static gates) and
  `--render --scope app` on every docs page.
  Result: static gates clean (21 files). The render tier first flagged
  table-of-contents entries wrapping (49a; fixed with shorter headings and
  the 75% width), CLI table links wrapping at 320px (49b; fixed by keeping
  first-column links whole), four font weights (F19; now 400/500/600),
  heads nearer the text above than below (71; 2em above h2 and h3, and no
  empty title bar under them), a squeezed tool-name column (F17) and stub
  heading lines (F26; `text-wrap: balance`). Now clean on all 15 pages:
  0 FAIL, 0 REFLEX, 0 WARN, no waivers.
- [x] **7.2** axe (WCAG 2.2 A/AA plus best practice) on every docs page,
  `/` and `/404`, in the dark and the light theme, at 1440px and 390px.
  Result: first runs flagged the site title's link name, the search
  button's Ctrl K text, unnamed code-block regions, an empty table header
  and scrolling tables; all fixed. 68 runs, 0 violations.
- [x] **7.3** Lighthouse mobile on `/docs/` and the longest page
  (`/docs/guides/1password/`), and the D-W26 sizes.
  Result: both 100 in Performance, Accessibility, Best Practices and SEO;
  CLS 0, TBT 0 ms, LCP 0.9 s and 1.7 s; 98 and 101 KB transferred. First
  load of `/docs/`, gzip: JS 3.4 KB (Search 1.7, Expressive Code 1.2,
  mobile and desktop table of contents 0.6) plus the shared chunks they
  import, well under 25 KB; CSS 17.5 KB (Starlight and the theme 13.6,
  Expressive Code 3.9), under 30 KB, plus 1.0 KB print CSS. One font file.
- [x] **7.4** `scripts/test`.
  Result: "all checks passed": shellcheck, actionlint, shared copies, the
  CLI (Rust tests and the `tests/*.test.sh` suites, 0 failed) and
  `sbx kit validate` on the mise kit and both templates.

Acceptance:

- [x] sloplint: 0 FAIL; every REFLEX fixed (none waived).
- [x] axe: 0 violations in both themes.
- [x] Lighthouse and sizes within D-W26.
- [x] `scripts/test` passes.

### Phase 8: ship the docs

- [x] **8.1** Open a PR. `website.yml` runs, as `build`; the PR also
  touches `README.md`, so no other workflow starts unless `cli/` changed.
  Result: PR #7. Checks: `website.yml` `build` passed (24 s), `deploy`
  skipped, plus the WIP app. No other workflow ran.
- [x] **8.2** Merge. `deploy` publishes.
  Result: PR #7 merged and `deploy` succeeded. Live checks: `/`,
  `/index.md`, `/docs/`, `/docs.md` and `/docs/install.md` answer 200, the
  `.md` files as `text/markdown; charset=utf-8`. All 15 docs pages and
  their `.md` twins answer 200. `llms.txt` lists 15 docs twins and every
  sbxtools.dev link in it answers 200. `sitemap-0.xml` has 16 URLs (`/` and
  the docs). `/licenses/martian-mono-OFL.txt` answers 200. The landing
  page's Docs link points to `/docs/`. Search on the live site finds
  `op_describe_item` (MCP tools, 1Password for agents). Lighthouse 13,
  mobile, live `/docs/`: 100 in Performance, Accessibility, Best Practices
  and SEO, CLS 0, LCP 1.33 s.

Acceptance:

- `https://sbxtools.dev/` is unchanged apart from the Docs links, and
  `https://sbxtools.dev/index.md` still answers 200.
- `https://sbxtools.dev/docs/` and every page in D-W19 answer 200, in the
  dark and the light theme.
- `curl -sI https://sbxtools.dev/docs.md` and
  `https://sbxtools.dev/docs/install.md` answer 200 with `text/markdown`.
- `https://sbxtools.dev/llms.txt` lists the docs twins, and each link
  answers 200.
- `https://sbxtools.dev/sitemap-0.xml` lists the docs pages.
- `https://sbxtools.dev/licenses/martian-mono-OFL.txt` answers 200.
- Search works on the live site ("allow-root", "op_describe_item").
- Lighthouse on the live `/docs/` meets D-W26.
