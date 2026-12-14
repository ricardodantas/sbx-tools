# Release workflow

Images are published by hand. One workflow, `.github/workflows/release.yml`,
is started from the Actions tab (or `gh workflow run`). You pick the image
and type the version. It builds the kit for `linux/amd64` and `linux/arm64`,
pushes it to GHCR, attests it, then creates a git tag and a GitHub release.

```console
$ gh workflow run release.yml -f image=omp -f version=1.2.0
```

## Inputs

| Input | Type | Notes |
| --- | --- | --- |
| `image` | choice: `mise`, `omp`, `agy`, `cli` | Which image to build, or `cli` for the sbx-kits CLI. |
| `version` | string | SemVer without a leading `v`: `1.2.0`, or `1.3.0-rc.1` for a pre-release. |
| `latest` | boolean, default `true` | Also move the `latest` tag. Ignored for pre-releases. |

## What gets published

For `image=omp`, `version=1.2.0`:

| Thing | Value |
| --- | --- |
| Image tags | `ghcr.io/ricardodantas/sbx/omp:1.2.0`, `:1.2`, `:1`, `:latest` |
| Git tag | `omp-v1.2.0` |
| GitHub release | "omp 1.2.0", marked pre-release when the version has a `-` |
| Attestation | build provenance, pushed to the registry |

A pre-release (`1.3.0-rc.1`) only gets its exact tag. `docker/metadata-action`
does this on its own: for a pre-release, `{{major}}.{{minor}}` patterns fall
back to the full version.

Each image is versioned on its own, so tags are prefixed with the image name.
GitHub's "Latest release" badge would point at whichever image was released
last, so releases are created with `--latest=false`, and the README links to
each image's newest release by tag prefix instead.

## Guards

- Runs only on `main`.
- Fails if the version isn't valid SemVer.
- Fails if the git tag already exists, so a version can't be published twice.
- Fails if the image is over its size budget (see
  [image-size.md](image-size.md)). The image is pushed by digest only, and
  gets its tags after this check passes, so an oversized build is never
  tagged.
- One release per image at a time (`concurrency` keyed on the image, no
  cancelling).

## Release notes

Written by the workflow, not by GitHub's auto-generator. Auto-generated notes
cover every merged PR in the repo, while this repo holds three images:

- The image reference and digest, and the `sbx run` command.
- The compressed size of each platform.
- The pinned agent and tool versions (from the descriptor args).
- Commits since the previous tag of the **same** image that touched its
  folder or `shared/`:
  `git log --format='- %s (%h)' <prev-tag>..HEAD -- <dir> shared/`.

## The workflow

[`.github/workflows/release.yml`](../.github/workflows/release.yml). Actions
are pinned to commit SHAs. Build args use the descriptor's arg names
(`version`); the Dockerfile `buildArg` name (`KIT_VERSION`) is ignored.
`scripts/image-size` reads the image index with
`docker buildx imagetools inspect --raw`, adds up the compressed layer sizes
for each platform, prints a Markdown table and exits non-zero when over
budget.

## The CLI (`image=cli`)

Bump `version` in `cli/Cargo.toml` first; the workflow checks that it matches.
It builds `sbx-kits` for macOS (arm64, x86_64) and Linux (musl, arm64 and
x86_64), attests the archives, and creates the release `cli-v<version>` with
the archives and `SHA256SUMS.txt`. Then it writes `Formula/sbx-kits.rb` in
[`ricardodantas/homebrew-tap`](https://github.com/ricardodantas/homebrew-tap)
from `scripts/brew-formula`. That last job needs the repo secret
`HOMEBREW_TAP_TOKEN`, a fine-grained token with contents read and write on the
tap. Without it the job warns and the formula is left for you: download the
`formula` artifact, or run `scripts/brew-formula VERSION SHA256SUMS.txt`, and
commit it to the tap.

mise needs nothing published: `github:ricardodantas/sbx[version_prefix=cli-v]`
installs from the GitHub release, verifying the checksum and the attestation.
A short name (`mise use sbx-kits`) would need an entry in mise's registry.

## After the first publish of each image

1. On GitHub, open the package (Profile, then Packages, then `sbx/<image>`),
   and set its visibility to **Public**. GHCR creates new packages as private,
   even when the repo is public.
2. Link the package to the repo, if it isn't already (the
   `org.opencontainers.image.source` label from `docker/metadata-action`
   normally does it).
3. On a clean machine, allow the registry and run the image:

   ```console
   $ sbx settings set kit.allowedSources '["docker.io/","dhi.io/","ghcr.io/ricardodantas/sbx/"]'
   $ sbx run ghcr.io/ricardodantas/sbx/<image>:<version>
   ```

   `kit.allowedSources` replaces the whole list, so keep `docker.io/` in it.

## CI (`ci.yml`)

Runs on every pull request and push to `main`:

- `scripts/test --no-sbx`: shellcheck, actionlint, the shared-copy check and
  the unit tests. `sbx kit validate` needs a logged-in `sbx`, so it stays a
  local step (`scripts/test` without the flag).
- Builds each image for both platforms into a throwaway local registry, which
  also makes the kit frontend check each descriptor, then runs the size
  check.
