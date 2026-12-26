# Plan: sbx-tools, sbx kits for sandboxing AI agents

Status: **in progress**. Written 2026-12-14 against `sbx` v0.56.0
and the v3 kit spec (`# syntax=docker/sandbox-kit:3`).

This repo will publish three [Docker Sandboxes](https://docs.docker.com/ai/sandboxes/)
(`sbx`) artifacts to GitHub Container Registry:

| Name | sbx kind | What it gives you | Published as |
| --- | --- | --- | --- |
| `mise` | mixin (a "kit") | mise plus a baked toolchain. On start it puts a `.mise.toml` in the project and installs what the project asks for. | `ghcr.io/ricardodantas/sbx-tools/mise` |
| `omp` | workload (a "template") | Oh My Pi as the agent, with `agy` beside it. Your host omp and agy config is synced in; a Claude subscription comes from `sbx`'s credential proxy. | `ghcr.io/ricardodantas/sbx-tools/omp` |
| `agy` | workload (a "template") | The Antigravity CLI as the agent, with the same config sync. | `ghcr.io/ricardodantas/sbx-tools/agy` |

It also ships `sbx-tools`, a host CLI that stages your config and starts the
templates, and generates `sbxenv.yaml` files (D9, D10).

Typical use, once published:

```console
$ eval "$(sbx-tools shell-init)"   # once, in your shell rc
$ sbx run omp                     # syncs your config, then runs the omp template here
$ sbx run agy
$ sbx-tools init                   # pick agent and kits, write sbxenv.yaml; then: sbx env run
$ sbx run claude --kit ghcr.io/ricardodantas/sbx-tools/mise:1
```

## Words used in these docs

`sbx` only has **kits**. A kit is one OCI image that carries a YAML descriptor
(`kind: workload` or `kind: mixin`) and file layers.

- **Template** here means a **workload kit**. A sandbox has exactly one
  workload, and the workload decides which agent starts. `omp` and `agy` are
  templates.
- **Kit** here means a **mixin kit**: an overlay added on top of any workload
  with `--kit`. `mise` is a kit.

This is not the same thing as `sbx template save` (a snapshot of a running
sandbox) or `sbx run --template IMAGE` (swapping the image of a built-in
agent). This repo uses neither.

## Goals

1. **One command per agent.** No re-entering MCP servers, skills, settings or
   models inside each new sandbox.
2. **Small images.** Every image is as small as it can be, measured in CI and
   failing the build when it grows past its budget. See
   [image-size.md](image-size.md).
3. **Safe by default.** Host config goes in read-only and filtered. Secrets do
   not cross into the sandbox unless you ask. The sandbox never writes back to
   your host config.
4. **Composable.** `mise` works with these templates and with Docker's
   built-in agents (`sbx run claude --kit .../sbx-tools/mise:1`).
5. **Released automatically.** A push to `main` that changes a kit or
   template publishes it to GHCR with the next minor version and a GitHub
   release; the CLI ships from its `Cargo.toml` version. See
   [release-workflow.md](release-workflow.md).
6. **Public repo.** No secrets, personal paths or account details in the
   repo. All personal config stays on the host and is read at run time.

## Non-goals

- Cloud sandboxes (`sbx --cloud`). Host config sync needs host mounts, which
  are local-only. The kits should still run in the cloud without the sync.
- Docker Engine inside the sandbox. The templates build on the non-Docker
  base, because it is smaller.
- Two-way config sync. Edits made inside a sandbox stay there.

## Repo layout

```text
kits/
  mise/
    mise.yaml               descriptor (kind: mixin)
    mise.dockerfile         multi-stage build, final stage FROM scratch
    mise.toml               baked tool list (moved from the old sandbox-dev repo)
    project.mise.toml       default written into projects that have none
  rex/
    rex.yaml                descriptor (kind: mixin); pins the Rex build
    rex.dockerfile          FROM scratch: two scripts, a policy, a licence
templates/
  omp/
    omp.yaml                descriptor (kind: workload)
    omp.dockerfile
  agy/
    agy.yaml
    agy.dockerfile
  claude-acp/               Claude Code + claude-agent-acp (delegation plan DL19)
  codex-acp/                Codex + codex-acp, the adapter built from source
shared/
  base.dockerfile           base fragment every template builds on
  bin/                      sbx-launch, sbx-agent, sbx-config-sync (in-sandbox scripts)
  policy/                   network-policy snippets kept in one place
cli/                        sbx-tools in Rust: run, stage, init, mcp, shell-init
scripts/
  image-size                sums compressed layer sizes, enforces the budgets
  sync-shared               copies shared/ into each template
  acp-watch                 one PR per upstream release of the ACP templates' pins
  test, brew-formula
tests/                      shell test suites
.github/workflows/
  release.yml               push to main: release changed images (minor bump)
  cli-release.yml           push to main: test the CLI, release a new version
  ci.yml                    every PR: checks, builds, sizes, smoke test; ci-ok
  acp-watch.yml             hourly: bump PRs for claude-acp and codex-acp
docs/                       this plan and its design docs
```

Each kit directory is a companion pair (`<stem>.yaml` + `<stem>.dockerfile`)
with matching stems, as the spec requires. The descriptor's first line,
`# syntax=docker/sandbox-kit:3`, selects the kit build frontend. It is not a
comment.

## Design documents

- [image-size.md](image-size.md): the size rules every image follows, the
  budgets, and how CI enforces them.
- [config-sync.md](config-sync.md): how host config for omp, Claude and agy
  reaches the sandbox, what is left out, and how credentials work.
- [kits/mise.md](kits/mise.md): the mise kit.
- [kits/rex.md](kits/rex.md): the rex kit (D14).
- [templates/omp.md](templates/omp.md): the omp template.
- [templates/agy.md](templates/agy.md): the agy template.
- [release-workflow.md](release-workflow.md): the manual publish and release
  workflow.
- [references.md](references.md): the sources these docs rely on.
- [secrets.md](secrets.md): API keys for agents as sbx custom secrets (D13,
  phase 16).
- [delegation-plan.md](delegation-plan.md): delegation with no setup,
  delegated agents driven over ACP, and answers in chats the user has open
  (proposed; extends D11).
- [macos-vm-plan.md](macos-vm-plan.md): macOS VMs with Tart (`sbx run
  macos`), outside sbx, with sbx-tools' security model carried over
  (proposed).
- [rex-kit-plan.md](rex-kit-plan.md): the `rex` kit, and `--rex` dropped from
  the CLI (D14, phase 30).

## Decisions to confirm

Each one has a recommendation. They are cheap to change before phase 1 and
expensive after.

| # | Question | Recommendation |
| --- | --- | --- |
| D1 | Repo and image names | Repo `ricardodantas/sbx`; images `ghcr.io/ricardodantas/sbx-tools/{mise,omp,agy}`. Changed from `sbx-{mise,omp,agy}`: sbx names a kit by the last part of its image name, so these give the handles `omp`, `agy` and `mise` (`agent: omp` in `sbxenv.yaml`, `--kit-arg mise.writeProjectConfig=false`). |
| D2 | What "installs the .mise.toml on a project folder" means | Both: if the project has no mise config, write `project.mise.toml` as `.mise.toml`; then `mise trust` and `mise install` whatever the project config asks for. A kit arg turns the write off. |
| D3 | Which tools are baked into `mise` | A small baked set. Everything else in today's list installs on first use into a cache shared across sandboxes. See [kits/mise.md](kits/mise.md#baked-vs-on-demand). |
| D4 | Does the `agy` template also carry `claude`? | No. Keep it lean. Add `claude` later as a mixin if it turns out to be needed. |
| D5 | Config sync: live mount or copy-in | Copy-in from a read-only, host-filtered staging folder (see [config-sync.md](config-sync.md)). |
| D6 | Credentials | Proxy-managed `credential@1` where the agent supports it. Otherwise log in once inside the sandbox, kept in a kit-managed auth folder. Copying host tokens in is opt-in (`--with-credentials`). |
| D7 | Pin agent versions or track latest | Pin in descriptor args (`version:`) so each release is reproducible; bump by PR. |
| D8 | GHCR package visibility | Public. GHCR creates new packages as private, so flip each one to public once after its first publish. |
| D9 | `sbx run omp` / `sbx run agy` (asked for during phase 2) | `sbx` can't do this itself: `kit.shortcuts.*` only exists for its built-in agent names (`sbx settings set kit.shortcuts.omp …` fails with "setting not defined"), and a bare `omp` is read as a sandbox name. So `sbx-tools shell-init` prints a shell function `sbx` that sends `sbx run omp|agy …` to `sbx-tools run` and everything else to the real `sbx`, unchanged. Opt-in, one line in the shell rc. |
| D10 | Host CLI language (asked for during phase 2) | Rust, as one `sbx-tools` binary: `run` (stage config, create, attach), `stage`, `shell-init`, and `init`, which writes an `sbxenv.yaml` interactively (pick agent and kits) or from flags. A POSIX sh `sbx-tools` script was the prototype and the behaviour spec; its tests were ported, and it was deleted in 5.3 once the Rust CLI passed them. The generated `sbxenv.yaml` uses `lifecycle.initialize` (a host command) to run `sbx-tools stage`, so `sbx env run` also gets the config sync. |
| D11 | Agents in one sandbox driving agents in another (asked for during phase 4, via Rex) | Phases 6, 10 and 11 (Phase 10: the task can go to any agent sbx runs, not only omp and agy; Phase 11: into a sandbox the user already has, opt-in with `--allow-sandbox`). Use sbx's MCP gateway: every sandbox gets `MCP_GATEWAY_URL` (no setup; checked in a probe sandbox), and a server registered with `sbx mcp add --command` runs on the **host**. A small host-side MCP server with narrow tools (start a sandboxed agent, send it a prompt, read its result) can open a Rex pane on the host so you can watch (that pane was removed in CLI 1.34.0, phase 30). Rejected: baking Rex into the templates or giving a sandbox the Rex socket (Rex runs any command on the host, so the sandbox is gone), and a Rex server per sandbox (sandboxes can't reach each other without publishing host ports, and any one could then type into another). |
| D12 | CLI name (asked for after the first CLI release) | `sbx-tools`, renamed from `sbx-kits`: the binary, the crate, the Homebrew formula, the MCP server name and the cache folder (`~/.cache/sbx-tools`). The repo followed (`ricardodantas/sbx-tools`; GitHub redirects the old URL). The images moved too, to `ghcr.io/ricardodantas/sbx-tools/<image>` from 1.3.0 (GHCR can't rename a package, so 1.0.0 to 1.2.0 were published under `ghcr.io/ricardodantas/sbx/<image>`; those packages were deleted on 2026-12-14). `kit.allowedSources` needs the new prefix. CLI 1.0.0, released mid-rename, points at the deleted image names; use 1.1.0 or later. |
| D13 | Agents using secrets (asked for after phase 9; changed in CLI 1.17.0 and again in 1.21.0) | **sbx custom secrets, no `op` in the sandbox.** The user stores each API key on the host with `sbx secret set-custom --host HOST --env VAR --ref op://...` (or `--value-stdin`, `--command`); the sandbox only sees an `sbx-cs-…` placeholder and sbx's proxy swaps the real value into the request headers to that host. sbx-tools passes nothing for it and works the same for every agent. Only HTTP headers are covered: database passwords over TCP, SSH keys and files stay with the user, on the host. From CLI 1.17.0 to 1.20.0 sbx-tools passed a 1Password service account token in (`-e OP_SERVICE_ACCOUNT_TOKEN`) and the mise kit installed `op`; dropped in 1.21.0 because `op` decrypts locally, so the agent could read the token and every secret it reached (phase 16). Rejected: 1Password Connect (keeps the token on the host, but two more containers to run), varlock's broker (the same as custom secrets with more setup). Before 1.17.0 it was a host-side MCP server, `sbx-tools op-mcp`, that never returned a value (removed in 1.17.0, its leftovers in 1.18.0). `--no-op-token` is still accepted, ignored, with a note. Guide: [secrets.md](secrets.md). |
| D14 | Opening a sandbox in Rex (asked for in December 2026) | **A `rex` mixin, `kits/rex/`, opt-in.** The sandbox runs the Rex server and the user's Rex app connects over `sbx setup ssh`. The Rex binary is commercial, so each sandbox downloads a pinned build and checks its SHA-256; the image never holds it. It is never a default: it keeps the sandbox running, and it puts the Rex app on the Mac behind a server the agent controls (phase 30, gate accepted by the owner on 2026-12-26). Adapted from `dirien/rex-sandbox-kit` (MIT). The CLI's `--rex`, which did something else (delegated runs in Rex panes on the host), was dropped in CLI 1.34.0: accepted and ignored. Design: [kits/rex.md](kits/rex.md). |

## Phases

Work top to bottom. Tick a box only when its check has passed, and write what
was learned next to it. `scripts/test` is the test suite the last phase must
leave green.

### Phase 0: prove the risky parts

- [x] **0.0 Decisions.** D1 to D8 adopted as recommended (the plan was approved
  to run end to end).
- [x] **0.1 Base image.** The smallest base that meets the `sbx@1` floor (bash,
  `agent` user uid 1000, git, CA certs) is chosen, pinned by digest and
  measured.
  *Result:* `dhi.io` images need a Docker login (anonymous pulls get 401), and
  Docker's `docker/sandbox-templates:shell` is about 600 MB compressed. Our own
  base on `debian:trixie-slim` (pinned by digest) with `bash`,
  `ca-certificates`, `curl`, `git` and `sudo`, an `agent` user (uid 1000,
  passwordless sudo) and `/etc/sandbox-persistent.sh` as `BASH_ENV` is about
  49 MB with zstd. In a sandbox it reached GitHub through the sbx proxy, with
  the proxy CA trusted.
- [x] **0.2 Scratch mixin.** A `FROM scratch` overlay mixin composes with one
  of our workloads and with the built-in `claude`.
  *Result:* sbx assembled the workload and the mixin into one image, the
  mixin's binary was on `PATH`, and its `startup` hook ran
  (`/var/log/sbx-kit-startup.log`). The built-in `claude` uses the same
  composition path; it is checked again in 1.5.
- [x] **0.3 Fixed-target mount.** `sbx run <kit> . <host-dir>:/run/host-config:ro`
  works, and the agent's process can read the target.
  *Result:* readable by `agent`, writes fail with "Read-only file system".
  Note: the primary workspace is mounted at its **host path**, not at the
  image `WORKDIR`; `WORKSPACE_DIR` holds that path.
- [x] **0.4 `host-mount@1`.** A declared host mount is shared across sandboxes
  of the same kit and survives `sbx rm`.
  *Result:* a file written in one sandbox was read in a second, and in a third
  created after both were removed. sbx keeps it under
  `~/Library/Application Support/com.docker.sandboxes/sandboxes/kit-host-mounts/`,
  keyed by kit source, so a local directory and the published image get
  separate folders.
- [x] **0.5 Token persistence.** A way to keep agent sign-ins in the auth
  folder that works whether or not the agent replaces its token file on
  refresh.
  *Result:* symlinks are ruled out, since a token refresh written as "temp
  file, then rename" replaces the symlink with a plain file. `sbx-launch`
  instead copies tokens from the auth folder into place before the agent
  starts, runs the agent as a child (not `exec`), copies them back every 30
  seconds while it runs, and once more when it exits. Covered by the
  `sbx-launch` tests (2.3).
- [x] **0.6 Layer compression.** zstd or gzip chosen, based on whether `sbx`
  pulls a zstd kit.
  *Result:* zstd. The kit frontend's output pushes with
  `compression=zstd,force-compression=true`, and the `sbx` binary handles
  the `application/vnd.oci.image.layer.v1.tar+zstd` media type. A pull over
  plain HTTP from a local registry was refused ("server gave HTTP response to
  HTTPS client"), so the end-to-end pull is confirmed against GHCR in 4.4;
  if it fails there, the workflow switches to gzip.
- [x] **0.7 Non-Docker-Hub registries.** `sbx run` pulls a kit from a registry
  added to `kit.allowedSources`.
  *Result:* with `localhost:5077/` in `kit.allowedSources`, sbx accepted the
  reference and went to fetch it. It only talks HTTPS, which GHCR is.
  Without the entry, remote kits are refused. The default list on this
  machine was `["docker.io/","dhi.io/"]`.
- [x] **0.8 Validation in CI.** Known whether `sbx kit validate` can run on a
  GitHub-hosted Linux runner.
  *Result:* no. `sbx kit validate` on a directory builds the kit inside the
  `sbx-kit-builder` sandbox, which needs `sbx login` and a VM. CI builds with
  buildx instead: the kit frontend decodes the descriptor strictly (an
  unknown key fails the build with `field bogusKey not found in type
  spec.Descriptor`). `sbx kit validate` stays a local step in `scripts/test`,
  skipped when `sbx` isn't installed.

### Phase 1: `mise` kit

- [x] **1.1** `kits/mise/mise.toml` split into the baked set; on-demand tools
  moved to `kits/mise/extras.mise.toml`; `project.mise.toml` written.
  *Result:* 11 baked tools pinned; 18 on-demand tools declared as mise
  [lazy tools](https://mise.jdx.dev/dev-tools/shims.html#lazy-tools), which
  install the first time one of their commands runs.
- [x] **1.2** `kits/mise/mise.dockerfile` and `mise.yaml` written; `sbx kit
  validate` passes.
  *Result:* two findings. `version: "${{ kit.args.version }}"` only expands
  when the arg has a `buildArg` (otherwise the build fails with "build-phase
  expansion did not run"). And node needs `libatomic.so.1`: the kit ships a
  copy that its install hook puts in `/usr/local/lib` only when the workload
  lacks it.
- [x] **1.3** `mise-project-setup` written, with tests: writes `.mise.toml` only
  when there is no mise config, respects `writeProjectConfig=false`, runs
  trust and install. (`tests/mise-project-setup.test.sh`, 8 tests.)
- [x] **1.4** The kit builds for amd64 and arm64 and is under its size budget.
  *Result:* 267 MB (amd64) and 260 MB (arm64) compressed, budget 350 MB.
- [x] **1.5** In a sandbox (`sbx run claude --kit ./kits/mise`): a project
  without mise config gets `.mise.toml` and `node`/`python` work.
  *Result:* on Docker's built-in Claude, `.mise.toml` was written and every
  baked tool ran from the system shims. A project with its own `mise.toml`
  was left untouched and its extra tool installed. A lazy tool installed in
  one sandbox was already there in the next (shared host mount).

### Phase 2: config sync and the `omp` template

- [x] **2.1** `shared/policy/` host lists and the shared base Dockerfile
  fragment written.
  *Result:* `shared/policy/{claude,agy,omp}.txt` (`claude.txt` later renamed
  `anthropic.txt`) and `shared/base.dockerfile`
  (adds `jq`, `procps`, `less` and `libatomic1` to the 0.1 base). A kit build
  can use the repo root as its context, but `sbx kit validate ./templates/omp`
  and a local `sbx run ./templates/omp` build from the kit directory, so
  `scripts/sync-shared` copies `shared/` into each template, and a check fails
  when a copy drifts.
- [x] **2.2** `shared/sbx-config-sync` written, with tests covering the
  allowlist, the exclusions, the home-path rewrite, the Claude settings merge
  and hook pruning. (`tests/sbx-config-sync.test.sh`, 11 tests. The allowlist
  and exclusions are applied on the host, so they are tested in 2.4.)
  *Later:* when Claude Code left the omp template, the settings merge and
  hook pruning went with it; the script now copies and rewrites home paths
  (5 tests), and it lives in `shared/bin/`.
- [x] **2.3** `shared/sbx-launch` written, with tests (sync, then run the agent;
  token copy-back to the auth folder). (`tests/sbx-launch.test.sh`, 9 tests.)
  *Result:* omp keeps its sign-ins in an encrypted SQLite database, so `@omp`
  in the auth list moves them with `omp auth export` / `omp auth import`
  rather than copying the file.
- [x] **2.4** Host wrapper written, with tests for staging and the `sbx`
  commands it builds. (`tests/sbx-tools.test.sh`, 14 tests.)
  *Result:* one wrapper, `sbx-tools run omp|agy`, instead of `sbx-omp`
  and `sbx-agy`, plus `sbx-tools shell-init` for `sbx run omp` (D9). It was
  a POSIX sh prototype (deleted in 5.3; the Rust CLI replaced it). It runs
  `sbx create` with the staging mounts, allows the remote MCP hosts found in
  the staged config for that sandbox only (`sbx policy allow network …
  --sandbox`), then `sbx run --name`. `~/.claude/plugins` is left out: its
  caches can be gigabytes.
- [x] **2.5** `templates/omp` written; `sbx kit validate` passes; it builds for
  both platforms under budget.
  *Result:* 290 MB (amd64) and 278 MB (arm64); budget lowered from 450 to
  320 MB. Claude Code was dropped from the template (asked for during this
  phase, and it saved 150 MB): omp calls Anthropic itself and runs its own
  subagents, and it never reads `~/.claude`. A Claude subscription reaches
  omp through sbx's stored `anthropic` credential (see 2.6), or through
  `/login anthropic` inside omp. Found: `COPY --chmod` also sets the mode of
  the parent folders it creates (`/etc/sbx` became unreadable), so the
  templates copy an `etc/` tree without `--chmod`.
- [x] **2.6** In a sandbox: `sbx run omp` (through `sbx-tools`) starts omp with
  synced config, and `agy --version` works inside.
  *Result:* omp loaded the synced MCP servers (remote ones were reached and
  answered 401, as their OAuth tokens stay on the host without
  `--with-credentials`), paths were rewritten, node came from the mise kit,
  and `omp auth export`/`import` work in the sandbox. The Anthropic
  credential needs a one-time approval: sbx prints "no binding authorizes
  anthropic" until you approve the binding in an interactive `sbx run omp`
  (or under `bindings:` in `sbxenv.yaml`). Stdio MCP servers whose program
  only exists on macOS (Xcode, 1Password) report a warning and are skipped.

### Phase 3: `agy` template

- [x] **3.1** `templates/agy` written from the shared pieces; validates; builds
  under budget. *Result:* 154 MB (amd64) and 145 MB (arm64), budget 250 MB.
- [x] **3.2** `sbx-tools run agy` covered by the wrapper tests.
- [x] **3.3** In a sandbox: `sbx run agy` starts agy with synced config.
  *Result:* config synced with paths rewritten. A sign-in saved in one
  sandbox was restored in a second one (shared auth store).

### Phase 4: CI and release

- [x] **4.1** `scripts/image-size` written and used by the build checks.
- [x] **4.2** `scripts/test` runs every check (lint, unit tests, kit
  validation) and passes.
  *Result:* shellcheck (scripts found by shebang), actionlint, the
  shared-copy check, 36 unit tests and `sbx kit validate` on all three kits.
  `--no-sbx` skips the last one, which needs a logged-in `sbx`.
- [x] **4.3** `.github/workflows/ci.yml` and `release.yml` written and pass
  `actionlint`.
  *Result:* actions pinned to commit SHAs. CI runs `scripts/test --no-sbx`
  and builds every image for both platforms into a throwaway registry,
  then checks its size. The release pushes by digest only, checks the size,
  and tags only after that passes. Confirmed: the kit version build arg is
  the descriptor's arg name (`version`); `KIT_VERSION` is ignored.
- [x] **4.4** The repo is on GitHub, CI passes there, and `1.0.0` of each image
  is published with its GitHub release.
  *Changed during phase 6:* releases are automatic. `release.yml` releases
  each image whose `kits/` or `templates/` folder changed in a push to
  `main`, always as a minor bump from its newest tag (`1.0.0` first); a run
  by hand does the same for chosen images. CI runs only on pull requests
  that change a kit or template. The CLI moved to its own
  `cli-release.yml` (see 5.3).
  *Result:* CI passed on GitHub; `mise-v1.0.0`, `omp-v1.0.0` and
  `agy-v1.0.0` are released, the GHCR packages are public, and sbx pulled
  `agy:1.0.0` and `mise:1` from GHCR (agy 1.5.30 ran; node v26.15.0 from the
  mise kit). Pushes since then released 1.1.0 and 1.2.0 automatically. From
  1.3.0 the images live at `ghcr.io/ricardodantas/sbx-tools/<image>` (D12).

### Phase 5: `sbx-tools` CLI in Rust (D10)

- [x] **5.1** `cli/` crate with `run`, `stage` and `shell-init`. The wrapper
  test suite runs against the Rust binary and passes unchanged.
  *Result:* 13 of 13 tests pass against both the sh prototype and the Rust
  binary (`SBX_TOOLS` picks the binary). Dependencies: clap, dialoguer,
  serde_json, anyhow. No rsync or jq needed any more.
- [x] **5.2** `init` writes an `sbxenv.yaml`: interactive (pick the agent,
  then kits; defaults filled in) or from flags (`--agent`, `--kit`,
  `--name`, `--yes`). Tests cover both, and `sbx env plan` accepts the file.
  *Result:* env files expand only `${{ env.projectDir }}` and
  `${{ env.fileDir }}`, with no home reference, so the file stages config
  into `.sbx/host-config` in the project (its `.sbx/.gitignore` is `*`) and
  stays free of host paths. `initialize` runs `sbx-tools stage`; `postCreate`
  runs `sbx-tools allow-mcp-hosts`. Five shell tests plus Rust unit tests;
  the interactive prompts were driven through a pseudo-terminal (`script`).
- [x] **5.3** The sh prototype is deleted; CI builds and tests the CLI;
  `release.yml` can release it (binaries for macOS and Linux on a GitHub
  release).
  *Result:* (since moved to `cli-release.yml`, which runs on every push to
  `main` that changes `cli/`, tests the CLI and releases the
  `cli/Cargo.toml` version when its tag is new, adding crates.io and
  `cargo binstall` support.) It builds four targets (macOS arm64 and x86_64, Linux
  musl arm64 and x86_64), attests them, and creates release `cli-v<version>`
  with `SHA256SUMS.txt`. It then writes `Formula/sbx-tools.rb` to
  `ricardodantas/homebrew-tap` (asked for during phase 5) when the
  `HOMEBREW_TAP_TOKEN` secret is set. mise needs nothing published: its
  `github:` backend installs from the release, with
  `version_prefix=cli-v` because this repo also tags images.
- [x] **5.4** In a sandbox: `sbx run omp` through the Rust CLI, and
  `sbx-tools init --agent omp --kit mise --yes` followed by `sbx env run`,
  both start omp with synced config.
  *Result:* both worked. `sbx env run -f -d` staged the config, built both
  kits, created the sandbox, and added 21 MCP host rules in `postCreate`.

### Phase 6: delegation over the MCP gateway (D11)

- [x] **6.1** A host-side MCP server (`sbx-tools mcp`, stdio) with narrow
  tools: start an `omp` or `agy` sandbox on a task in a given workspace, send
  it a prompt, read its result, list and stop the sandboxes it started. No
  tool runs a host command of the agent's choosing. Optional: each delegated
  run opens in a Rex pane on the host, so you can watch it. Tests cover the
  tools with a fake `sbx`.
  *Result:* `sbx-tools mcp [--allow-root DIR]... [--rex]`, hand-written
  JSON-RPC over stdio. Tools: `delegate` (agent, task, optional workspace
  under an allowed root, else a scratch folder), `delegation_result`,
  `list_delegations`, `remove_delegation` (only sandboxes it started,
  tracked in the cache). Each agent + workspace gets one sandbox
  `dlg-<agent>-<folder>`, created with `--static-mcp none` so a delegated
  agent can't delegate again. Found in the e2e run: sbx's gateway drops a
  tool call that runs about 50 seconds, so `delegate` returns at once and
  `delegation_result` waits up to 40 seconds per call, returning the
  latest output while the agent works. A failed run returns the end of
  its log (for example "not signed in"). 7 shell tests with a fake `sbx`
  plus Rust unit tests.
  *Finding (December 2026, Rex 1.0.1):* where the `--rex` pane shows
  depends on the host. Rex for Mac runs the server on the Mac and shows the
  pane. Linux, FreeBSD and Windows get only the Rex server (a Linux app
  isn't out; the Windows app is an alpha for testers), so there the pane
  shows only in a Rex app on another computer connected to that server.
  On every host, `rex run` without `-s` or `REX_BLOCK` picks the only
  session and fails with exit 3 on none ("session target default not
  found: no sessions") or several ("session target default is ambiguous");
  sbx starts the server, so it has no `REX_BLOCK`. Checked against a
  scratch Rex server with 0, 2 and 1 sessions: only 1 opened a pane. Runs
  carry on either way: the `rex` call is best effort and its error is
  dropped. Open: give the pane a session of its own (`-s`), and log why no
  pane opened.
  *Result (CLI 1.16.0, Rex 1.0.1):* both done. Each run's pane is a tab in
  a Rex session of its own, `sbx-tools`:
  `rex window new -s sbx-tools --focus=false --shell=none <sandbox> -- /bin/sh -c <pane> sh <view> <done> <pid>`.
  On exit 3 "not found", the run makes the session with the pane as its
  first tab: `rex new sbx-tools --window <sandbox> --shell=none -- …`.
  Rex lets two sessions share a label (a second `rex new sbx-tools`
  succeeds) and `-s` then fails with exit 3 "is ambiguous", so two servers
  that race leave two sessions. On that error the run reads
  `rex ls --json` and uses the lowest `session_id` with that label
  (UUIDv7, so the oldest), the one every server picks. Runs in one server
  take a lock around this, so 4 runs that start together make one session.
  The calls run on a thread beside the run, and a run that ends first
  waits for them at most 15 seconds from its start (rex's own timeout is
  10). When no pane opens, the run's log gets one line, `rex: <first line
  of rex's error>`, or `rex: not found on PATH`. The pane also stops when
  the server that started it is gone (`kill -0`, or `/proc/<pid>` for a
  server running as another user), which before left `tail -f` running if
  the server exited mid-run. Rex keeps the session, empty, after its last
  tab closes. Checked against a scratch server (`rex server run --listen
  unix://<tmp>`, every call through `-S` to it) with `work` and `play`
  sessions: two runs got tabs `dlg-codex-codex` and `dlg-copilot-copilot`
  in a new `sbx-tools` session, the first tab stayed active, both closed
  when the runs ended. With two `sbx-tools` sessions the tab went to the
  older one. With the server stopped, the log read `rex: no Rex server is
  running at <socket>, and autostart is disabled` and the run answered.
  `REX_RUNTIME_DIR` does not isolate a scratch server on macOS: `rex`
  still reached the app's server, so use `-S`.
  *Superseded (CLI 1.34.0):* the panes are gone and `--rex` is ignored
  (phase 30). Follow a run with `tail -f` on its log.
- [x] **6.2** The templates register the gateway (`MCP_GATEWAY_URL`) with omp
  and agy at launch, so host-registered MCP servers reach them.
  *Result:* `sbx-launch` adds an `sbx-gateway` entry to
  `~/.omp/agent/mcp.json` (`type: http`) and
  `~/.gemini/config/mcp_config.json` (`serverUrl`); an entry of that name from
  the host config wins. In a sandbox created with
  `--static-mcp sbx-tools-test`, the entry was written and the gateway listed
  the server's tools (`delegate`, `delegation_result`, ...). Two shell
  tests.
- [x] **6.3** In sandboxes: omp, through the gateway, delegates a task to agy
  in a second sandbox and gets its answer back.
  *Result:* omp to omp works end to end: from inside `omp-dlg`, a
  `delegate` call through the gateway started `dlg-omp-demo`, and
  `delegation_result` returned omp's answer ("391" for 17 x 23) on the
  Claude subscription. That needed a fix: sbx 0.56 reports
  `SBX_CRED_ANTHROPIC_MODE=none` to third-party templates even with the
  binding approved, so `sbx-launch` now asks the proxy (see
  [templates/omp.md](templates/omp.md#anthropic-access)). A delegated agy run
  reaches agy and stops at "authentication required": agy has no sbx-native
  credential (sbx's `google` service is a Gemini API key, which agy 1.5.30
  ignores), so it needs one interactive Google sign-in with `sbx run agy`.
  With the host's agy sign-in copied in (`--with-credentials`, the user's
  choice), omp to agy worked through the gateway too. agy's Gemini models
  were out of quota ("Individual quota reached"), so `delegate` gained an
  optional `model` argument; with `model: claude-sonnet-5-5-low`, agy in
  `dlg-agy-demo` answered "399" for 19 x 21 and `delegation_result`
  returned it to omp.

### Phase 7: docs

- [x] **7.1** `README.md`, `AGENTS.md` and the design docs match what was
  built; the status line no longer says "planning".
  *Result:* a docs pass reconciled the README, AGENTS.md, config-sync, the
  template and kit docs, image-size and this plan with the code, including
  the `sbx-tools` rename (D12), delegation and the release workflows.

### Phase 8: install in one step

- [x] **8.1** `sbx-tools setup` does the one-time steps (shell rc hook,
  `kit.allowedSources`) and is safe to re-run; `install.sh` downloads and
  checks the binary, then runs it; the Homebrew caveats and mise's
  `--postinstall` point at it.
  *Result:* `tests/sbx-tools-setup.test.sh` (7 tests) and
  `tests/install.test.sh` (4 tests, a fake release over `file://`) pass.
  Homebrew can't run it for the user: formulas may not write to the home
  folder. (1.8.3) zsh reads `$ZDOTDIR/.zshrc` whenever ZDOTDIR is set, even
  empty or relative; setup treats an empty ZDOTDIR or HOME as unset (an
  empty one used to put `.zshrc` in the current folder) and leaves the rc
  file alone, with a note, when ZDOTDIR is relative.
- [x] **8.2** An agent skill, `skills/sbx-tools/SKILL.md`, covers setup,
  running, credentials, `sbxenv.yaml` and delegation; `sbx-tools setup`
  installs it with the skills CLI (skills.sh).
  *Result:* `npx skills add ricardodantas/sbx-tools -l` finds it; in a
  throwaway home, `sbx-tools setup` installed it to
  `~/.agents/skills/sbx-tools/`, the skills CLI's shared folder, which it
  links into each coding agent it detects.

### Phase 9: Claude Code with your MCP servers

- [x] **9.1** `sbx run claude` keeps sbx's built-in agent (no custom
  template) and gets the user's remote MCP servers from `~/.claude.json`.
  *Result:* `sbx-tools run claude` stages the `url` servers (headers only
  with `--with-credentials`), creates the built-in claude sandbox with the
  staging mount, allows the hosts, and merges the servers in with
  `sbx exec` before attaching. In a probe sandbox a server written that
  way survived sbx's launcher and showed in `claude mcp list` beside sbx's
  `mcp-gateway`. Design: [config-sync.md](config-sync.md#sbxs-own-agents-sbx-exec).

### Phase 10: delegate to every agent sbx runs (D11)

- [x] **10.1** `delegate` accepts every agent sbx runs (`sbx run --help`
  on 0.56: claude, codex, copilot, cursor, devin, docker-agent, droid,
  kiro, opencode, shell) as well as omp and agy, each run headless with
  tool use approved. Sources: Docker's per-agent pages under
  <https://docs.docker.com/ai/sandboxes/agents/> (binary, default launch
  flags, sign-in), each CLI's own `--help` read in a throwaway sandbox of
  that agent (`sbx create --static-mcp none <agent>`, then `sbx exec`), and
  for codex OpenAI's non-interactive guide
  (<https://learn.chatgpt.com/docs/non-interactive-mode>: progress on
  stderr, only the final message on stdout; `--skip-git-repo-check` outside
  a Git repository).

  Decision table. "Checked" means the command was run in a sandbox of that
  agent: a task starting with `-` (or a subcommand name) stayed a prompt,
  shown by a sign-in error or an answer instead of help or a subcommand.

  | `agent` | Sandbox | Command after `sbx exec -w WS NAME` | Sign-in (hint on failure) | Status |
  | --- | --- | --- | --- | --- |
  | omp | `run::prepare` (template, host config, mise) | `sbx-launch omp [--model M] -p TASK` | approve `anthropic` with `sbx run omp` | answered (unchanged) |
  | agy | `run::prepare` | `sbx-launch agy [--model M] -p TASK --dangerously-skip-permissions` | Google sign-in with `sbx run agy` | answered in 6.3 (unchanged) |
  | claude | `run::prepare` (as `sbx-tools run claude`) | `claude -p --dangerously-skip-permissions [--model M] -- TASK` | `/login` in `sbx run claude`, or `sbx secret set anthropic` | answered |
  | codex | `sbx create codex` | `codex exec --dangerously-bypass-approvals-and-sandbox --skip-git-repo-check [--model M] -- TASK` | `sbx secret set openai --oauth` or `sbx secret set openai` | signed in, `model` passed; answer unconfirmed (usage limit) |
  | copilot | `sbx create copilot` | `copilot --yolo --no-ask-user -s [--model M] --prompt=TASK` | `sbx secret set github --command 'gh auth token'` | answered |
  | cursor | `sbx create cursor` | `cursor-agent -p --force --trust --output-format text [--model M] -- TASK` | `sbx secret set cursor`, or sign in with `sbx run cursor` | checked |
  | devin | `sbx create devin` | `devin --permission-mode dangerous --respect-workspace-trust=false [--model M] -p -- TASK` | sign in with `sbx run devin` (or `sbx secret set devin`) | checked |
  | docker-agent | `sbx create docker-agent` | `docker-agent run default --exec --yolo --last [--model M] -- TASK` | an API key per provider (`sbx secret set openai`, `anthropic`, ...) | checked; reached the provider, 401 without a key |
  | droid | `sbx create droid` | `droid exec --skip-permissions-unsafe [--model M] -- TASK` | `sbx secret set droid`, or sign in with `sbx run droid` | checked |
  | kiro | `sbx create kiro` | `kiro-cli chat --no-interactive --trust-all-tools --trust-workspace [--model M] -- TASK` | per sandbox: `sbx exec -it NAME kiro-cli login --use-device-flow` | checked |
  | opencode | `sbx create opencode` | `opencode run --auto [--model M] -- TASK` | an API key per provider (`sbx secret set anthropic`, ...) | checked; reached the provider, 401 without a key |
  | shell | none | refused: "shell is sbx's sandbox with no agent" | | |

  Choices behind the table:
  - **Sandbox.** claude reuses `run::prepare`, so a delegated claude
    sandbox matches `sbx-tools run claude` (mise kit, staging mounts). The
    other built-ins get plain `sbx create <agent>`, since sbx-tools has no
    `run` path for them; every delegated sandbox keeps `--static-mcp none`.
  - **Task placement.** `--` ends the options before the task wherever the
    CLI takes it as a positional; copilot takes it as `--prompt=TASK`, one
    argument. The model stays `--model M` (`valid_model` refuses a leading
    dash).
  - **docker-agent** needs an agent file as its first positional before a
    message, so it runs the built-in `default` coding agent; a project's
    own agent file is not used.
  - **devin** and **docker-agent** were the ones in doubt. Both have a
    documented headless mode in their own help (`devin -p`, `docker-agent
    run --exec --last`; docker-agent has no `exec` subcommand), and both
    read a task after `--` as a prompt, so both are supported.
  - **cursor** dispatches its subcommands even after `--`: a task that is
    exactly `ls` started the `ls` subcommand. Naming the `agent` subcommand
    avoided that, but whether `-p` still applies there couldn't be seen
    without a sign-in, so the root form stays and the docs ask for tasks
    written as sentences.
  - **kiro** keeps its device-flow sign-in in the sandbox
    (`~/.local/share/kiro-cli/data.sqlite3`), so each delegated kiro
    sandbox signs in once; the hint names the sandbox.
  - **Credentials.** A Claude subscription signed in through sbx serves
    claude and omp. opencode and docker-agent call the Anthropic API with a
    key, and returned "invalid x-api-key" with only the subscription
    stored, so they need an API-key secret or another provider.

  *Result:* `AGENTS` in `cli/src/mcp.rs` is the table (binary and flags,
  task placement, flags after the task, sandbox kind, sign-in line); the
  schema enum and the refusal list come from it, and a unit test ties it
  to `TEMPLATES` plus `init::BUILTIN_AGENTS` minus shell. Rust tests check
  each agent's exact argv with a task holding spaces, quotes and `;`;
  `tests/sbx-tools-mcp.test.sh` (15 tests) has the fake `sbx` record each
  argument in brackets, so the task is shown to be one argument with no
  shell, and covers creation, reuse, model, refusals and the kiro sign-in
  hint. End to end, through the built binary over stdio with the real
  `sbx` (each `delegation_result` call returned within 40 s): claude
  answered "391" (17 x 23) and, with `model: haiku` in the same sandbox,
  "Haiku 5.5"; copilot answered "391"; omp answered "399" (19 x 21); codex,
  not yet signed in, returned "Not logged in" with its sign-in line. Not run end to end, as
  each needs a sign-in the test host doesn't have: agy (done in 6.3),
  cursor, devin, docker-agent, droid, kiro, opencode. The callers are
  unchanged: omp is the only caller tested (6.3).
  Codex rerun on 2026-12-14, after the user signed codex in through sbx
  (release build of 1.9.0, scratch workspace, the 17 x 23 task): codex
  started with the sbx sign-in through sbx's proxy (`provider: sandboxd`,
  default model `gpt-6-luna`) and was refused by the account: "You've hit
  your usage limit". So the sign-in, network policy and command line work,
  but a full answer is still unconfirmed. `codex debug models` lists
  `gpt-6-luna` and `gpt-5.6-luna` as selectable; with
  `model: gpt-5.6-luna` codex's run header showed that model, so `model`
  is passed, and the account gave the same refusal.

- [x] **10.2** Hardening after the security audit of 0b08a64 (findings C3,
  C6, C7, C11, C12 and leads N2, N3, N4, N18, N19).
  - **Reuse only for the same folder.** `sbx inspect NAME --json` (0.56)
    reports the primary workspace as `workspace`, spelled as it was given
    to `sbx create` (made absolute, symlinks not resolved), and a primary
    workspace can't take a `:TARGET`. `run::reusable_sandbox` compares
    where that path leads now with the canonical workspace. `run` checks
    it before staging anything, so `--with-credentials` never stages
    sign-ins into, or attaches to, a sandbox made for another folder with
    the same name; it refuses and says to pass `--name` or `sbx rm` it.
    `delegate` and both delegated sandbox kinds use the same check, and
    the reply names no other folder.
  - **Workspace check.** The `workspace` argument must be absolute and
    without `:` (sbx reads `PATH:TARGET`). It is checked by name against
    the roots (as registered and as resolved) before anything on the host
    is looked up, then resolved and checked again; every refusal gets the
    same text. The canonical path goes to `sbx create` and `sbx exec`, and
    is checked again right before `sbx create` (in `run::prepare` through
    `RunArgs::checked_workspace`). What remains: sbx resolves the path
    itself, so a folder swapped for a symlink in the moment between that
    last check and sbx's mount is not caught.
  - **Registrations.** Every `sbx-tools mcp` shares one state file;
    `list_delegations` and `remove_delegation` only show and remove entries
    whose workspace this server allows (a root, or the shared scratch). A
    sandbox the user already removed is forgotten by `remove_delegation`.
  - **Limits.** At most 4 running tasks per server and 12 delegated
    sandboxes (counted from the state file, for folders this server
    allows); the stdio loop runs at most 16 waiting calls, reads lines of
    at most 4 MiB and answers invalid UTF-8 with an error. A run's stdout
    goes to the log as it comes, and only its last 100,000 characters (plus
    a margin) are kept in memory: the answer is now the end of the output,
    not the start. `delegation_result` reads only the end of the log.
    `sbx exec` children are killed when the server exits.
  - **Rex.** The pane follows a separate view of the log with control
    characters removed (ESC, CSI and OSC introducers, BEL, other C0, DEL,
    C1; newline and tab stay), and stops following it when the run ends.
    (The pane and this view were removed in CLI 1.34.0, phase 30.)

  *Result:* `tests/sbx-tools-mcp.test.sh` (27 tests) has a stateful fake
  `sbx` (create records the workspace, inspect prints it) and covers each
  item; `tests/sbx-tools.test.sh` covers the `run` refusal.

### Phase 11: delegate into a sandbox the user already has (D11)

A user asked their agent to delegate to a sandbox by name, and `delegate`
created `dlg-copilot-sbx` instead: it only ever used sandboxes it made.
Phase 11 lets the caller name one of the user's own sandboxes, when the
user opted in. Shipped in sbx-tools 1.11.0.

| Question | Decision |
| --- | --- |
| Who decides which sandboxes | The user, at registration: `sbx-tools mcp --allow-sandbox NAME` (repeatable). Without it, or for another name, `delegate` refuses and says which flag allows it; it never falls back to a new sandbox. Names must look like sandbox names (no leading `-`), and names starting with `dlg-` are refused, so a user sandbox can't be taken for one the server made |
| Which agent | Read from `sbx ls --json` (sbx 0.56 prints a list of `{name, agent, status, workspaces, mounts, ...}`). The agent column must be an `AGENTS` row; a template image reference (`.../sbx-tools/omp:1`) is read as that template. An `agent` argument that differs is refused; without one, the sandbox's agent runs |
| Where it runs | `sbx exec -w` the primary workspace (the first `workspaces` entry). A `workspace` argument goes through the same root check as for a new sandbox, and must also be inside a `workspaces` entry mounted at the same path; the path given to `-w` is spelled the way sbx mounted it. Config and kit mounts (`HOST:/run/...`) never count |
| Stopped sandbox | `sbx exec` starts it ("If the sandbox is stopped, it is started first", and checked: about a second) and leaves it running. The server doesn't start or stop it itself |
| State | A user sandbox never enters `delegations.json`. A run in it is tracked in memory like any other (one task per sandbox, at most 4 at once, same timeout, log, output cap and polling). `list_delegations` lists every allowed sandbox, marked as a user sandbox, with the agent and state of this session's last task; `remove_delegation` refuses it before looking at the state file |
| Wording and risk | The INSTRUCTIONS, the `delegate` description and the `sandbox` argument say the task runs with that sandbox's own agent, config, sign-ins and MCP servers, so it can reach 1Password or `sbx-tools` itself (a loop). The `sandbox` description lists the allowed names |
| The caller's own sandbox | Can't be detected: sbx gives a stdio MCP server no caller identity (`--sandbox-identity-headers` is for remote endpoints only), so the docs say not to allow the sandbox you delegate from. A loop is bounded only by the 4 running tasks per server process |

- [x] **11.1** `--allow-sandbox` and the `sandbox` argument, with tests
  and docs, including how to check the registration (`sbx mcp ls`,
  `sbx mcp inspect`, the tools in the sandbox) and the upgrade catch (corrected in
  Phase 12: a bare `--command sbx-tools` follows upgrades; a full path into
  a versioned folder, as `op-mcp add` could write, doesn't).

  *Result:* in sandboxes made for the test (sbx 0.56), `sbx ls` showed the
  agent column `omp` and `agy` for sandboxes of the omp and agy templates
  (created from their image references), and `copilot` and `claude` for
  built-in agents. Unit tests cover the flag's name check, reading
  `sbx ls --json` (list and object forms), the agent column (every agent,
  template image references, shell and unknown agents refused), workspace
  entries and the same-path mount rule, the opt-in refusals, removal, and
  the schema. `tests/sbx-tools-mcp.test.sh` (36 tests) adds 9 with a fake
  `sbx ls --json`: refused without the flag and for an unlisted name (no
  `create`, no `exec`, no `dlg-` in the reply), a missing sandbox, agent
  mismatch, agent read from the sandbox (copilot stopped, omp, an omp image
  reference, claude) with the task as one argument and `-w` the primary
  workspace outside every root, a given workspace mounted (read-only, in a
  subfolder) or not (or mounted elsewhere), shell and unknown agents,
  listing without removal and no state entry, and the startup refusal of
  `dlg-` and flag-like names. End to end, with the built binary over stdio
  and the real `sbx`, in a copilot sandbox made for the test and stopped
  first: copilot answered "391" (17 x 23), `sbx exec` started the sandbox,
  `list_delegations` marked it as a user sandbox and `remove_delegation`
  refused it; a `workspace` in a subfolder of its mount ran there (`pwd`
  gave that folder); an omp sandbox named with `agent: copilot` was
  refused. The test sandboxes were removed.

### Phase 12: MCP registrations follow upgrades

Users read the "after upgrading" notes (register `sbx-tools` again when
`sbx mcp inspect` shows an old version's path) and asked for it to happen
by itself. Shipped in sbx-tools 1.14.0. Facts first, from throwaway
registrations of a fake server and a throwaway sandbox (sbx 0.56, macOS):

- sbx keeps each registration in
  `~/Library/Application Support/com.docker.sandboxes/sandboxes/sandboxd/mcp/servers/<name>.json`:
  the `--command` and `--args` as given (`request`, and `spec.Command`) plus
  a `spec.ResolvedCommand` that `add` looked up on the CLI's `PATH`.
  Symlinks are not resolved: a command found through a `latest` symlink
  stays `.../latest/...`.
- At each server start the daemon runs `spec.Command`, not
  `ResolvedCommand` (its log shows the command it connects to). A bare name
  is looked up on the daemon's `PATH` then: a name only on the CLI's
  `PATH` failed with "executable file not found in $PATH". An absolute
  path, through a symlink or to a plain wrapper script, is kept and run as
  is, so retargeting the symlink between `add` and the start ran the new
  target. `ResolvedCommand`, the `Resolved:` line of `sbx mcp inspect`, is
  for display.
- So the delegation server, registered as `--command sbx-tools`, already
  follows upgrades (on this host the daemon's `PATH` has mise's shims).
  What doesn't is a full path into one version's folder, which
  `op-mcp add` wrote whenever the first `sbx-tools` on `PATH` was one
  (mise's `installs/<tool>/<version>`). Homebrew's `/opt/homebrew/bin`
  link (to `Cellar/<version>/bin`) and the install script's
  `~/.local/bin` are stable paths, by the same rule.
- A running server process lives in the daemon's gateway, not the
  sandbox: after retargeting, the old process kept answering, also after
  `sbx stop` and a restart (the log says "reusing existing gateway").
  `sbx mcp load NAME --sandbox SB` on a loaded server starts a new process.
- `sbx mcp add` over an existing name replaces it (no `rm` needed; `rm`
  without `--force` refuses without a terminal). With the same command
  and args, loaded sandboxes keep working; with a different one, the
  gateway fails closed ("backend registration changed; failing closed",
  tool calls denied, tools still listed), also after a sandbox restart,
  until `sbx mcp load` again. No sbx command lists which sandboxes load a
  server.

| Question | Decision |
| --- | --- |
| Fix | `sbx-tools mcp refresh`, run by `setup` (which the install script, mise's postinstall and Homebrew's caveat run after an upgrade). Registering a stable path alone can't help a registration that already names a versioned one |
| What is stale | A local server whose command's file name is `sbx-tools` and whose first argument is `mcp` (or, until 1.17.0, `op-mcp`), given as a full path that no longer exists or that resolves to another sbx-tools binary. A bare name, a relative path, a launcher (a script, or a link to another program such as a mise shim) and this binary are left alone; so is every other server |
| What it registers | The first `sbx-tools` on `PATH` that resolves to this binary (Homebrew's link, `~/.local/bin`, mise's `latest`), else the path it runs from. (Until 1.17.0, `op-mcp add` used the same rule.) |
| `op-mcp` registrations (1.17.0 only) | Never registered again or removed: the output named each and gave `sbx mcp rm NAME`. Since 1.18.0 they are just another server, left alone |
| How | `sbx mcp add NAME --command NEW --args <the same args, CSV-quoted>`, over the old one, so a failed add leaves it in place. Only stale ones, so nothing changes when nothing is stale. The arguments are never printed (they're the user's server flags) |
| Loaded sandboxes | The output names each server registered again and the `sbx mcp load` that sandboxes need; `setup` also notes that a running server keeps the old version until loaded again |
| Opt-out and preview | `setup --no-mcp-refresh`; `mcp refresh --dry-run`; `mcp refresh NAME...` for some servers only. In `setup` a failure only warns |

- [x] **12.1** `sbx-tools mcp refresh` and the `setup` step, with tests
  and docs.

  *Result:* unit tests cover what counts as an sbx-tools server, the five
  outcomes, the path chosen, and reading `sbx mcp ls --json` and
  `sbx mcp inspect --json`. `tests/sbx-tools-mcp-refresh.test.sh`
  (14 tests) runs the binary against a fake `sbx`: an old binary and a
  missing one registered again with the same CSV-quoted args (no `rm`, the
  token reference never printed, write flags older releases wrote kept), current, by-name and shim registrations
  and other servers left alone, `--dry-run`, names, the fallback to the
  running binary, a failed add, the server still starting with flags, and
  `setup` (step output, silence without sbx-tools servers, a warning when
  `sbx mcp ls` fails, `--no-mcp-refresh`). End to end with the real `sbx`:
  a throwaway registration of a copy of the built binary in a versioned
  folder, loaded into a throwaway sandbox, then the copy removed;
  `mcp refresh NAME` registered the built binary, the sandbox's tool call
  was refused until `sbx mcp load`, then `list_delegations` answered; a
  second run said "up to date". `--dry-run` over all registrations
  classified the existing ones without changing them. The throwaway
  registrations and sandbox were removed.

### Phase 13: 1Password in the sandbox (D13, CLI 1.17.0)

The host-side 1Password server never returned a value (D-OP11), so an
agent could find the reference to a Hetzner token but not run `hcloud`
with it. The owner chose `op` in the sandbox with the service account
token, and accepts that the agent can read it.

| Question | Decision |
| --- | --- |
| How the token gets in | `sbx-tools run` adds `-e OP_SERVICE_ACCOUNT_TOKEN` to `sbx create` when the variable is set and not empty in its environment. The bare key: `sbx create` takes the value from the environment it inherits (its help, sbx 0.56: "a bare KEY to take the value from the current environment"), so the token is on no command line, in no `--dry-run` output and in no log. One stderr line says it happens (stdout is the delegation server's protocol channel) |
| Opt-out and overrides | `--no-op-token`, parsed by `sbx-tools run` like `--no-mise`. A `-e`/`--env` of the variable the user passes (bare or `=value`) wins; no second one is added |
| Existing sandboxes | sbx sets the variable at creation only, so a reused sandbox keeps the token it was made with; a stderr note says so and how to recreate it |
| Delegation server | The same for every sandbox it creates (`run::prepare` for omp, agy and claude; its own `sbx create` for sbx's built-in agents), from the server's environment, which is sbx's daemon's. No new MCP arguments |
| `op` | The mise kit's lazy `1password-cli` tool. mise 2026.12 takes the command name, `op`, from its registry, so no `lazy_bins`; it installs through the vfox plugin (version list from `app-updates.agilebits.com`, download from `cache.agilebits.com`). The kit's network policy allows those and 1Password's hosts (`*.1password.com` and the others on its ports-and-domains page) |
| op-mcp | Removed. In 1.17.0 `sbx-tools op-mcp` stayed as a hidden command that exited 1 with a note, and `mcp refresh` named its registrations; 1.18.0 removed both (phase 14) |

- [x] **13.1** Token forwarding, `--no-op-token`, the `op-mcp` stub, the
  refresh note, the kit tool and hosts, docs, website and skill.

  *Result:* unit tests in `run.rs` cover when the token is passed (set,
  unset, empty, `--no-op-token`, the user's own `-e`/`--env`/`--env=`, and
  the name as another flag's value). `tests/sbx-tools.test.sh` runs the
  binary with a fake `sbx` that records the token it inherits: the create
  call has `-e OP_SERVICE_ACCOUNT_TOKEN` once, the fake sees the dummy
  value, and the value is in no recorded argv, stdout, stderr or staged
  file; `--dry-run` shows the flag without the value; unset, empty and
  `--no-op-token` pass nothing; a user's `-e OP_SERVICE_ACCOUNT_TOKEN=x`
  isn't doubled; a reused sandbox gets the note. The stub exits 1 with the
  note for old registrations' arguments, `--help` included.
  `tests/sbx-tools-mcp.test.sh` checks the delegation server passes its
  token to an omp and a codex sandbox; `tests/sbx-tools-mcp-refresh.test.sh`
  that `op-mcp` registrations get the note and are never added or removed.
  A lazy `1password-cli` in a scratch mise home made an `op` shim with and
  without `lazy_bins`; running it installed `op` 2.43.0 through vfox.
  `sbx kit validate ./kits/mise` passed with the wildcard hosts. Not
  checked end to end: `op` in a real sandbox against a real 1Password
  account.

### Phase 14: every sbx agent, op-mcp gone (CLI 1.18.0)

`sbx-tools run` took only omp, agy and claude. The owner asked for every
agent sbx ships, and for op-mcp to be gone from everything.

| Question | Decision |
| --- | --- |
| Agents | omp and agy (this repo's templates), and every name in `init::BUILTIN_AGENTS`: claude, codex, copilot, cursor, devin, docker-agent, droid, kiro, opencode, shell. Anything else is refused before sbx is called |
| What the others get | The mise kit, the 1Password token and the same flags, workspaces and agent arguments; the kit is sbx's own agent of that name (`SBX_<NAME>_KIT` overrides it). No host config is staged and no `/run/host-config` or `/run/host-auth` is mounted: only omp, agy and claude have a config sync. `--with-credentials` is refused for them |
| `shell-init` | Unchanged: `sbx run omp`, `agy` and `claude` go to sbx-tools, `sbx run codex` stays sbx's own command |
| op-mcp | The hidden stub, `mcp refresh`'s note about its registrations, the migration sections and its design doc (`1password-mcp-plan.md`) are removed. A leftover registration is an ordinary server to refresh, left alone |

- [x] **14.1** Run every sbx agent, remove the op-mcp leftovers, docs.
  `cargo test` covers `check_agent` and `kit_ref` for built-in agents;
  `tests/sbx-tools.test.sh` checks `run codex` (mise kit, token, no config
  mount, no policy calls, no staged folder), `run shell --no-mise`, an
  unknown agent and `codex --with-credentials` (both refused before sbx
  runs).
- [x] **14.2** (CLI 1.19.0) On re-attach, `sbx-tools run` names the hosts
  the current mise kit allows that the sandbox's rules lack (a sandbox
  keeps the kit rules it was created with), with the `sbx policy allow
  network ... --sandbox` command. It reads `sbx inspect` (the sandbox has
  the mise kit), `sbx kit inspect` and `sbx policy ls`; best effort, 10
  seconds at most. Unit test for the comparison; shell tests for the note
  and for silence. On the real `claude-ricardodantas-me` (created after
  mise-v1.5.0) the comparison found nothing missing.

### Phase 15: every agent's host config (agent-agnostic plan)

The plan is [agent-agnostic-plan.md](agent-agnostic-plan.md): bring each
agent's own skills, subagents and MCP servers into its sandbox, for every
agent `sbx-tools run` accepts. Phase steps are that plan's steps.

- [x] **15.0** (plan step 0) Check the per-agent assumptions in real
  sandboxes. One throwaway sandbox per built-in agent except `shell`
  (`sbx create --name probe-<agent> <agent> <empty dir>`, sbx v0.56.0,
  all removed afterwards), no sign-in and no credentials passed.

  *Result:* the per-agent table in the plan now marks every field
  verified, "kept, not listed" or not tested. In short:

  | Agent | Version | Store at its skills folder | MCP file sbx writes; gateway entry | Probe MCP server kept and listed |
  | --- | --- | --- | --- | --- |
  | claude | 2.1.347 | mounted read-only over `.claude/skills` | `.claude.json` `mcpServers.mcp-gateway` | yes, `claude mcp list` |
  | codex | 0.177.4 | mounted read-only over `.agents/skills` | `.codex/config.toml` `[mcp_servers.mcp-gateway]` | yes, `codex mcp list` |
  | copilot | 1.0.126 | per-entry links in `.copilot/skills` | `.copilot/mcp-config.json` `mcpServers.mcp-gateway` | yes, `copilot mcp list` |
  | cursor | 2026.12.14 | mounted read-only over `.cursor/skills` | none | read, but "needs approval" (`cursor-agent mcp list`) |
  | devin | 3000.17.20 | per-entry links in `.agents/skills` | `.config/devin/mcp_config.json` `mcpServers.mcp-gateway`, rewritten at every container start | kept after launch, not after a restart; listing needs sign-in |
  | docker-agent | v1.171.0 | none | none | no MCP file at user level |
  | droid | 1.33.0 | per-entry links in `.factory/skills` | none | yes, `droid mcp list` |
  | kiro | 3.10.3 | none | `.kiro/settings/mcp.json` `mcpServers.mcp-gateway`, rewritten at every container start | as devin; listing needs sign-in |
  | opencode | v2.5.1 | mounted read-only over `.config/opencode/skills` | `opencode.json` `mcp.mcp-gateway` (the `mcp.NAME` form) | yes, `opencode mcp list`; both `mcp.NAME` and `mcp.servers.NAME` accepted |

  - **Tools.** Every image (Docker Hardened Images, Debian 13, user
    `agent`, home `/home/agent`) has `sh` (dash), `bash`, `find`, `cp`,
    `sed`, `mkdir`, `jq`, `mv`, `cat` and `readlink`. POSIX `sh` is not
    required for the sync script, and `jq` is everywhere.
  - **Skills store.** With the default `--skills readonly`, sbx mounts the
    store read-only *over* the skills folder of claude, codex, cursor and
    opencode, empty store or not (`sbx inspect`: "Configured host mounts
    ... agent-skills:/home/agent/.claude/skills:ro"); `mkdir` in it fails.
    copilot, devin and droid get the store at `/run/sbx/skills-shared` and
    one symlink per entry in a writable folder (checked with one throwaway
    skill put in the store for about a minute and removed; no other
    sandbox was running). With `--skills off` the folder is a plain
    writable one. This contradicts the plan's design 4, which assumed
    links everywhere: the plan now has sbx-tools create those four with
    `--skills off` when it stages skills.
  - **Survival.** Probe skills, subagents, rules side files and MCP
    entries written with `sbx exec` survived a container restart and the
    agent's launch (`sbx run` under a pty) in every sandbox, except the
    MCP entry for devin and kiro: sbx regenerates their MCP file at every
    container start (not at the agent's launch), so the merge has to run
    after the start, on every run.
  - **Listed by the agent.** codex (`codex debug prompt-input`: skills in
    `.agents/skills` and `.codex/skills`, subagent in `.codex/agents`),
    copilot (`copilot skill list`: `.copilot/skills` and `.agents/skills`;
    `copilot instruction list`: the instructions side file), docker-agent
    (`docker-agent debug skills` with an agent file that sets
    `skills: true`: `.agents/skills`), opencode (`opencode api GET
    /api/skill`: `.config/opencode/skills`, `.claude/skills`,
    `.agents/skills`; `opencode debug agents`: the subagent). Not listable:
    devin (every subcommand starts a login), kiro (`mcp list` and
    `agent list` need login), droid skills and droids (launch rejects sbx's
    placeholder `FACTORY_API_KEY`), cursor skills (sign-in; its code reads
    `.cursor/skills`, `.claude/skills`, `.codex/skills`, `.agents/skills`
    and `.grok/skills`), claude skills, subagents and rules and copilot
    subagents (no listing without sending a prompt). Those fields are
    marked as not verified.
  - **Other findings.** codex's `config.toml` is plain TOML with comments,
    written by sbx (it sets `model_provider = "sandboxd"`); cursor
    servers stay unloaded until approved (`cursor-agent mcp enable NAME`
    or `--approve-mcps`); opencode's background service caches the
    config, so a merge into a running sandbox needs `opencode service
    restart`, and the first `opencode mcp list` after a restart can say
    "No MCP servers configured".

- [x] **15.1** (plan step 1) Adapter table. `cli/src/agents.rs` has one
  row per agent `sbx-tools run` takes (skills, subagents, rules, MCP file
  and format, extra paths, credentials, `none_reason`); `allow_list`,
  `agents_for` and `CREDENTIAL_FILES` moved there from `stage.rs`, and
  `run.rs` reads rows for `--with-credentials` (the refusal lists the
  agents that take it from the table). `run` still stages and mounts only
  for the templates and claude until step 5.

  *Result:* unit tests check that every `TEMPLATES` and `BUILTIN_AGENTS`
  name has exactly one row, that the template rows are the templates,
  that omp and agy keep their lists, which agents each sandbox carries,
  and that no built-in row names settings, plugins, state or sign-ins.
  `scripts/test --no-sbx` passed (86 Rust tests; `sbx-tools.test.sh` 39,
  unchanged). One fix: `--with-credentials` for claude no longer copies
  agy's token files into claude's `auth/` folder (the old list was shared
  by every template).
- [x] **15.2** (plan step 2) Staging per row. `fill` stages a built-in
  row's skills and subagent folders, and its rules with `rules` in the new
  `agents::Parts` (the `--sync` set; parsing lands with step 5).
  Templates still copy their whole list, now plus `.agents/skills`. A rule
  that goes into a file sbx owns (codex, opencode) is staged under
  `.sbx-tools/rules/<path>`. Copy-once: for an agent that reads
  `.agents/skills`, an entry of its other skills folders whose real path
  is a `~/.agents/skills` entry is left out there. `sbx-tools stage`
  takes any agent (`shell` stages nothing and says why), and `run
  --dry-run` logs the staged totals against the limits.

  *Result:* `sbx-tools stage claude DIR` from a test home whose
  `.claude/skills` entries are relative links into `.agents/skills` holds
  `.claude/skills/*/SKILL.md` and `.claude/agents/*.md`, and no
  `settings.json`, `plugins/`, `*.db`, `.credentials.json` or history;
  `stage codex` stages a linked skill once, in `.agents/skills`.
  `scripts/test --no-sbx` passed (90 Rust tests, `sbx-tools.test.sh` 43)
  and `pnpm check` passed. Docs: `stage AGENT`, `--dry-run` totals and the
  built-in rows in `docs/config-sync.md` and the CLI reference and
  config-sync guide.

- [x] **15.3** (plan step 3) MCP model, filters and TOML. New
  `cli/src/host_mcp.rs` parses each row's host MCP file in its format
  (`mcpServers` JSON, Codex TOML through `toml_edit` 0.25, opencode's
  `mcp` object) into one shape, and `check` applies the filter rules:
  `mcp-gateway` and servers that run `sbx-tools` left out, bare `npx`,
  `uvx`, `bunx`, `node`, `python3`, `uv`, `bun` kept, other commands left
  out with an `sbx mcp add NAME --command CMD --args ...` pointer (no
  arguments logged). `stage.rs` scrubs the kept servers as before and
  writes `.sbx-tools/mcp/<agent>.json` per built-in row (full entries to
  `auth/` with `--with-credentials`); `stage_claude_mcp` is gone, and
  `own_mcp_hosts` and `allow-mcp-hosts` read every row's files. The
  interim `expect(dead_code)` in `agents.rs` is removed.

  *Result:* unit tests for each parser, a TOML round trip that keeps
  comments, `npx` kept, `/bin/sh`, `/opt/homebrew/...`, `docker` and a
  home path dropped with the pointer, `sbx-tools` by path, by name and
  inside an argument dropped, `mcp-gateway` dropped, codex staging
  without header, env or URL secrets, and `own_mcp_hosts` over Codex TOML
  and opencode JSON. `stage claude` keeps `npx` servers and logs each
  left-out one; `allow-mcp-hosts` allows a host from a staged codex
  config. `scripts/test --no-sbx` passed (104 Rust tests,
  `sbx-tools.test.sh` 44) and `pnpm check` passed. Docs: README, the
  quick start, running-agents and config-sync guides, the CLI reference,
  `cli/README.md`, `SKILL.md` and `docs/config-sync.md` ("Built-in agents:
  MCP servers").

- [x] **15.4** (plan step 4) One sync script. `shared/bin/sbx-config-sync`
  is POSIX `sh` now. It skips `.sbx-tools/` when copying, puts
  `.sbx-tools/rules/PATH` into `~/PATH` between
  `<!-- sbx-tools:host-rules start/end -->` (replaced each run, removed when
  no longer staged), records what it copied in `~/.sbx-tools/managed` and
  prunes listed files that are no longer staged (then the folders that
  leaves empty), never writes through a symlink (one line per link: sbx's
  linked skills store wins), skips a read-only folder with one line, and
  rewrites the host home path in what it copied and in rule blocks. It
  exits 3 without `/run/host-config`, which `sbx-launch` now treats as
  normal. `scripts/sync-shared` also copies it to
  `cli/src/sbx-config-sync.sh` for the CLI to embed.

  *Result:* `tests/sbx-config-sync.test.sh` runs every test under `sh` and
  under bash (11 each; also run once by hand under `/bin/dash`): pruning
  only of copied files, a linked skill and a linked file left alone with
  one line, a read-only folder skipped with one line, rule blocks
  appended, replaced and removed, `.sbx-tools/` never copied, exit 3.
  `sbx-launch.test.sh` 17 (exit 3 quiet, other failures logged).
  `scripts/test --no-sbx` and `pnpm check` passed.

- [x] **15.5** (plan step 5) Apply for built-in agents. `sbx-tools run`
  stages and mounts `/run/host-config` and `/run/host-auth` for every agent
  with a row but `shell`, then `run::sync_into` runs the embedded
  `sbx-config-sync` with `sbx exec NAME sh -c` and merges the staged MCP
  servers into the agent's MCP file in its own format
  (`host_mcp::merge`: JSON `mcpServers`, Codex TOML with `http_headers`,
  opencode `mcp.NAME` or `mcp.servers.NAME` with one `command` array and
  `environment`), replacing last run's names and keeping every other entry,
  `mcp-gateway` included. Exit 3 from the copy gives the one-line `sbx rm`
  note. `--sync LIST`, `--sync=LIST`, `--no-sync` and `SBX_TOOLS_SYNC` are
  parsed in `run.rs`; claude, codex, cursor and opencode sandboxes are
  created with `--skills off` when skills are synced (decision 9) unless
  the user passes `--skills`. `CLAUDE_MCP_SYNC` is gone. `shell-init` now
  routes every agent with a row but `shell` (decision 1), from the table.

  *Result:* Rust tests 115 (new: `--sync` parsing, `has_flag`, the store
  rows, the merge per format with foreign entries, gateway, last run's
  names, clashes, an unchanged rerun, a broken file refused, home path
  rewrite, `shell-init` patterns). `sbx-tools.test.sh` 50, with a fake
  `sbx` whose `exec` runs the command against a fake sandbox home:
  `run codex` mounts, copies a skill, merges Codex TOML keeping sbx's
  comment and gateway, allows the staged host, and a second run drops a
  removed server and skill; `--sync none` mounts an empty folder with no
  `exec`; `SBX_TOOLS_SYNC` sets the parts and a bad value exits 2; a user
  `--skills` wins; a sandbox without the mount prints one line; `--dry-run`
  prints the two `exec` lines; claude's merge keeps `userID` and the
  gateway; `shell-init` checked under bash and zsh, including
  `command sbx run codex` and `sbx run shell`. `sbx-tools-mcp.test.sh` 45.
  `scripts/test --no-sbx`, `cargo fmt --check`, clippy and `pnpm check`
  passed. Docs: CLI reference (`--sync`, `SBX_TOOLS_SYNC`, `shell-init`),
  running-agents and config-sync guides, install, 1Password, templates,
  the landing command index, README, `cli/README.md`, `SKILL.md`,
  `docs/config-sync.md` ("sbx's own agents: `sbx exec`").

- [x] **15.6** (plan step 6) Delegation. `sbx-tools mcp` makes every
  delegated sandbox with `run::prepare` (staging mounts, mise kit,
  1Password token, `--skills off` for claude, codex, cursor and opencode)
  and `--static-mcp none`, then runs `run::sync_into` before the task, so
  every delegated agent gets the user's skills, subagents and MCP servers
  for it; a server that runs `sbx-tools` is never staged. `Create` and
  `create_builtin` are gone. The `delegate` description and the server
  instructions say so.

  *Result:* `sbx-tools-mcp.test.sh` 46: a delegated codex sandbox is
  created with both staging mounts, its skill is copied and its Codex
  servers merged next to the gateway (the `sbx-tools` server left out),
  and the sync runs before the task; every sbx agent's delegated sandbox
  has the kit and the config mount; the loop guard, workspace and
  token tests pass unchanged (the fake `sbx` now runs `exec NAME sh -c`
  against a fake sandbox home). Rust tests 115. `scripts/test --no-sbx`,
  `cargo fmt --check`, clippy and `pnpm check` passed. Docs: delegation
  guide and the MCP tools reference.

- [x] **15.7** (plan step 7) Supported agents page and checks. New
  Starlight page `reference/agents.md` (first in the Reference sidebar):
  one table of where each agent's skills, subagents, MCP file and key, and
  rules come from, with each path marked as checked in step 0 or "not
  checked", and one of how each sandbox is made (sbx's skills store and
  `--skills off`, `--with-credentials`, notes for codex, cursor, devin,
  kiro, opencode and shell). The README has a "Supported agents" section
  naming every agent. `check-docs.mjs` reads `TEMPLATES` (`stage.rs`) and
  `BUILTIN_AGENTS` (`init.rs`) and fails when a table on the page whose
  first column is "Agent" misses one, has it twice or has a row for an
  unknown name, or when the README section misses one. A Rust test in
  `agents.rs` reads the page and compares its skills, subagents, MCP and
  rules code spans, its "comes from", `--skills off` and
  `--with-credentials` columns with `AGENTS`. `website.yml`,
  `docs/release-workflow.md` and `AGENTS.md` list `init.rs`, `stage.rs`
  and `agents.rs`.

  *Result:* `pnpm check` passed on the tree. In a scratch copy of the
  repo (no `.git`, `node_modules` linked) with `"fakeagent"` added to
  `BUILTIN_AGENTS`, `pnpm check` failed with three lines: no row for it in
  either table, and not in the README section. `check-docs.mjs --root`
  on scratch copies also failed for a README list missing `kiro` and for
  an extra `ghost` row. The Rust test failed on a changed subagent path
  and on a removed `--skills off`, and passed again once restored. Rust
  tests 116. `cargo fmt --check` and clippy passed. Only `cargo test` runs
  the path test, so a change to the page alone needs `scripts/test`
  (noted in `docs/release-workflow.md`).

- [x] **15.8** (plan step 8) Agent-agnostic docs. Every inventory doc now
  leads with "sbx-tools runs any sbx agent with your skills, subagents, MCP
  servers and toolchain; it also ships two extra agents, omp and agy, as
  templates", with claude and codex as the first examples and omp and agy
  after them: `README.md` (new "Supported agents" section, an "MCP
  servers" section for every agent instead of Claude's, the `sbx rm` once
  note, why `sbxenv.yaml` only adds kits for sbx's agents, which agents
  load sbx's MCP gateway), `cli/README.md`, the skill, `site.ts` (lead,
  command index, the before/after diff and the secrets diagram), every
  Starlight page (index, quick start, install, running agents, config
  sync, delegation, projects, mise kit, 1Password, CLI, MCP tools,
  sbxenv, templates), `docs/config-sync.md`, `docs/README.md`, `AGENTS.md`,
  `run` and `init` help and the crate doc in `main.rs`, a comment in
  `mcp.rs`, and `sbx-tools setup`'s closing line and rc comment
  (`sbx run claude (or codex, omp, any sbx agent)`; the rc marker is
  unchanged, so existing rc files aren't rewritten). `SBX_CLAUDE_KIT` is
  documented as `SBX_<AGENT>_KIT`, which `run.rs` already reads for every
  agent. Plain sbx examples use `command sbx run`, since `sbx run AGENT`
  now goes through the hook for every agent but `shell`.
  `docs/references.md` lists the agents page, MCP gateway and each agent's
  config docs (HTTP 200 on 2026-12-15).

  *Result:* `pnpm check` and `pnpm build` passed (18 pages, every
  in-site anchor resolves), `scripts/test --no-sbx` passed (Rust tests,
  50 shell tests), `cargo fmt --check` and clippy passed. `grep -rn "omp,
  agy and claude"` over the inventory returns only history rows in
  `docs/plan.md`, the plan's own description of the old docs, and the
  `--with-credentials` refusal message pinned in `agents.rs`.

- [x] **15.9** (plan step 9) Real sandboxes, sbx v0.56.0, with the CLI
  built from the branch. `sbx-tools run AGENT --name verify-AGENT` ran
  from an empty workspace with `SBX_BIN` set to a wrapper that passes
  every call to sbx but skips `sbx run` (the attach), so create, the host
  allowlist, `sbx exec` copy and MCP merge ran for real, non-interactively.
  Throwaway sandboxes `verify-claude`, `verify-codex`, `verify-opencode`.

  *Result:*
  - **claude:** 296 skill folders in `~/.claude/skills` and 17 subagents in
    `~/.claude/agents`, as staged; `~/.claude/skills` writable (made with
    `--skills off`). The init event of
    `claude -p --output-format stream-json --verbose` (first line only)
    lists 22 agents including the host's and 331 skills, and MCP servers
    `context7`, `rea` (stdio `npx`) and `mcp-gateway` connected; `polar`,
    `polar-sandbox`, `posthog` and `sealcord` wait for an OAuth host
    approval (`sbx policy approval ls`), as documented; `claude mcp list`
    shows the same, next to sbx's claude.ai connectors. Five MCP hosts
    were allowed for the sandbox only. Under `sh -c` (`sbx exec NAME sh`)
    `npx` is not on PATH (mise's shims come through `BASH_ENV`), but
    claude itself and bash find it.
  - **Pruning:** a throwaway skill added to the host `~/.claude/skills`
    was copied in (and listed in `~/.sbx-tools/managed`); after removing
    it on the host (folder listing and mtime restored) the next run
    removed it from the sandbox, which went back to 296 entries.
  - **codex:** 296 skills in `~/.agents/skills`, the host's
    `~/.codex/skills` and `~/.codex/agents` copied, `~/.codex/skills`
    writable. `config.toml` kept sbx's comments, `model_provider`, its
    `[projects]` entry and `[mcp_servers.mcp-gateway]`, and gained
    `buffer`, `context7`, `posthog`, `rea`, `sealcord` and `shadcn`;
    `codex mcp list` lists all seven. A second run left the file
    untouched (same hash and mtime). Host servers that run a macOS app
    (`computer-use`, `node_repl`) stayed on the host with the
    `sbx mcp add` pointer.
  - **opencode:** the merge wrote the `mcp.NAME` form sbx's file uses
    (`command` as one array, `environment`), `~/.config/opencode/skills`
    writable. `opencode mcp list` said "No MCP servers configured" for
    the first seconds after the service started (also with only sbx's
    gateway in the file), then listed the gateway, `context7`, `rea`,
    `browser`, `playwright` and `next-devtools` connected and `posthog`
    needing sign-in; the agents page and running-agents guide say so.
  - No code bug found. Cosmetic: a server whose only header or env value
    was a secret keeps an empty `http_headers = {}` / `env = {}`, which
    both agents accept. `scripts/test --no-sbx`, `cargo fmt --check`,
    clippy and `pnpm check` passed (Rust tests 116). All `verify-*`
    sandboxes, their staging folders and the scratch files were removed.

- [x] **15.10** (plan step 10) Release, local part. `cli/Cargo.toml` and
  `cli/Cargo.lock` say 1.20.0 (`sbx-tools --version` prints it). No other
  file carries the CLI version: `install.sh` and the README's mise command
  read the newest `cli-v*` release, the skill is installed from the
  release tag, and the tests don't pin it. The `omp` and `agy` images need
  nothing locally: `release.yml` gives each the next minor version when
  the `shared/` change (`sbx-config-sync`, `sbx-launch`, already copied
  into both templates by `scripts/sync-shared`) reaches `main`; the mise
  kit is unchanged. `cli-release.yml` writes the GitHub release notes from
  `git log`, so the notes below are a draft for the PR body.

  *Result:* `scripts/test --no-sbx` passed (116 Rust tests;
  `sbx-tools.test.sh` 50, `sbx-tools-mcp.test.sh` 46,
  `sbx-config-sync.test.sh` 22), `cargo fmt --check` and
  `cargo clippy --all-targets -- -D warnings` passed,
  `cargo publish --dry-run --locked` packaged and built 1.20.0 (the
  embedded `sbx-config-sync.sh` is inside `cli/`), and `pnpm check` and
  `pnpm build` (18 pages) passed. Not pushed, tagged or released: that
  waits for the owner.

  Release notes draft (sbx-tools 1.20.0, with omp and agy images):

  > **Every agent brings your host config.** `sbx-tools run AGENT` now
  > copies each agent's own skills, subagents and MCP servers into its
  > sandbox, for every agent sbx ships (claude, codex, copilot, cursor,
  > devin, docker-agent, droid, kiro, opencode) as well as omp and agy;
  > `shell` has nothing to bring. MCP servers are merged into the agent's
  > own MCP file in its own format (JSON, Codex TOML, opencode), keeping
  > sbx's `mcp-gateway` and anything else already there; a skill removed
  > on the host is removed from the sandbox on the next run. The
  > supported-agents page lists where each agent's config comes from.
  >
  > - **Choose what to bring:** `--sync LIST` takes a comma list of
  >   `skills`, `agents`, `mcp` and `rules` (default
  >   `skills,agents,mcp`); `--no-sync` is `--sync none`;
  >   `SBX_TOOLS_SYNC` sets the default. `rules` adds your rules file as
  >   a marked block, so sbx's own guidance stays.
  > - **Skills folders:** new claude, codex, cursor and opencode sandboxes
  >   are made with `sbx create --skills off` when skills are synced, so
  >   your skills land in the agent's folder instead of sbx's read-only
  >   skills store. Pass your own `--skills` to keep the store.
  > - **`sbx run AGENT` after setup:** the shell hook now routes every
  >   agent but `shell` through sbx-tools (it was omp, agy and claude).
  >   `command sbx run AGENT` is plain sbx. Open a new shell after
  >   upgrading to load the new hook.
  > - **`sbx rm` once:** a sandbox made by plain `sbx run AGENT`, or by
  >   sbx-tools 1.18 or 1.19 for an agent other than omp, agy and claude,
  >   has no staging mount; sbx-tools says so in one line. `sbx rm NAME`,
  >   then run again.
  > - **claude:** local MCP servers that run `npx`, `uvx`, `bunx`, `node`,
  >   `python3`, `uv` or `bun` now come along with the remote ones (the
  >   mise kit has those programs); others stay on the host, with the
  >   `sbx mcp add` command that serves one through sbx's gateway.
  > - **Fix:** `--with-credentials` for claude no longer copies agy's
  >   token files into the claude sandbox.
  > - **Delegation:** agents started by `sbx-tools mcp` get the same
  >   sandbox `sbx-tools run` makes: your host config for that agent, the
  >   mise kit and the 1Password token, still with `--static-mcp none`
  >   and never a server that runs `sbx-tools`.
  > - **opencode:** its background service caches its config; after a run
  >   that changed your MCP servers, `sbx exec NAME opencode service
  >   restart`. Right after it starts, `opencode mcp list` can show no
  >   servers for a few seconds.
  > - **cursor:** a newly added MCP server loads only once approved:
  >   `cursor-agent mcp enable NAME`, or start it with `--approve-mcps`.
  >   sbx-tools prints a note when it adds one.
  > - **Images:** `omp` and `agy` get the new `sbx-config-sync` (POSIX
  >   `sh`; it removes files earlier runs copied that are gone from the
  >   host, and never writes through a link). Files copied before 1.20
  >   stay until you remove them.

### Phase 16: API keys as sbx custom secrets; `op` dropped (D13, CLI 1.21.0)

`op` in the sandbox (phase 13) needs the real service account token:
`op` decrypts on the machine it runs on, so no proxy can stand in for it,
and the agent (or a dependency's install script, or a prompt-injected
instruction) can read the token and every secret it reaches. The owner
dropped it and chose sbx's custom secrets, which keep each key on the
host. 1Password Connect would also keep the token on the host but adds two
containers; varlock's broker does what custom secrets do with more setup.
Both were rejected.

| Question | Decision |
| --- | --- |
| Token | `sbx-tools run` and the delegation server never add `-e OP_SERVICE_ACCOUNT_TOKEN`, whatever their environment holds. `run::op_token_flags` and its helpers are gone; a `-e` the user passes still goes to `sbx create` like any other flag |
| `--no-op-token` | Still parsed, so old scripts and aliases work; ignored, with one stderr line pointing at the secrets guide. Not in `--help`; the CLI reference lists it as ignored (`check-docs.mjs` takes every flag `run.rs` parses) |
| Existing sandboxes | Keep a token they were created with until removed; the guide says to `sbx rm` them and revoke the service account |
| mise kit | `1password-cli` removed from the on-demand tools, and the 1Password hosts (`app-updates.agilebits.com`, `cache.agilebits.com`, `*.1password.*`, `*.1passwordservices.com`, `*.1passwordusercontent.*`) from its network policy; nothing else used them. The image is unchanged (the tool was lazy) |
| Docs | `docs/1password.md` and the site's 1Password guide replaced by `docs/secrets.md` and `/docs/guides/secrets/`; `/docs/guides/1password/` redirects there (an Astro `redirects` entry: a meta-refresh page on a static build). `1password-in-sandbox-plan.md` is marked superseded |
| Skill | No `op`: keys arrive as placeholders and work for the hosts they are set for; agents never ask for a raw key, and ask the user to add a custom secret when one is missing |

- [x] **16.0** Check custom secrets on sbx v0.56.0 (the owner, 2026-12-15).

  *Result:* `sbx secret set-custom --host api.hetzner.cloud --env
  HCLOUD_TOKEN --ref 'op://<vault>/<item>/credential'` works: in the
  sandbox, `curl -H "Authorization: Bearer $HCLOUD_TOKEN"
  https://api.hetzner.cloud/v1/servers` returned 200 with the server
  list, and a bogus token got 401. The host's own `op` resolves the
  reference; the sandbox only ever sees the `sbx-cs-…` placeholder.
  Findings:
  - **Network policy.** The host must be allowed (`sbx policy allow
    network 'api.hetzner.cloud:443'`); otherwise the request is held with
    "Approval required". That is most likely why the old guide said the
    swap "didn't work" on v0.56.0; that note was wrong and is gone.
  - **When the variable appears.** The `--env` placeholder is set only in
    sandboxes created after the secret exists; a restart doesn't add it.
    The swap itself works for a secret added later (use the placeholder
    value directly, or recreate the sandbox). A secret without
    `--sandbox` applies to every sandbox.
  - **Headers only.** The proxy swaps the value in HTTP request headers
    (sbx's default list, or `--header`). Database passwords over TCP, SSH
    keys and files aren't covered; agents can't get those, and the user
    runs those tasks on the host.

- [x] **16.1** Code, kit, docs, website and skill.

  *Result:* the Rust test `accepts_and_ignores_no_op_token` and the shell
  tests `test_run_never_passes_an_op_token`,
  `test_run_dry_run_has_no_op_token_flag`,
  `test_run_no_op_token_is_ignored_with_a_note` (one note, no flag passed
  on), `test_run_without_no_op_token_prints_no_note`,
  `test_run_existing_sandbox_gets_no_op_token_note` and
  `test_delegate_never_passes_the_servers_op_token` (omp and codex
  sandboxes) run with a dummy token set and check it is in no sbx call or
  output; they failed on 1.20.0 and pass now. `grep -rIn -i
  '1password\|agilebits' kits templates shared` finds nothing. CLI
  version 1.21.0 (`cli/Cargo.toml`, `cli/Cargo.lock`). Not checked end to
  end here: no sandbox was created and no secret or policy was changed.

  Release notes draft (sbx-tools 1.21.0, with the mise kit):

  > **API keys without `op` in the sandbox.** sbx-tools no longer passes a
  > 1Password service account token (`OP_SERVICE_ACCOUNT_TOKEN`) into
  > sandboxes, and the mise kit no longer installs `op` or allows the
  > 1Password hosts. `op` needs the real token in the sandbox, where an
  > agent could read it and every secret it reaches. Give agents API keys
  > as sbx custom secrets instead: the key stays on the host, the sandbox
  > sees a placeholder, and sbx's proxy puts the real value in the request
  > headers. New guide: https://sbxtools.dev/docs/guides/secrets/
  >
  > ```console
  > $ sbx secret set-custom --host api.hetzner.cloud --env HCLOUD_TOKEN --ref 'op://Agents/Hetzner/credential'
  > $ sbx policy allow network 'api.hetzner.cloud:443'
  > ```
  >
  > - **`--no-op-token`** is still accepted, so scripts keep working. It
  >   does nothing now and prints a note.
  > - **Existing sandboxes** keep a token they were created with until you
  >   `sbx rm` them. Revoke the service account if you no longer need it.
  > - **Delegation:** sandboxes `sbx-tools mcp` creates get no token either.
  > - **Only HTTP headers** are covered: database passwords, SSH keys and
  >   files stay on the host.

### Phase 17: `sbx exec` into an omp or agy sandbox

`sbx exec NAME omp` ran the bare binary: the setup omp needs lives in the
entrypoint, `sbx-launch`, which `sbx exec` doesn't run.

| Question | Decision |
| --- | --- |
| Where the setup comes from | `omp` and `agy` on `PATH` (`/usr/local/bin`) are links to `shared/bin/sbx-agent`; the real binaries move to `/usr/local/libexec/sbx-tools/`. `sbx-agent` runs `sbx-launch NAME ARGS` unless `SBX_LAUNCHED` is set, then the real binary. Links rather than a shim per agent: one script, and each template links only the agents it installs (`command -v omp` stays false in the agy template) |
| Recursion | `sbx-launch` exports `SBX_LAUNCHED=1` before its own `omp auth import/export` and the agent, so they reach the real binary; a `sbx-launch` started with it set only runs its command |
| Config sync | `sbx-agent` sets `SBX_LAUNCH_SYNC=once`: skip the sync when one already ran since this boot (`/proc/sys/kernel/random/boot_id`, recorded in `/tmp/sbx-launch-<uid>/synced` after a sync that exits 0 or 3). The entrypoint keeps `always`, so a re-attach after `sbx-tools run` re-staged still picks it up |
| Sessions side by side | `flock` (util-linux, already in the base) on `/tmp/sbx-launch-<uid>/lock` around sync, gateway and restore (fd 9) and around each save (fd 8). Two concurrent `sbx-config-sync` runs share `~/.sbx-tools/managed.new`, and two `save_omp` runs share `omp-auth.json.tmp`, so without it a sync could delete synced files and a save could store a half-written export. No second "no-op" saver: both savers copy the same files |
| Delegation (`mcp.rs`) | Unchanged: `sbx-launch omp -p TASK` works with old and new images |
| Images | No new package; the links ride in each agent's layer, so sizes don't change |

- [x] **17.1** Reproduce, fix, test (2026-12-15, sbx v0.56.0).

  *Result:* reproduced in a sandbox built from the local `templates/omp`
  on `main` (made with `sbx create` and the `sbx-tools run --dry-run`
  staging, auth store on a scratch `--mount`): `sbx exec NAME omp
  --version` printed `omp/19.6.1`, but `sbx exec NAME omp -p "…"` printed
  "No default model selected. Use /login, set an API key environment
  variable, …"; the exec env had `SBX_CRED_ANTHROPIC_MODE=none` and no
  `ANTHROPIC_*`, `~/.omp/agent` held only `SANDBOX.md`, no `mcp.json`, no
  `~/.gemini`, while the proxy answered 200 to the subscription
  placeholder. `sbx exec NAME sbx-launch omp -p` answered. With the fix,
  in a new sandbox: the first `sbx exec NAME omp --version` took 6.5 s
  (sync of 6,171 staged files), the second 0.5 s; `omp -p` answered
  "pong"; `~/.omp/agent/mcp.json` had 22 servers with `sbx-gateway`; a
  token in the auth store was restored to `~/.gemini`; an exec `omp -p`
  run while an `sbx-launch omp -p` session was busy saw
  `ANTHROPIC_OAUTH_TOKEN=sk-ant-oat01-proxy-managed`, `SBX_LAUNCHED=1`,
  `SBX_LAUNCH_SYNC=once`, and both finished; an `sbx exec -it NAME omp`
  TUI opened on Opus with the MCP servers connected. In an agy sandbox,
  `sbx exec NAME agy --version` ran through `sbx-launch` and registered
  `sbx-gateway`. Tests: `tests/sbx-agent.test.sh` (new) and five new
  cases in `tests/sbx-launch.test.sh`; the concurrency case needs a real
  `flock` (it passed in the sandbox, failed there with the lock removed,
  and is skipped on macOS).

- [x] **17.2** Review follow-ups.

  *Result:* the programs `sbx-launch` runs before the agent and in saves
  (`sbx-config-sync`, `omp auth import/export`, `curl`, `jq`, `mktemp`,
  `cp`) run with fds 8 and 9 closed, so one that leaves a process behind
  can't hold the lock for later launches, and (all but `cp`) with stdin
  from `/dev/null`, so `cat f | sbx exec -i NAME omp -p ...` reaches omp
  (before, `sbx-config-sync` and `omp auth import` could read it, and
  `omp auth import` ran inside a loop reading the auth-files list). Tests
  `test_children_do_not_inherit_the_lock_fds`,
  `test_piped_stdin_reaches_the_agent` and
  `test_piped_stdin_reaches_the_agent_through_the_shim` fail on 17.1 and
  pass now; `test_lingering_child_does_not_hold_the_lock` needs a real
  `flock`. Docs: `sbx exec NAME omp|agy` needs a sandbox made from omp or
  agy 1.7.0 or later; older ones use `sbx exec -it NAME sbx-launch omp`;
  `SBX_LAUNCH_SYNC=always` forces a config copy from an exec.

### Phase 18: delegation on by default (CLI 1.22.0)

Plan: [delegation-plan.md](delegation-plan.md), Phase 1 (DL1 to DL5);
probe results in its Phase 0.

- Every sandbox `sbx-tools run` creates gets its own registration of the
  delegation server, `sbx-tools-<sandbox>` running
  `sbx-tools mcp --caller <sandbox>` (`delegation_reg.rs`), added before
  `sbx create` and loaded with `--static-mcp sbx-tools-<sandbox>`. A static
  set also stops the agent from loading other registrations itself (P1).
  Skipped for `shell`, `--no-delegate`, `SBX_TOOLS_DELEGATE=0`,
  `--static-mcp none` and `--static-mcp sbx-tools` (two delegation servers
  hide each other's tools, P2). On re-attach a sandbox made before gets its
  registration and `sbx mcp load`, once.
- `--caller` (hidden): the server reads the caller's workspaces with
  `sbx inspect` (retrying 10 s while the sandbox is being made), defaults
  `workspace` to the primary one, allows its writable ones, and takes
  `"scratch"` for the scratch folder.
- `sbx-tools mcp refresh` (and so `setup`) removes a sandbox's registration
  once the sandbox is gone (`sbx mcp rm --force`), and loads a sandbox's
  registration again after registering it again.
- Limits are host-wide: `running.json` and `delegations.json` under an
  `flock` on `state.lock`; 4 running tasks and 12 delegated sandboxes on
  the host, whichever server started them.
- `delegate` waits up to `wait_seconds` (default 30, max 40) and returns
  the answer when the run ends by then; the start happens in order with the
  other requests (`mcp_common::Reply::Later`), the wait off the main loop.
  `instructions` and the `delegate` description name trigger phrases and
  the caller's workspace.
- Docs: the delegation guide leads with "how it's set up" and moves
  `sbx mcp add` to "plain sbx and old sandboxes"; CLI and MCP references,
  README, SKILL.md, site.ts, config-sync.md.

### Phase 19: the `claude-acp` and `codex-acp` templates (CLI 1.23.0)

Plan: [delegation-plan.md](delegation-plan.md), Phase 3 (DL19, DL23).

- Two workload templates on the shared base: `claude-acp` (claude-agent-acp
  0.118.1's archive, adapter and Claude Code, pinned by digest) and
  `codex-acp` (the codex 0.178.0 package, codex-acp 2.16.1 compiled with
  `bun build --compile` from its pinned commit). 225 and 249 MB compressed,
  budgets 270 and 300 MB. Design: [templates/claude-acp.md](templates/claude-acp.md),
  [templates/codex-acp.md](templates/codex-acp.md).
- `sbx-launch` sets up Claude Code and Codex as sbx's own images do: the
  proxy's sentinel credentials, trust, approvals off, the `sbx-gateway`
  MCP entry.
- CLI: rows `claude-acp` and `codex-acp` (claude's and codex's paths, the
  template's image), `stage::TEMPLATES`, `init`, `shell-init`.
- `acp-watch.yml` and `scripts/acp-watch`: one PR per upstream release
  (claude-agent-acp, Codex, codex-acp), auto-merged when `ci-ok` passes.
  `ci.yml` runs on every PR with a `changes` job, an offline `--version`
  smoke test for the ACP images and the always-reporting `ci-ok`;
  `release.yml` releases both images and names the upstream versions.
- Docs: the two design docs, release-workflow.md, image-size.md,
  config-sync.md, the templates, agents, releases and index pages, README,
  SKILL.md, AGENTS.md.

### Phase 20: delegated agents over ACP (CLI 1.24.0)

Plan: [delegation-plan.md](delegation-plan.md), Phase 4 (DL17, DL18, DL20,
DL21).

- `cli/src/acp.rs`: a hand-written ACP v1 client (JSON-RPC lines over the
  `sbx exec -i` pipe, threads, no async runtime): `initialize` with no
  `fs` or `terminal`, `session/new`, `session/load`, `session/prompt`,
  `session/cancel`; messages assembled by `messageId` (a full message
  replaces its chunks); permission answers by sandbox (DL18); every other
  agent request refused; lines over 4 MiB, invalid JSON and non-JSON-RPC
  end the run.
- `AGENTS` rows gain an ACP command, `acp_checked` and (claude, codex) a
  template. omp, agy, claude, codex and copilot run over ACP; dlg-claude
  and dlg-codex sandboxes come from the `claude-acp` and `codex-acp`
  templates; an old sbx-image sandbox, or an ACP command that exits before
  it speaks, runs the headless command.
- The run log is a transcript, the raw messages go to
  `<name>.acp.jsonl` (10 MB cap); `delegate` gains `follow_up` (the
  session is kept 10 minutes, then loaded again where the agent can).
- End to end with the real sbx: omp, agy, claude and copilot answered and
  answered a follow-up in the same session; codex's session opened and the
  prompt reached ChatGPT (usage limit on the test account).

### Phase 21: chats the user can see (CLI 1.25.0)

Plan: [delegation-plan.md](delegation-plan.md), Phases 5 and 6 (DL6 to
DL15).

- `cli/src/chat.rs`: `sbx-tools run` runs `sbx run` on a pseudo-terminal it
  owns (for omp, agy, claude, codex and copilot, in a terminal; `--no-chat`
  and `SBX_TOOLS_CHAT=0` opt out), with a socket in `~/.cache/sbx-tools/chats`
  (or `/tmp/sbx-tools-<uid>` when that path is too long for one) and a
  registry file. It types a message only after the user's first Enter,
  while keys (3 s) and screen (2 s) are quiet and nothing typed is
  pending, as a sanitised bracketed paste, Enter only after the echo.
- `cli/src/asks.rs` and `mcp.rs`: `delegate` sends a task to an open chat
  the caller may ask (same project, or `--ask NAME`), `answer_delegation`
  on the chat's own server answers it, records under `delegations/asks/`
  refuse cycles and a third hop; `mode` picks auto, chat or headless.
- End to end with real claude and copilot chats: questions both ways, a
  cycle refused, a question held while the user typed.

### Phase 22: live paths with `--live` (CLI 1.26.0)

Plan: [delegation-plan.md](delegation-plan.md), Phase 7 (DL22, P15 to
P17).

- `cli/src/live.rs`: with `sbx-tools run --live` (or `SBX_TOOLS_LIVE=1`) a
  question reaches the open chat through the agent's own path: `claude
  --resume` into a background session the chat attaches to, `codex queue`
  on the open thread, `opencode run --session` on the newest session; the
  relay types it when that fails. Without `--live` nothing changes.
- End to end: claude answered over its path in sbx's image and in
  `claude-acp`; codex (both) and opencode showed the question in the chat,
  their turns stopped at the test host's missing sign-ins.

### Phase 23: a chat opened for the user in Rex (CLI 1.27.0)

Plan: [delegation-plan.md](delegation-plan.md), Phase 8 (DL11).

**Superseded:** removed in CLI 1.34.0 (phase 30). `mode: "chat"` with no open
chat is refused on every host.

- `sbx-tools run --rex` puts `--rex` in the sandbox's registration. On a
  Mac, `mode: "chat"` with no open chat then opens one in a tab of Rex's
  `sbx-tools` session (`sbx-tools run AGENT FOLDER`) and asks it there.
- Every `rex` call passes `rex_allowed`: `ls --json` and new tabs running
  the log pane or `sbx-tools run`, nothing that types into or reads a pane.
- End to end with Rex for Mac: claude opened in a tab, asked, answered.

### Phase 24: `sbx run macos` (CLI 1.28.0)

Plan: [macos-vm-plan.md](macos-vm-plan.md), Phases 0 and 1 (MV1 to MV7).

- Phase 0's fourteen probes ran on an Apple Silicon Mac with Tart 2.43.0
  and Softnet 0.26.0; their results are next to each box in the plan. The
  ones that shaped the code: one mount tag per share (P3), `tart exec`
  hangs while a VM boots (P1), Tart's own two-VM message (P5), Softnet's
  `@host` port rules (P7), and the App Store Connect key swap working for
  `asc`, `notarytool` and `xcodebuild` with no pinning (P8).
- `cli/src/macos/`: `sbx-tools run macos` pulls the pinned
  `macos-tahoe-xcode:27.2` image once, builds and provisions
  `sbx-tools-macos-golden` (`macos/provision.sh`), clones it per folder
  and attaches with `tart exec -i -t` into a login zsh at the workspace's
  host path. The `sbx` shell function routes `run macos`. Only VMs in
  `~/.cache/sbx-tools/macos/vms.json` are touched.
- Found on the real Mac: `tart stop` dropped provisioning's last writes,
  so the auto-login password never reached the disk and every clone
  booted to a locked account. The guest now syncs before every stop.

### Phase 25: tools and config in macOS VMs (CLI 1.29.0)

Plan: [macos-vm-plan.md](macos-vm-plan.md), Phase 2 (MV8 to MV10).

- `macos/agents.mise.toml`: every agent the VM can install, lazily, plus
  `asc`; Homebrew's mise in the image is removed so one mise owns the
  shims (P13).
- The VM gets every installable agent's staged config through a read-only
  share, copied by the same `sbx-config-sync` and MCP merge as sbx's own
  agents (`run::Guest::Tart`); a digest skips unchanged syncs.

### Phase 26: managing macOS VMs (CLI 1.30.0)

Plan: [macos-vm-plan.md](macos-vm-plan.md), Phase 3 (MV3).

- `sbx-tools macos ls|stop|rm|update`; the "macOS VMs" guide, the CLI
  reference, README and SKILL.md.

### Phase 27: macOS VMs behind a proxy (CLI 1.31.0)

Plan: [macos-vm-plan.md](macos-vm-plan.md), Phase 4 (MV16).

- VMs boot with Softnet's default deny; the only host service they reach
  is their own proxy, `sbx-tools macos proxy NAME`, on their gateway,
  which lets through the hosts in the policy (`sbx-tools macos policy
  ls|allow|rm`). One proxy per VM, since each VM has its own gateway.

### Phase 28: App Store Connect key swap in macOS VMs (CLI 1.32.0)

Plan: [macos-vm-plan.md](macos-vm-plan.md), Phase 5 (MV11 to MV13).

- `sbx-tools macos secret set-asc|ls|rm` stores the key IDs and where to
  read the `.p8` (`op read`, a command, a file), never the key. Each VM
  gets a placeholder key and token; its proxy decrypts only App Store
  Connect's hosts, with a host CA limited to them by name constraints, and
  re-signs placeholder tokens with the real key. `asc`, `notarytool` and
  `xcodebuild -allowProvisioningUpdates` work this way, with no Apple key
  in the VM.

### Phase 29: signing and screens for macOS VMs (CLI 1.33.0)

Plan: [macos-vm-plan.md](macos-vm-plan.md), Phase 6 (MV14).

- `sbx run macos --with-signing P12` imports a signing identity into the
  VM's login keychain, opt-in and with a warning. `sbx-tools macos gui
  NAME` restarts a VM with a loopback-only screen and opens it in Screen
  Sharing, for an Apple ID sign-in in Xcode. The docs cover the per-VM
  development certificates Xcode makes and how to revoke them.

### Phase 30: the `rex` kit, and `--rex` dropped (D14, CLI 1.34.0)

Plan: [rex-kit-plan.md](rex-kit-plan.md), Phases 0 to 3. Design:
[kits/rex.md](kits/rex.md).

What the probes found (2026-12-25 and 2026-12-26; P1 to P7 in that plan):

- **The gate tripped, and the owner accepted the risk.** Code in a `claude` or
  `codex` sandbox can list the keys in the host's SSH agent without a prompt.
  sbx forwards it, with or without the kit; signing was not tested. With
  Remote Control off, Rex for Mac refused every open and action. With it on:
  not tested.
- Rex 1.0.1 ignores the device policy file; newer previews read it.
- Rex downloads have fixed URLs with the commit in them, and old preview
  builds still answer. The archive holds only `rex`.
- A Rex shell lacks most of the sandbox's environment, all of which is in
  `/proc/1/environ`. The Rex server sees `/etc/environment`, not
  `/etc/sandbox-persistent.sh`.
- Kits' install hooks run in the order of their full references, not of the
  `--kit` flags.
- After `sbx stop`, Rex brings tabs and panes back with new shells.

What building it found (2026-12-26):

- Rex runs the agent user's **login shell**: `dash` in Docker's `claude` and
  `codex`, `bash` in `omp` and `agy`. While bash reads its profile, `$-` has no
  `s`, so a snippet that waits for `s` never started `omp` or `agy`. The
  tests now run every snippet case in both shells.
- Release notes told people to `sbx run` the mise mixin; for `mise` and `rex`
  they now print `sbx run claude --kit IMAGE`.

Dropping `--rex` (2026-12-26, CLI 1.34.0, Phase 2 of that plan):

- sbx-tools no longer runs `rex`: no panes for delegated runs, and no chat
  opened in a Rex tab. `mode: "chat"` with no open chat is always refused.
- `run` and `mcp` still accept `--rex`, ignore it and print a note, because
  existing registrations carry it. `mcp refresh` leaves it in place; `run --ask`
  registers again without it.
- `sbx-tools init --kit rex` adds the kit (`SBX_REX_KIT` overrides its
  reference). The picker preselects only `mise`.

The docs (Phase 3 of that plan): a guide at `/docs/guides/rex-kit/`
that opens with what the sandbox can do to the Mac, and no page that presents
`--rex` as a feature. Its examples were run against the released kit and
corrected (3.7), and mise's install hook does run before the kit's. The owner
opened a `claude` sandbox made with the released kit in Rex for Mac. Found on
the way: a headless run's log holds the agent's raw output. The pane removed its
control characters; `tail -f` doesn't, and the delegation guide says so.

## Lessons carried over from `sandbox-dev`

`sandbox-dev` was the first attempt: one big image (Homebrew + mise + every
tool) wrapped in a workload kit. It has been retired, and its mise tool list
now lives in [`kits/mise/mise.toml`](../kits/mise/mise.toml). What it taught:

- The kit build frontend takes the **descriptor's arg names**
  (`base_image`), not the Dockerfile's `buildArg` names (`BASE_IMAGE`). A
  wrong name is silently ignored and the default is used.
- A workload's `FROM` does **not** inherit the base kit's network policy.
  Declare every host the agent needs.
- Existing sandboxes keep the kit config they were created with. A new
  release only applies to a sandbox created after it (a new name, or
  `sbx rm` first).
- Homebrew and a full toolchain made the image several GB. Avoid both in a
  final stage.
