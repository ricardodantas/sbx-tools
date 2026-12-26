# Docs

Start with the [plan](plan.md). The other pages are its design documents.

| Page | What it covers |
| --- | --- |
| [plan.md](plan.md) | Goals, repo layout, decisions to confirm, phases |
| [image-size.md](image-size.md) | Size rules, budgets, CI size checks |
| [config-sync.md](config-sync.md) | Bringing each agent's host config into its sandbox, for every agent |
| [kits/mise.md](kits/mise.md) | The `mise` kit |
| [kits/rex.md](kits/rex.md) | The `rex` kit: a sandbox as a Rex host, and what that lets the sandbox do |
| [templates/omp.md](templates/omp.md) | The `omp` template |
| [templates/agy.md](templates/agy.md) | The `agy` template |
| [templates/claude-acp.md](templates/claude-acp.md) | The `claude-acp` template: Claude Code with its ACP adapter |
| [templates/codex-acp.md](templates/codex-acp.md) | The `codex-acp` template: Codex with its ACP adapter |
| [release-workflow.md](release-workflow.md) | CI and automatic releases |
| [secrets.md](secrets.md) | API keys for agents: sbx custom secrets, so a sandbox only sees a placeholder |
| [1password-in-sandbox-plan.md](1password-in-sandbox-plan.md) | Plan for 1.17.0: `op` in the sandbox with a service account token (superseded in 1.21.0 by [secrets.md](secrets.md)) |
| [agent-agnostic-plan.md](agent-agnostic-plan.md) | Plan for 1.20.0: agent-agnostic docs, and host skills, subagents and MCP servers for every sbx agent (in progress) |
| [delegation-plan.md](delegation-plan.md) | Plan (its Rex parts, DL11 and Phase 8, superseded by [rex-kit-plan.md](rex-kit-plan.md)): delegation on by default, delegated agents driven over ACP (new `claude-acp` and `codex-acp` templates), and agents that talk in the user's open chats (proposed) |
| [macos-vm-plan.md](macos-vm-plan.md) | Plan: `sbx run macos`, a macOS VM with Tart, agents and `asc` installed on first use with mise, and Xcode sign-in with the key kept on the host (proposed) |
| [rex-kit-plan.md](rex-kit-plan.md) | Plan: a `rex` kit that makes a sandbox a Rex host, and `--rex` dropped from the CLI (kit released; CLI change and docs in progress) |
| [website-plan.md](website-plan.md) | The sbxtools.dev website: decisions, phases (built) |
| [references.md](references.md) | Sources |
