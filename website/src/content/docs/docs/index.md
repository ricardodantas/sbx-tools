---
title: Overview
description: What sbx-tools adds to Docker Sandboxes, and where to start.
---

[Docker Sandboxes](https://docs.docker.com/ai/sandboxes/) (`sbx`) run AI
coding agents in isolated microVMs. sbx-tools fills the gaps around it, so a
sandboxed agent works like the one on your machine:

- **Any sbx agent, your setup.** Claude Code, Codex, Copilot and every
  other agent sbx ships start with your skills, subagents and MCP servers
  from your host, with secrets left behind.
- **Your tools are there.** A mise kit gives any agent a ready toolchain that
  follows each project's `.mise.toml`.
- **Two more agents.** Oh My Pi (`omp`) and Google Antigravity (`agy`),
  which sbx doesn't ship yet, as templates.
- **Agents work together.** An agent in one sandbox can hand a task to
  another agent (omp, agy, claude, codex, copilot and the rest of sbx's
  agents) in a sandbox of its own and get the answer back.
- **API keys the agent never sees.** With sbx's
  [custom secrets](/docs/guides/secrets/), CLIs such as `hcloud` use your
  keys while the sandbox only holds a placeholder.
- **Projects remember their setup.** `sbx-tools init` writes an
  `sbxenv.yaml` with the agent and kits for the project.

After a one-line install, it's the `sbx` you know:

```console
$ cd my-project
$ sbx run claude     # Claude Code, with your skills, subagents and MCP servers
$ sbx run codex      # any sbx agent the same way: codex, cursor, opencode, ...
$ sbx run omp        # Oh My Pi, with your skills, agents and settings
$ sbx run agy        # Google Antigravity, signed in once for every project
$ sbx-tools init     # keep the project's sandbox setup in sbxenv.yaml
```

The first `sbx run` in a folder creates a sandbox named after the agent and
the folder (here `claude-my-project`) and starts the agent in your
terminal; later runs re-attach to it. Any agent sbx ships works the same
way, and so do this project's templates: `omp` for Oh My Pi with your
Claude subscription, `agy` for Google Antigravity, and `claude-acp` and
`codex-acp` for Claude Code and Codex with their ACP adapters.
[Supported agents](/docs/reference/agents/) lists every agent and what it
brings. Add `--dry-run` to see the `sbx` commands first.

## Where to start

- **New here?** [Install](/docs/install/), then the
  [quick start](/docs/quick-start/).
- **Already running agents?** [Running agents](/docs/guides/running-agents/)
  covers every option of `sbx run`.
- **Looking something up?** [Supported agents](/docs/reference/agents/)
  says where each agent's config comes from, the
  [CLI reference](/docs/reference/cli/) lists every command and flag, and [MCP tools](/docs/reference/mcp-tools/) every
  tool the delegation server (`sbx-tools mcp`) gives agents.

## What's in the box

| Name | Type | What it does |
| --- | --- | --- |
| `mise` | kit (mixin) | Adds mise and a baked toolchain to any sandbox. See [the mise kit](/docs/guides/mise-kit/). |
| `rex` | kit (mixin) | Makes a sandbox a host you can open in the Rex terminal app. Opt-in. See [the Rex kit](/docs/guides/rex-kit/), which starts with the risks. |
| `omp` | template (workload) | Runs Oh My Pi, with `agy` installed too, and your host omp and agy config. |
| `agy` | template (workload) | Runs the Google Antigravity CLI with your host agy config. |
| `claude-acp`, `codex-acp` | templates (workload) | Claude Code and Codex with their ACP adapters, which [delegation](/docs/guides/delegation/) drives; your host config as for `claude` and `codex`. |
| `sbx-tools` | CLI | Starts any sbx agent, and this project's templates, with your host config; sets up your shell and `sbx`, writes `sbxenv.yaml` files, and runs a host-side MCP server that lets agents hand tasks to each other. |

A *template* is a **workload kit**: it decides which agent starts. A *kit*
is a **mixin**: an overlay you add with `--kit`. Neither is
`sbx template`. The [templates reference](/docs/reference/templates/) has
the details of each image.
