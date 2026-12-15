# Releases and CI

Four workflows, all in `.github/workflows/`:

| Workflow | Runs on | Does |
| --- | --- | --- |
| [`ci.yml`](../.github/workflows/ci.yml) | pull requests that change `kits/`, `templates/` or `shared/` | checks, image builds, size budgets |
| [`release.yml`](../.github/workflows/release.yml) | push to `main` that changes `kits/` or `templates/` | releases each changed image with the next minor version |
| [`cli-release.yml`](../.github/workflows/cli-release.yml) | push to `main` that changes `cli/` | tests the CLI; releases it when `cli/Cargo.toml` has a new version |
| [`website.yml`](../.github/workflows/website.yml) | pull requests and pushes to `main` that change `website/`, `README.md`, `install.sh`, `sbxenv.yaml`, `cli/src/main.rs`, `run.rs`, `mcp.rs`, `init.rs`, `stage.rs` or `agents.rs` | builds and checks https://sbxtools.dev; deploys it to GitHub Pages from `main` |

Tags, GHCR pushes, the Homebrew tap and crates.io are written only by these
workflows.

## Images (`release.yml`)

A push to `main` releases every image whose folder changed in that push:
`kits/mise/` → `mise`, `templates/omp/` → `omp`, `templates/agy/` → `agy`.
A `shared/` change reaches the templates through `scripts/sync-shared`, so it
releases them too. The version is picked for you, always a **minor** bump
from the image's newest `X.Y.Z` tag: `1.0.0` for the first release, then
`1.1.0`, `1.2.0`, and so on. To release without a change (a newer base image,
say), run it by hand; it bumps the same way:

```console
$ gh workflow run release.yml -f image=omp     # or mise, agy, all
```

### What gets published

For `omp` released as `1.2.0`:

| Thing | Value |
| --- | --- |
| Image tags | `ghcr.io/ricardodantas/sbx-tools/omp:1.2.0`, `:1.2`, `:1`, `:latest` |
| Git tag | `omp-v1.2.0` |
| GitHub release | "omp 1.2.0" |
| Attestation | build provenance, pushed to the registry |

Each image is versioned on its own, so tags carry the image name. Releases
are created with `--latest=false`, since GitHub's single "Latest release"
would point at whichever image was released last. CLI releases are created
with `--latest`: mise asks for GitHub's latest release first, and when that
was an image release (no assets) it fell back to a stale version list.

### Guards

- Runs only on `main`, one run at a time (`concurrency`, no cancelling), so
  two runs never pick the same version.
- Fails if the tag already exists.
- Fails if the image is over its size budget (see
  [image-size.md](image-size.md)). The image is pushed by digest only and
  tagged after the check passes, so an oversized build is never tagged.

### Release notes

Written by the workflow: the image reference, digest and `sbx run` command,
the compressed size per platform, and the commits since the image's previous
tag that touched its folder or `shared/`.

Build args use the descriptor's arg names (`version`); the Dockerfile
`buildArg` name (`KIT_VERSION`) is ignored. `scripts/image-size` reads the
image index with `docker buildx imagetools inspect --raw`, adds up the
compressed layers per platform and fails when over budget.

### After the first publish of each image

1. On GitHub, open the package (Profile, then Packages, then `sbx/<image>`)
   and set its visibility to **Public**. GHCR creates new packages as
   private, even for a public repo.
2. Link it to the repo if it isn't already (the
   `org.opencontainers.image.source` label normally does it).
3. On a clean machine, allow the registry and run it:

   ```console
   $ sbx settings set kit.allowedSources '["docker.io/","dhi.io/","ghcr.io/ricardodantas/sbx-tools/"]'
   $ sbx run ghcr.io/ricardodantas/sbx-tools/<image>:<version>
   ```

   `kit.allowedSources` replaces the whole list, so keep `docker.io/` in it.

## The CLI (`cli-release.yml`)

