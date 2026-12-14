---
title: Quick start
description: From install to an agent running in a sandbox, in three steps.
---

1. **Install sbx-tools.** It also runs `sbx-tools setup`, which loads the
   `sbx run` hook in your shell and allows the sbx-tools images.

   ```console
   $ curl -fsSL https://raw.githubusercontent.com/ricardodantas/sbx-tools/main/install.sh | sh
   ```

2. **Open a new terminal**, so your shell loads the hook.

3. **Start an agent from a project folder.**

   ```console
   $ cd my-project
   $ sbx run claude     # or omp, agy
   ```

The first run creates a sandbox called `<agent>-<folder>` (here
`claude-my-project`), copies in your host config and starts the agent. Run
the same command tomorrow and you're back in the same sandbox, with any host
config you changed since copied in again.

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
- Let an agent hand work to omp or agy:
  [Delegation](/docs/guides/delegation/).
