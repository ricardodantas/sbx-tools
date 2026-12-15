# Kit: `mise`

A mixin that adds [mise](https://mise.jdx.dev) and a small baked toolchain to
any sandbox. On start it makes sure the project has a mise config and that
the tools it asks for are installed. Other tools install on first use into a
cache shared across sandboxes.

```console
$ sbx run codex --kit ghcr.io/ricardodantas/sbx-tools/mise:1    # any sbx agent
$ sbx run omp                                            # sbx-tools adds it by default
$ sbx run omp --no-mise                                  # ... unless you opt out
$ sbx run omp --kit-arg mise.writeProjectConfig=false
```

## Files

```text
kits/mise/
  mise.yaml                   descriptor: kind mixin
  mise.dockerfile             build stage installs; final stage FROM scratch
  mise.toml                   baked tools, pinned; the system config
  extras.mise.toml            on-demand tools, installed on first use
  project.mise.toml           written to projects with no mise config
  scripts/mise-project-setup  startup hook: project config, install, reshim
  scripts/sbx-mise.sh         puts the mise shims on PATH
```

## How it is built

`mise.dockerfile` follows mise's own Docker cookbook: tools installed with
`mise install --system` go to `/usr/local/share/mise/installs`, which every
user's mise searches without extra settings, while each user keeps a private
`~/.local/share/mise` for what they add later.

- The build stage uses the templates' base (`debian:trixie-slim`, same
  digest), so baked binaries link against the glibc they run on. It adds
  `ca-certificates`, `curl`, `xz-utils` and `libatomic1`.
- mise comes from `jdxcode/mise:2026.12.7`, pinned by digest.
- `mise.toml` becomes `/etc/mise/config.toml`; `extras.mise.toml` and
  `project.mise.toml` go to `/etc/mise/`.
- `mise install --system` and `mise reshim --system` run with an optional
  `github_token` build secret (it avoids GitHub API rate limits). The same
  `RUN` deletes `share/{doc,man,info}`, Python's `test`, `idlelib`,
  `tkinter` and `turtledemo`, `__pycache__`, and Go's `test`, `api`, `doc`
  and `misc`.
- node needs `libatomic.so.1`, so a copy goes to `/usr/local/lib/sbx-mise/`
  for workloads that lack it.
- The final stage is `FROM scratch` and copies only mise,
  `mise-project-setup`, `/usr/local/share/mise`, `/usr/local/lib/sbx-mise`,
  `/etc/mise` and `/etc/profile.d/sbx-mise.sh`.

