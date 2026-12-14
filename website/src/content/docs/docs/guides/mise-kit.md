---
title: The mise kit
description: Give any sandboxed agent a ready toolchain that follows the project's .mise.toml.
---

The `mise` kit is a mixin that adds [mise](https://mise.jdx.dev) and a small
baked toolchain to any sandbox. `sbx run omp` and `sbx run agy` add it by
default; for other agents, add it with `--kit`:

```console
$ sbx run claude --kit ghcr.io/ricardodantas/sbx-tools/mise:1
$ sbx run omp --no-mise          # leave it out
$ sbx run claude --kit ghcr.io/ricardodantas/sbx-tools/mise:1 --kit-arg mise.writeProjectConfig=false
```

## What's in it

**Baked into the image**, used in most sessions: `node`, `pnpm`, `bun`,
`python`, `uv`, `go`, `gh`, `ripgrep`, `fd`, `fzf` and `just`, at pinned
versions.

**On demand**, installed the first time you run one of their commands:
`ruby`, `rust`, `terraform`, `opentofu`, `tflint`, `gcloud`, `supabase`,
`sentry-cli`, `sops`, `helm`, `hcloud`, `rtk`, `vhs`, `oxipng`, `zoxide`,
`varlock`, `gplay` and `bunny`. They install into a cache shared by every
sandbox that uses the kit and kept after `sbx rm`, so each one downloads
once per machine. Edit the list in `~/.config/mise/conf.d/sbx-extras.toml`
inside the sandbox.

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
`mise install` and wait when a tool is missing.

## Network

The kit allows the hosts mise and the usual registries need (GitHub,
nodejs.org, npm, PyPI, go.dev, crates.io, rubygems.org, HashiCorp releases
and a few more). A tool that downloads from another host needs
`sbx policy allow network "<host>:443"`.