Every push to `main` that changes `cli/` (or the CLI's shell tests, or
`scripts/brew-formula`) runs fmt, clippy, the Rust tests, the CLI shell
tests and `cargo publish --dry-run`. The **version comes from
`cli/Cargo.toml`**: when no `cli-v<version>` tag exists yet, the run releases
it. To ship a change, bump the version in the same commit; without a bump
the run only tests. A version lower than the newest `cli-v*` tag fails the
run instead of releasing.

A release:

1. Builds `sbx-tools` for macOS (arm64, x86_64) and Linux (musl, arm64 and
   x86_64), with the binary at the root of each
   `sbx-tools-<version>-<target>.tar.gz`.
2. Creates the GitHub release `cli-v<version>` with the archives,
   `SHA256SUMS.txt` and build attestations.
3. Writes `Formula/sbx-tools.rb` in
   [`ricardodantas/homebrew-tap`](https://github.com/ricardodantas/homebrew-tap)
   from `scripts/brew-formula`.
4. Publishes the crate `sbx-tools` to crates.io (skipped when that version is
   already there). crates.io refuses a crate's new versions with 429
   ("published too many versions of this crate in the last 24 hours")
   after a few in a day, as it did for 1.15.0, 1.17.0 and 1.18.0 on
   2026-12-14. The other jobs still release; re-run this one a day later.

Steps 3 and 4 need two repo secrets. Each job fails with a message when its
secret is missing; add it and re-run the failed jobs.

| Secret | What |
| --- | --- |
| `HOMEBREW_TAP_TOKEN` | fine-grained token, contents read and write on the tap |
| `CARGO_REGISTRY_TOKEN` | crates.io token with `publish-new` and `publish-update` |

Nothing needs publishing for mise. Its github backend installs from the
GitHub release and checks the checksum and attestation:
`mise use -g 'github:ricardodantas/sbx-tools[version_prefix=cli-v]'`
(`version_prefix` makes it read only `cli-v*` tags, not the image tags). With
the crate on crates.io, `mise use -g cargo:sbx-tools` works too; with
`cargo-binstall` installed it downloads the same release binary, through
`[package.metadata.binstall]` in `cli/Cargo.toml`. A short name
(`mise use sbx-tools`) would need an entry in mise's registry.

`install.sh` on `main` is the curl installer: it reads the newest `cli-v*`
release from the GitHub API, so a new CLI release reaches it with no other
step. It and mise (`--postinstall`) run `sbx-tools setup`; the formula's
caveats tell Homebrew users to run it.

A new CLI release reaches mise users later. mise hides releases younger than
`minimum_release_age` (24 hours by default) when it resolves `latest`, and
reads version lists from its mirror (`mise-versions.jdx.dev`), which lagged
`cli-v1.3.0` by more than 25 minutes, and caches them locally.
The README's mise command keeps that hold, so mise installs the newest
release older than a day. Every release from 1.3.0 on has `setup`, so its
`--postinstall 'sbx-tools setup'` works once 1.3.0 is a day old.
With the mirror off (`MISE_USE_VERSIONS_HOST=0`), `mise latest
'github:ricardodantas/sbx-tools[version_prefix=cli-v]'` asks GitHub for its
"Latest release", which is why CLI releases are created with `--latest`
(an image release there sent mise back to a stale list). `mise ls-remote`
still showed only 1.0.0 to 1.2.0 for this spec in December 2026, so don't
trust it. `MISE_USE_VERSIONS_HOST=0 mise install
'github:…[version_prefix=cli-v]@X.Y.Z'` installs a release the mirror still
answers 404 for (1.18.0, minutes after its release).

## CI (`ci.yml`)

Runs on pull requests that change a kit, a template or `shared/`:

- `scripts/test --no-sbx`: shellcheck, actionlint, the shared-copy check, the
  CLI checks and the shell tests. `sbx kit validate` needs a logged-in `sbx`,
  so it stays a local step (`scripts/test` without the flag).
- Builds each image for both platforms into a throwaway local registry, which
  also makes the kit frontend check each descriptor, then runs the size
  check.

## Website (`website.yml`)

Builds the site in `website/` and publishes it to GitHub Pages at
https://sbxtools.dev. Design and decisions:
[website-plan.md](website-plan.md) (D-W12, D-W13; the docs at `/docs/`,
D-W18 to D-W26).

- **Triggers.** Pull requests and pushes to `main` whose paths include
  `website/**`, `.github/workflows/website.yml`, `README.md`, `install.sh`,
  `sbxenv.yaml`, `cli/src/main.rs`, `cli/src/run.rs`, `cli/src/mcp.rs`,
  `cli/src/init.rs`, `cli/src/stage.rs` or `cli/src/agents.rs`, plus
  `workflow_dispatch`. A change only under
  `website/` starts no other workflow. `install.sh` and the `cli/src/`
  files also start `cli-release.yml`, so the CLI is tested and the pages
  re-checked (the docs name its commands, flags, MCP tools and agents).
  The paths on the supported-agents page are checked by a Rust test in
  `cli/src/agents.rs`, which only `cargo test` (`scripts/test`,
  `cli-release.yml`) runs: after editing that page alone, run
  `scripts/test --no-sbx`.
- **`build`** runs on every trigger: `withastro/action` in `website/` with
  `pnpm run build:ci`. That runs `astro check`, the content check, the
  docs check (`check-docs.mjs`: commands, flags and MCP tools against the
  CLI source, design-system colours), the build (`astro build --force`; see
  below), `check-dist` (Markdown twins, `llms.txt` links, sitemap,
  `robots.txt`, font preload, no host paths) and the link check, then
  uploads `website/dist/` as the Pages artifact.
  `withastro/action` caches `website/node_modules/.astro` between runs,
  and Astro's content layer reuses the stored HTML of every Markdown page
  that didn't change until `src/content.config.ts`, the Astro config file
  or Astro's version changes. A change to a plugin the config imports
  (`src/lib/code-copy.ts`, `code-theme.ts`) changes none of those, so
  unchanged pages would ship rendered by the old plugin. `--force` clears
  the content layer cache before the build; the image cache in the same
  folder stays.
- **`deploy`** runs only on a push or `workflow_dispatch` on `main`, after
  `build`, in the `github-pages` environment, with `actions/deploy-pages`.
  Deploys queue; pull request builds cancel older ones.
- **Content check.** `website/scripts/check-content.mjs` fails the build
  when a command, tool name or the `sbxenv.yaml` sample in
  `website/src/data/site.ts` no longer matches `README.md`, `install.sh`,
  `sbxenv.yaml` or `cli/src/mcp.rs`. Change the page and its source in one
  PR.
- **Pages settings** (already in place, set by hand): source GitHub
  Actions, custom domain `sbxtools.dev` with HTTPS enforced, certificate
  for `sbxtools.dev` and `www.sbxtools.dev`. `www` and `http://` redirect
  to `https://sbxtools.dev/`. The Cloudflare DNS records stay DNS-only so
  GitHub can renew the certificate. To check a deploy, read the
  deployment's status:
  `gh api 'repos/ricardodantas/sbx-tools/deployments?environment=github-pages&per_page=1'`,
  then its `statuses`. The Pages API's `status` is `null` for Actions
  deploys.

## Dependency updates (`dependabot.yml`)

[`.github/dependabot.yml`](../.github/dependabot.yml) opens one grouped PR
a week (Monday morning, Europe/Rome) per ecosystem: GitHub Actions, the
CLI's Cargo dependencies (`cli/`) and the website's (`website/`). Security
updates still come as soon as an alert opens.

- A Cargo update changes `cli/Cargo.lock`, so merging it runs
  `cli-release.yml`'s tests. It releases nothing without a version bump.
- A website update runs `website.yml`, which redeploys the site.
- The kit and template Dockerfiles are left out: the base image is pinned by
  digest and the agents are checksummed binaries, so bump them by hand
  against [image-size.md](image-size.md).
