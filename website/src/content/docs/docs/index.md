---
title: Overview
description: What sbx-tools adds to Docker Sandboxes, and where to start.
---

[Docker Sandboxes](https://docs.docker.com/ai/sandboxes/) (`sbx`) run AI
coding agents in isolated microVMs. sbx-tools fills the gaps around it, so a
sandboxed agent works like the one on your machine:

- **Your config comes along.** MCP servers, skills, agents and settings from
  your host, with secrets left behind.
- **Your tools are there.** A mise kit gives any agent a ready toolchain that
  follows each project's `.mise.toml`.
- **More agents.** Templates for Oh My Pi (`omp`) and Google Antigravity
  (`agy`), plus sbx's own Claude Code with your MCP servers.
- **Agents work together.** An agent in one sandbox can hand a task to
  another agent (omp, agy, claude, codex, copilot and the rest of sbx's
  agents) in a sandbox of its own and get the answer back.
- **1Password without revealing secrets.** Agents find secrets by name and
  store new ones through a service account; no secret value and no token
  ever reaches them.
- **Projects remember their setup.** `sbx-tools init` writes an
  `sbxenv.yaml` with the agent and kits for the project.

After a one-line install, it's the `sbx` you know:

```console
$ cd my-project
$ sbx run claude     # Claude Code, with your MCP servers
$ sbx run omp        # Oh My Pi, with your skills, agents and settings
$ sbx run agy        # Google Antigravity, signed in once for every project
$ sbx-tools init     # keep the project's sandbox setup in sbxenv.yaml
```

The first `sbx run` in a folder creates a sandbox named after the agent and
the folder (here `claude-my-project`) and starts the agent in your
terminal; later runs re-attach to it. Use `claude` for Claude Code, `omp`
for Oh My Pi with your Claude subscription, and `agy` for Google
Antigravity. Add `--dry-run` to see the `sbx` commands first.

## Where to start

- **New here?** [Install](/docs/install/), then the
  [quick start](/docs/quick-start/).
- **Already running agents?** [Running agents](/docs/guides/running-agents/)
  covers every option of `sbx run`.
- **Looking something up?** The [CLI reference](/docs/reference/cli/) lists
  every command and flag, and [MCP tools](/docs/reference/mcp-tools/) every
  tool the two MCP servers give agents.

## What's in the box

| Name | Type | What it does |
| --- | --- | --- |
| `mise` | kit (mixin) | Adds mise and a baked toolchain to any sandbox. See [the mise kit](/docs/guides/mise-kit/). |
| `omp` | template (workload) | Runs Oh My Pi, with `agy` installed too, and your host omp and agy config. |
| `agy` | template (workload) | Runs the Google Antigravity CLI with your host agy config. |
| `sbx-tools` | CLI | Starts agents with your host config, sets up your shell and `sbx`, writes `sbxenv.yaml` files, and runs two host-side MCP servers. |

A *template* is a **workload kit**: it decides which agent starts. A *kit*
is a **mixin**: an overlay you add with `--kit`. Neither is
`sbx template`. The [templates reference](/docs/reference/templates/) has
the details of each image.
