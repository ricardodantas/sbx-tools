---
title: Quick start
description: From install to an agent running in a sandbox, in three steps.
---

You need the [`sbx` CLI](https://docs.docker.com/ai/sandboxes/) v0.56 or
later. Then:

1. **Install sbx-tools.** It also runs `sbx-tools setup`, which loads the
   `sbx run` hook in your shell and allows the sbx-tools images.

   ```console
   $ curl -fsSL https://raw.githubusercontent.com/ricardodantas/sbx-tools/main/install.sh | sh
   ```

   It ends with `Done. Open a new terminal`. Other routes (Homebrew, mise,
   Cargo) are in [Install](/docs/install/).

2. **Open a new terminal**, so your shell loads the hook. `type sbx` should
   now say `sbx` is a shell function.

3. **Start an agent from a project folder.** Pick any agent sbx ships
   (`claude`, `codex`, `copilot`, `opencode`, ...) or one of the two
   templates, `omp` (Oh My Pi) and `agy` (Google Antigravity).

   ```console
   $ cd my-project
   $ sbx run claude     # or codex, copilot, omp, any sbx agent
   ```

The first run creates a sandbox called `<agent>-<folder>` (here
`claude-my-project`), copies in your host config and starts the agent in
your terminal. Creating it takes a minute the first time. Run the same
command tomorrow and you're back in the same sandbox, with any host config
you changed since copied in again. `sbx ls` lists your sandboxes.

To see what a run would do before it creates anything:

```console
$ sbx run claude --dry-run
```

It prints the `sbx create` and `sbx run` commands, and the `sbx exec`
lines that copy your config in, instead of running them.

## What came along

- **For every agent but `shell`:** your skills, subagents and MCP servers
  for that agent, from its own folders on your host (`~/.claude` for
  Claude Code, `~/.codex` and `~/.agents/skills` for Codex, and so on).
  MCP servers that can run in the sandbox come along (remote ones, and
  local ones started with `npx`, `uvx` and the like), with their hosts
  allowed in the sandbox's network policy. Your rules file comes too with
  `--sync rules`.
- **For `omp` and `agy`:** their whole config besides, models and settings
  included.
- **For every agent:** the mise kit with node, python, go and friends.
- **Left on the host:** tokens, sign-ins, sessions, history and agent
  databases. [Supported agents](/docs/reference/agents/) lists each
  agent's folders, and [Config sync](/docs/guides/config-sync/) what is
  copied and what never is.

## Next

- Sign in once per agent: see
  [Running agents](/docs/guides/running-agents/#sign-in-once).
- Open a second omp or agy session, or run one task headless, with
  `sbx exec`: see
  [Running agents](/docs/guides/running-agents/#run-omp-or-agy-with-sbx-exec).
- Keep the project's setup in a file:
  [Projects and sbxenv.yaml](/docs/guides/projects/).
- Let an agent hand work to another agent:
  [Delegation](/docs/guides/delegation/).
- Every flag of `sbx run`: [CLI reference](/docs/reference/cli/#sbx-tools-run).
