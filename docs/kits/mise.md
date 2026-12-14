# Kit: `mise`

A mixin that adds [mise](https://mise.jdx.dev) and a small baked toolchain to
any sandbox. On start it makes sure the project has a mise config and that
the tools it asks for are installed.

```console
$ sbx run claude --kit ghcr.io/ricardodantas/sbx-mise:1          # Docker's built-in Claude
$ sbx run ghcr.io/ricardodantas/sbx-omp:1 --kit ghcr.io/ricardodantas/sbx-mise:1
```

## Files

```text
kits/mise/
  mise.yaml            descriptor: kind mixin, args, capabilities
  mise.dockerfile      build stage installs; final stage FROM scratch
  mise.toml            baked tool list (moved from sandbox-dev, to be trimmed)
  project.mise.toml    written to projects with no mise config
```

## How it is built

The overlay layout follows mise's own Docker cookbook: tools installed with
`mise install --system` go to `/usr/local/share/mise/installs`, which every
user's mise searches without extra settings, while each user keeps a private
`~/.local/share/mise` for what they add later.

```dockerfile
# kits/mise/mise.dockerfile (sketch)
FROM <base>@sha256:... AS build          # same base as the templates (glibc match)
ARG TARGETARCH
COPY --from=jdxcode/mise:<pinned> /usr/local/bin/mise /out/usr/local/bin/mise
COPY mise.toml /out/etc/mise/config.toml
RUN MISE_SYSTEM_CONFIG_DIR=/out/etc/mise MISE_SYSTEM_DATA_DIR=/out/usr/local/share/mise \
      /out/usr/local/bin/mise install --system \
 && find /out/usr/local/share/mise -name '__pycache__' -prune -exec rm -rf {} + \
 && rm -rf /out/usr/local/share/mise/installs/*/*/share/{doc,man} ...
COPY project.mise.toml /out/etc/mise/project.mise.toml
COPY --chmod=0755 mise-project-setup /out/usr/local/bin/mise-project-setup

FROM scratch
COPY --from=build /out /
```

Exact variables, prune paths and the mise image tag are settled in phase 1;
check them against the current mise docs then. The build stage uses the
templates' base so baked binaries link against the same glibc they run on.

## Baked vs on-demand

Today's `mise.toml` (carried over from `sandbox-dev`) lists about 30 tools.
Baking all of them would mean a multi-GB image, so the list is split:

**Baked** (used in most sessions, small enough):
`node` (LTS), `pnpm`, `bun`, `python` 3.14, `uv`, `go`, `gh`, `ripgrep`, `fd`,
`fzf`, `just`.

**On demand** (installed the first time a project asks, then cached):
`ruby`, `rust`, `terraform`, `opentofu`, `tflint`, `gcloud`, `supabase`,
`sentry-cli`, `sops`, `helm`, `hcloud`, `rtk`, `vhs`, `oxipng`, `zoxide`,
`varlock`, `google-play-cli`, the Bunny.net CLI.

**Removed** from the mise list: `agy` and `oh-my-pi`. The templates ship them,
and two copies would mean two versions on `PATH`.

The on-demand tools install into `~/.local/share/mise`, which the kit declares
as a `host-mount@1`. sbx backs it with a managed host folder that is shared
by sandboxes using this kit and kept after `sbx rm`. Each tool is downloaded
once per machine, and none of them make the image bigger.

`rust` and `gcloud` are the largest; if they turn out to be needed in most
sessions, they can be baked later as separate `sbx-mise-rust` and
`sbx-mise-cloud` mixins, so nobody pays for them by default.

## What happens on start

A `lifecycle@1` `startup` hook with `background: true` runs
`mise-project-setup` in `$WORKSPACE_DIR`:

1. If the project has no mise config (`mise.toml`, `.mise.toml`,
   `mise/config.toml`, `.config/mise.toml` or `.tool-versions`) and the kit
   arg `writeProjectConfig` is `true` (the default), copy
   `/etc/mise/project.mise.toml` to `.mise.toml`. It never overwrites.
2. `mise trust` the project config.
3. `mise install`. Anything already baked is found in the system install
   folder and not downloaded again.
4. `mise reshim`, so new tools appear on `PATH`.

`project.mise.toml` pins the same versions as the baked set, so in a new
project step 3 downloads nothing.

Because the hook runs in the background, the agent can start before step 3
finishes. That is fine for baked tools. For a tool still downloading, the
`agent-context` note below tells the agent to run `mise install` and wait.

## Descriptor (sketch)

```yaml
# syntax=docker/sandbox-kit:3
schemaVersion: "3"
kind: mixin
displayName: mise toolchain
description: mise with a baked toolchain; installs the project's tools on start
sourceUrl: https://github.com/ricardodantas/sbx
version: "${{ kit.args.version }}"
provides: ["mise@${{ kit.args.miseVersion }}"]

args:
  version:            { default: "1.0.0", pattern: '^[0-9]+\.[0-9]+\.[0-9]+.*$' }
  miseVersion:        { default: "<pinned>", buildArg: MISE_VERSION }
  writeProjectConfig: { default: "true", enum: ["true", "false"], env: SBX_MISE_WRITE_PROJECT_CONFIG }

capabilities:
  - type: com.docker.sandbox/network-policy@1
    config:
      runtime:
        allow:
          # mise itself and GitHub release downloads
          - mise.jdx.dev:443
          - mise-versions.jdx.dev:443
          - github.com:443
          - api.github.com:443
          - objects.githubusercontent.com:443
          - release-assets.githubusercontent.com:443
          # runtimes and package registries
          - nodejs.org:443
          - registry.npmjs.org:443
          - pypi.org:443
          - files.pythonhosted.org:443
          - go.dev:443
          - dl.google.com:443
          - proxy.golang.org:443
          - sum.golang.org:443
          - static.rust-lang.org:443
          - index.crates.io:443
          - static.crates.io:443
  - type: com.docker.sandbox/host-mount@1
    config: { path: /home/agent/.local/share/mise, mode: "0755" }
  - type: com.docker.sandbox/lifecycle@1
    config:
      startup:
        - command: [mise-project-setup]
          user: agent
          background: true
          env: [WORKSPACE_DIR, SBX_MISE_WRITE_PROJECT_CONFIG]
          description: Write .mise.toml if missing, then install the project's tools
  - type: com.docker.sandbox/agent-context@2
    optional: true
    config:
      filename: MISE.md
      content: |
        Tools are managed by mise. Add one with `mise use <tool>@<version>`.
        If a command is missing, run `mise install` and wait for it.
```

The `version` pattern, the field order and the context file name follow
Docker's examples; check them with `sbx kit validate` in phase 1.

## Shell setup

The agent's Bash tool runs non-interactive shells, so `PATH` cannot rely on
`.bashrc`. Phase 1 picks one of these, in this order, and keeps the first
that works with Claude, omp and agy:

1. A file the overlay ships, such as `/etc/profile.d/mise.sh`, that puts the
   mise shims on `PATH`, sourced through `BASH_ENV`. A mixin is a file overlay
   and doesn't set image config, so an `ENV` line in the Dockerfile does not
   reach the sandbox. `sbx@1` runs the agent under bash, so `BASH_ENV` is
   read.
2. `eval "$(mise activate bash --shims)"` in that same file.
3. For Docker's built-in Claude: an `install` hook that appends the `PATH`
   line to `/etc/sandbox-persistent.sh`. Docker's claude kit sets
   `CLAUDE_ENV_FILE` to that file, so it is sourced before every Bash tool
   call.

Our templates set `BASH_ENV` themselves, so options 1 and 2 cover them.

## Done when

- In a project with no mise config: `.mise.toml` appears, and `node -v` and
  `python -V` work right away.
- In a project with `rust = "1.9x"` in its config: rust installs once, and a
  second sandbox on the same machine finds it in the cache.
- `writeProjectConfig=false` leaves the project untouched.
- The image is under its budget in [image-size.md](../image-size.md).
