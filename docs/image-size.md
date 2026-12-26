# Image size

Every image in this repo has to be as small as possible. A sandbox pulls its
kits on create, so a smaller image means a faster first `sbx run` and less
disk used by the `sbx` image store. This page lists the rules, the budgets,
and how CI enforces them.

## Rules

1. **Overlays start `FROM scratch`.** A mixin's final stage copies only the
   files it adds (binaries, one config file, one script) out of a build
   stage. No package manager, shell or libc comes along. Docker's own
   mixins (`claude-mixin`, `dev-tools`) are built this way.
2. **One shared base for every template.** `omp`, `agy`, `claude-acp` and
   `codex-acp` build on the same base image at the same digest, so `sbx`
   stores and pulls its layers once.
   The base is the smallest one that meets the `sbx@1` floor (bash, an
   `agent` user with uid 1000, git, CA certificates). Choosing it is phase 0,
   step 1.
3. **Single binaries, downloaded directly.** `omp` and `agy` ship as
   one native binary each. Download the release asset for `TARGETARCH`,
   check it against the published checksum, and copy it in. No Node, npm,
   Homebrew or mise just to install an agent.
4. **No package manager in a final stage.** If a build stage needs `apt`, use
   `--no-install-recommends` and keep it in that stage. Never `apt-get
   upgrade` in a final stage; take a newer base digest instead.
5. **Clean up in the same `RUN` that makes the mess.** Downloads, archives,
   `/var/lib/apt/lists`, `~/.cache`, `~/.npm`, `__pycache__`, test folders
   and docs are deleted in the `RUN` that created them, or the build stage
   is simply not copied.
6. **Only bake what most sessions use.** Everything else installs on first
   use into a `host-mount@1` cache shared across sandboxes. It is downloaded
   once per machine, not once per sandbox and not into the image. See
   [kits/mise.md](kits/mise.md#baked-vs-on-demand).
7. **Lean toolchains.** When a language runtime is baked: Rust with the
   `minimal` rustup profile and no docs; Python without test suites or
   `idlelib`; Go without `pkg/tool` caches; Node without bundled docs or man
   pages.
8. **Strip what can be stripped.** Run `strip --strip-unneeded` on ELF
   binaries that are not already stripped and not self-extracting (skip Bun
   or Deno single-file binaries: stripping breaks them).
9. **zstd layers.** Push with
   `compression=zstd,compression-level=19,force-compression=true,oci-mediatypes=true`.
   zstd is smaller than gzip and faster to unpack. Phase 0 checks that `sbx`
   pulls zstd layers; if not, use gzip at level 9.
10. **Few, ordered layers.** Put things that rarely change (base, mise
    binary) before things that change often (agent version pins), so a
    version bump only replaces the small top layer for anyone who already
    pulled.
11. **No duplicate copies.** One copy of each agent binary per image. If an
    npm SDK is ever added, use `--omit=optional`: some ship a second native
    binary.
12. **Pin by digest.** Base images are pinned as `name@sha256:...` so a size
    change is always a reviewed change.

## Budgets

Compressed (zstd), per platform, measured in December 2026. A budget sits
roughly 10 to 20% above the larger of the two platforms; `scripts/image-size`
holds the same numbers.

| Image | Measured (amd64 / arm64) | Budget | Where the size goes |
| --- | --- | --- | --- |
| `sbx-tools/mise` (overlay only) | 267 / 260 MB | 350 MB | mise and the baked runtimes |
| `sbx-tools/rex` (overlay only) | 8 / 8 KB | 1 MB | three small files and a licence; the Rex binary (48 MB) is downloaded by each sandbox, never shipped. 1 MB is the smallest budget the script can express |
| `sbx-tools/agy` (base + overlay) | 154 / 145 MB | 250 MB | base plus the `agy` binary |
| `sbx-tools/omp` (base + overlay) | 290 / 278 MB | 320 MB | base plus `omp` and `agy` (Claude Code was dropped: about 150 MB) |
| `sbx-tools/claude-acp` (base + overlay) | 225 / 225 MB | 270 MB | base plus the claude-agent-acp release archive: the adapter and the Claude Code it runs, both Bun single-file builds (not stripped) |
| `sbx-tools/codex-acp` (base + overlay) | 249 / 249 MB | 300 MB | base plus the codex package (codex, its exec server and `rg`) and the codex-acp adapter compiled with `bun build --compile` (not stripped) |

The shared base counts toward both templates in the table, but on a machine
that has both it is stored once.

## How CI enforces it

- `ci.yml` builds every changed image on pull requests (no push), then
  prints the compressed size of each platform with
  `docker buildx imagetools inspect --raw`, adding up the layer sizes in the
  manifest.
- A size over budget fails the job. Raise the budget in the same PR, with
  the reason in the PR description.
- `release.yml` writes each platform's compressed size into the GitHub
  release notes, so growth is visible from one release to the next.
- For a regression, run [`dive`](https://github.com/wagoodman/dive) on the
  image locally to find the layer and files that grew.
