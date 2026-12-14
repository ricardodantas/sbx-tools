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

3. **Start an agent from a project folder.** Pick `claude` for Claude
   Code, `omp` for Oh My Pi, or `agy` for Google Antigravity.

   ```console
   $ cd my-project
   $ sbx run claude     # or omp, agy
   ```

The first run creates a sandbox called `<agent>-<folder>` (here
`claude-my-project`), copies in your host config and starts the agent in
your terminal. Creating it takes a minute the first time. Run the same
command tomorrow and you're back in the same sandbox, with any host config
you changed since copied in again. `sbx ls` lists your sandboxes.

To see what a run would do before it creates anything:

```console
$ sbx run omp --dry-run
```

It prints the `sbx create` and `sbx run` commands instead of running them.

## What came along

- **For `omp` and `agy`:** your MCP servers, skills, agents, rules, models
  and settings for those agents, and the mise kit with node, python, go and
  friends.
- **For `claude`:** your user-level remote MCP servers from
  `~/.claude.json`, with their hosts allowed in the sandbox's network
  policy.
- **Left on the host:** tokens, sign-ins, sessions, history and agent
  databases. [Config sync](/docs/guides/config-sync/) lists exactly what is
  copied.

## Next

- Sign in once per agent: see
  [Running agents](/docs/guides/running-agents/#sign-in-once).
- Keep the project's setup in a file:
  [Projects and sbxenv.yaml](/docs/guides/projects/).
- Let an agent hand work to another agent:
  [Delegation](/docs/guides/delegation/).
- Every flag of `sbx run`: [CLI reference](/docs/reference/cli/#sbx-tools-run).
