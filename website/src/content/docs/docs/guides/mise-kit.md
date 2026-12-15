---
title: The mise kit
description: Give any sandboxed agent a ready toolchain that follows the project's .mise.toml.
---

The `mise` kit is a mixin that adds [mise](https://mise.jdx.dev) and a small
baked toolchain to any sandbox. `sbx-tools run AGENT` (and `sbx run AGENT`
after setup, for every agent) adds it by default; for plain sbx
(`command sbx run AGENT`), add it with `--kit`.

| Option | Use it when | Without it |
| --- | --- | --- |
| `--kit ghcr.io/ricardodantas/sbx-tools/mise:1` | The agent isn't started by sbx-tools (`command sbx run codex`, or `sbx env run` without the kit) | Only sandboxes `sbx-tools run` makes get the kit |
| `--no-mise` | You use `sbx run AGENT` and don't want the kit | The kit is added |
| `--kit-arg mise.writeProjectConfig=false` | You don't want a `.mise.toml` added to projects that have none | A `.mise.toml` is written where no mise config exists |
| `SBX_MISE_KIT=REF` | You want another version of the kit with `sbx run AGENT` | `ghcr.io/ricardodantas/sbx-tools/mise:1` |

All of them apply when the sandbox is created. To change them later, remove
the sandbox (`sbx rm NAME`) and run again.

## Examples

### Add it to a sandbox sbx-tools doesn't start

```console
$ command sbx run codex --kit ghcr.io/ricardodantas/sbx-tools/mise:1
```

`command` skips the `sbx run` hook, so this is plain sbx. Don't add `--kit`
to `sbx run AGENT` through the hook or `sbx-tools run`: they already
include the kit.

### Leave it out

```console
$ sbx run omp --no-mise
```

Use it when the project has its own toolchain kit, or the agent only edits
text and needs no runtimes. Without the kit there is no `node`, so stdio MCP
servers that start with `npx` or `node` won't run.

### Don't write a .mise.toml into the project

```console
$ sbx run omp --kit-arg mise.writeProjectConfig=false
$ command sbx run codex --kit ghcr.io/ricardodantas/sbx-tools/mise:1 --kit-arg mise.writeProjectConfig=false
$ sbx env run --kit-arg mise.writeProjectConfig=false
```

Use it in repositories where an extra file would show up in `git status`
for everyone. The baked tools still work; nothing extra is installed for
the project.

### Ask for the project's own tool versions

Commit a mise config to the project. The kit trusts it and runs
`mise install` on every start, so the next sandbox gets the same versions.

```toml
# .mise.toml in the project
[tools]
node = "24"
python = "3.13"
```

A project that already has a `mise.toml` or `.tool-versions` works the
same way; the kit only writes its own `.mise.toml` when none exists.

### Pin the kit to an exact version

```console
$ SBX_MISE_KIT=ghcr.io/ricardodantas/sbx-tools/mise:1.3.0 sbx run omp --name omp-pinned
```

Use a new `--name` (or `sbx rm` first): an existing sandbox keeps the kit
it was created with. The
[releases page](/docs/project/releases/) explains the image tags.

## What's in it

**Baked into the image**, used in most sessions: `node`, `pnpm`, `bun`,
`python`, `uv`, `go`, `gh`, `ripgrep`, `fd`, `fzf` and `just`, at pinned
versions.

**On demand**, installed the first time you run one of their commands:
`ruby`, `rust`, `terraform`, `opentofu`, `tflint`, `gcloud`, `supabase`,
`sentry-cli`, `sops`, `helm`, `hcloud`, `rtk`, `vhs`, `oxipng`, `zoxide`,
`op` (the 1Password CLI; see [1Password in the sandbox](/docs/guides/1password/)),
`varlock`, `gplay` and `bunny`. They install into a cache shared by every
sandbox that uses the kit and kept after `sbx rm`, so each one downloads
once per machine. Edit the list in `~/.config/mise/conf.d/sbx-extras.toml`
inside the sandbox.

To add a tool that isn't on either list, add it to the project's mise
config (as above) so every sandbox gets it, or make it available in this sandbox
only by adding a line under `[tools]` in
`~/.config/mise/conf.d/sbx-extras.toml`; it installs the first time
you run it:

```toml
shellcheck = { version = "latest", lazy = true }
```

`ruby` may compile from source, which needs build tools the sandbox
doesn't have.

## On every start

1. If the project has no mise config, the kit writes a `.mise.toml` asking
   for `node = "26"` and `python = "3.14"`, which the baked tools satisfy.
   It never overwrites. `--kit-arg mise.writeProjectConfig=false` turns
   this off.
2. If the project has a mise config, it trusts it and runs `mise install`.
   Baked tools are found and not downloaded again.
3. It reshims, so new tools are on `PATH`, for interactive shells and for
   the agent's own tool calls.

This runs in the background, so the agent can start before a project's
extra tools finish installing. The kit tells the agent to run
`mise install` and wait when a tool is missing. You can do the same:

```console
$ mise install
```

## Network

The kit allows the hosts mise and the usual registries need (GitHub,
nodejs.org, npm, PyPI, go.dev, crates.io, rubygems.org, HashiCorp releases,
the 1Password CLI's downloads and the hosts `op` talks to, and a few more).
It also allows the APIs of Supabase, Neon, Hetzner, bunny.net, Cloudflare
and Namecheap, and the Postgres hosts of Supabase and Neon (ports 5432 and
6543). A tool that downloads from another host needs a rule, run on the
host:

```console
$ sbx policy allow network "example.com:443" --sandbox omp-myproject
```

A sandbox gets the kit's rules once, when it is created. One created before
a kit release keeps the old list: an agent there gets "Approval required"
for a host the new kit allows. Add the rule as above, or recreate the
sandbox (`sbx rm omp-myproject`, then run again). `sbx policy ls
omp-myproject` lists what it allows. When `sbx-tools run` re-attaches to
such a sandbox, it names the missing hosts and prints the
`sbx policy allow network ... --sandbox` command that adds them.