Size: 267 MB (amd64) and 260 MB (arm64) compressed, budget 350 MB. See
[image-size.md](../image-size.md#budgets).

## Baked vs on-demand

**Baked** (`mise.toml`, 11 tools, used in most sessions):

| Tool | Version | Tool | Version |
| --- | --- | --- | --- |
| `node` | 26.15.0 | `go` | 1.27.5 |
| `pnpm` | 12.29.0 | `gh` | 2.107.0 |
| `bun` | 1.4.5 | `ripgrep` | 16.0.0 |
| `python` | 3.14.11 | `fd` | 10.5.2 |
| `uv` | 0.13.15 | `fzf` | 0.75.0 |
| `just` | 1.59.0 | | |

Bump a version in a PR; each kit release is reproducible.

**On demand** (`extras.mise.toml`, 19 tools, all `version = "latest"`):
`ruby`, `rust`, `terraform`, `opentofu`, `tflint`, `gcloud`, `supabase`,
`sentry-cli`, `sops`, `helm`, `hcloud`, `rtk`, `vhs`, `oxipng`, `zoxide`,
`1password-cli` (`op`, for
[1Password in the sandbox](../1password.md)), and three with an explicit
backend: `github:dmno-dev/varlock`
(`varlock`), `github:PollyGlot/google-play-cli` (`gplay`) and
`npm:@bunny.net/cli` (`bunny`).

Each is a mise [lazy tool](https://mise.jdx.dev/dev-tools/shims.html#lazy-tools):
mise creates only a shim and installs the tool the first time one of its
commands runs. Tools with an explicit backend need `lazy_bins`; registry
tools name their commands themselves (checked for `1password-cli` with
mise 2026.12: the `op` shim appears without `lazy_bins`, and its first run
installs through mise's vfox plugin). `ruby` may
compile from source, which needs build tools the sandbox doesn't have.

On first start, `mise-project-setup` copies the list to
`~/.config/mise/conf.d/sbx-extras.toml`, once, so you can edit it there.
Installs land in `~/.local/share/mise`, which the kit declares as a
`host-mount@1`. sbx backs it with a managed host folder shared by sandboxes
using this kit and kept after `sbx rm`, so each tool downloads once per
machine and never grows the image.

`agy` and `omp` are in neither list: the templates ship them, and two copies
would put two versions on `PATH`.

## What happens on start

An `install` hook, as root, once per sandbox:

1. Appends a line that sources `/etc/profile.d/sbx-mise.sh` to
   `/etc/sandbox-persistent.sh` and `/etc/bash.bashrc` (see
   [Shell setup](#shell-setup)).
2. Copies `libatomic.so.1` into `/usr/local/lib` if the workload lacks it.
3. Makes `~/.local`, `~/.local/share` and `~/.config` owned by `agent`: the
   host mount can leave them root-owned.

A `startup` hook with `background: true` runs `mise-project-setup` as
`agent`, in `$WORKSPACE_DIR`, on every start:

1. Copy the on-demand list to `~/.config/mise/conf.d/sbx-extras.toml` if it
   isn't there yet.
2. If the project has no mise config (`mise.toml`, `.mise.toml`,
   `mise.local.toml`, `.mise.local.toml`, `mise/config.toml`,
   `.mise/config.toml`, `.config/mise.toml`, `.config/mise/config.toml` or
   `.tool-versions`) and `SBX_MISE_WRITE_PROJECT_CONFIG` is `true` (the
   default), copy `/etc/mise/project.mise.toml` to `.mise.toml`. It never
   overwrites.
3. If the project now has a mise config: `mise trust` it and
   `mise install`. Baked tools are found in the system install folder and
   not downloaded again.
4. `mise reshim`, so new and lazy tools appear on `PATH`.

`project.mise.toml` asks for `node = "26"` and `python = "3.14"`, which the
baked versions satisfy, so in a new project step 3 downloads nothing.

Because the hook runs in the background, the agent can start before step 3
finishes. That is fine for baked tools. For a tool still downloading, the
agent-context note tells the agent to run `mise install` and wait.

## Descriptor

`mise.yaml` declares:

- `provides: ["mise"]`.
- Args: `version` (build arg `KIT_VERSION`, set by the release workflow) and
  `writeProjectConfig` (`"true"` or `"false"`, default `"true"`, passed to
  the startup hook as `SBX_MISE_WRITE_PROJECT_CONFIG`). Set it with
  `--kit-arg mise.writeProjectConfig=false`.
- `network-policy@1`, on port 443 unless a port is named:
  - mise and GitHub downloads: `mise.jdx.dev`, `mise-versions.jdx.dev`,
    `github.com`, `api.github.com`, `codeload.github.com`,
    `raw.githubusercontent.com`, `objects.githubusercontent.com`,
    `release-assets.githubusercontent.com`.
  - runtimes and registries: `nodejs.org`, `registry.npmjs.org`, `pypi.org`,
    `files.pythonhosted.org`, `go.dev`, `dl.google.com`,
    `proxy.golang.org`, `sum.golang.org`, `storage.googleapis.com`,
    `static.rust-lang.org`, `index.crates.io`, `static.crates.io`,
    `cache.ruby-lang.org`, `rubygems.org`, `releases.hashicorp.com`.
  - 1Password: the CLI's version list and downloads,
    `app-updates.agilebits.com` and `cache.agilebits.com`, and the hosts
    `op` talks to, from 1Password's
    [ports and domains](https://support.1password.com/ports-domains/):
    `*.1password.com`, `*.1password.eu`, `*.1password.ca`,
    `*.1passwordservices.com`, `*.1passwordusercontent.com`,
    `*.1passwordusercontent.eu`, `*.1passwordusercontent.ca` (`*` matches
    one label).
  - cloud services agents work with:
    - Supabase: `api.supabase.com`, `*.supabase.co`, and Postgres on 5432
      and 6543 at `**.supabase.co` and `*.pooler.supabase.com`;
    - Neon: `console.neon.tech`, `**.neon.tech`, and Postgres on 5432;
    - Hetzner: `api.hetzner.cloud`, `api.hetzner.com`, `dns.hetzner.com`;
    - bunny.net: `api.bunny.net`, `*.bunny.net`, `storage.bunnycdn.com`,
      `**.storage.bunnycdn.com`, `video.bunnycdn.com`;
    - Cloudflare: `api.cloudflare.com`, `dash.cloudflare.com` (wrangler's
      login), `**.r2.cloudflarestorage.com`, `*.workers.dev`;
    - Namecheap: `api.namecheap.com`, `api.sandbox.namecheap.com`.

    `**` matches any number of labels. Postgres rules name their ports; the
    rest are on 443.
- `host-mount@1` at `/home/agent/.local/share/mise`, mode `0755`.
- `lifecycle@1`: the `install` and `startup` hooks above.
- `agent-context@2` (optional): `MISE.md` in `/home/agent/.config/sbx`,
  listing the baked tools and how to add or install more.

A tool whose downloads come from a host not on this list needs
`sbx policy allow network "<host>:443"`.

sbx copies the kit's rules into a sandbox policy when it creates the
sandbox (`sbx policy ls --source kit` shows one per sandbox). A sandbox
made before a kit release keeps the old list, so a host added later shows
up there as "Approval required" until it gets a rule
(`--sandbox NAME`) or the sandbox is recreated. On re-attach, `sbx-tools
run` compares the sandbox's allow rules with `sbx kit inspect` of the
current kit and prints the missing hosts with that command (best effort,
at most 10 seconds, silent on any failure).

## Shell setup

An agent's Bash tool runs non-interactive shells, so `PATH` can't rely on
`.bashrc`, and a mixin is a file overlay, so an `ENV` line in its Dockerfile
never reaches the sandbox. Instead:

- `/etc/profile.d/sbx-mise.sh` puts `~/.local/share/mise/shims` and
  `/usr/local/share/mise/shims` at the front of `PATH`, once.
- The install hook sources it from `/etc/sandbox-persistent.sh`, which
  `BASH_ENV` points at in Docker's templates and in ours, so every agent
  tool call reads it.
- It is also sourced from `/etc/bash.bashrc`, for interactive shells.

## Checked

From the plan (phase 1.5), on Docker's built-in Claude: a project with no
mise config got `.mise.toml` and every baked tool ran from the system shims;
a project with its own `mise.toml` was left untouched and its extra tool
installed; a lazy tool installed in one sandbox was already there in the
next.
