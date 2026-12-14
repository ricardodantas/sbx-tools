# Releases and CI

Three workflows, all in `.github/workflows/`:

| Workflow | Runs on | Does |
| --- | --- | --- |
| [`ci.yml`](../.github/workflows/ci.yml) | pull requests that change `kits/`, `templates/` or `shared/` | checks, image builds, size budgets |
| [`release.yml`](../.github/workflows/release.yml) | push to `main` that changes `kits/` or `templates/` | releases each changed image with the next minor version |
| [`cli-release.yml`](../.github/workflows/cli-release.yml) | push to `main` that changes `cli/` | tests the CLI; releases it when `cli/Cargo.toml` has a new version |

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
would point at whichever image was released last.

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
the run only tests.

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
   already there).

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
release older than a day; its postinstall runs `sbx-tools setup` only when
the installed version has it (1.3.0 and later), and a real setup failure
still fails the install.
`mise ls-remote --no-versions-host 'github:ricardodantas/sbx-tools[version_prefix=cli-v]'`
checks GitHub directly.

## CI (`ci.yml`)

Runs on pull requests that change a kit, a template or `shared/`:

- `scripts/test --no-sbx`: shellcheck, actionlint, the shared-copy check, the
  CLI checks and the shell tests. `sbx kit validate` needs a logged-in `sbx`,
  so it stays a local step (`scripts/test` without the flag).
- Builds each image for both platforms into a throwaway local registry, which
  also makes the kit frontend check each descriptor, then runs the size
  check.
