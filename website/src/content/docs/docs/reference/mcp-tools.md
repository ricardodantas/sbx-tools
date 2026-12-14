---
title: MCP tools
description: Every tool the delegation and 1Password servers give sandboxed agents.
---

Both servers run on the host and reach sandboxes through sbx's MCP gateway.
Agents pick the tools themselves; you ask in plain words.

## Delegation (mcp)

Set up in [Delegation](/docs/guides/delegation/). Any agent that loads sbx's
MCP gateway can call these tools; the task always goes to omp or agy (see
[Which agents](/docs/guides/delegation/#which-agents)).

| Tool | What it does |
| --- | --- |
| `delegate` | Start a task with omp or agy in its own sandbox: `agent` (`omp` or `agy`; any other value is rejected), `task`, an optional `workspace` inside an `--allow-root` folder (or an empty scratch folder), `model` and `timeout_minutes` (default 20). Returns at once with the run's name |
| `delegation_result` | Wait up to `wait_seconds` (default 25) for the agent's final answer; while it still works, return its latest output |
| `list_delegations` | List the sandboxes this server started, with their agent and workspace |
| `remove_delegation` | Remove a sandbox this server started |

## 1Password (op-mcp)

Set up in [1Password for agents](/docs/guides/1password/). **No tool returns
a secret value**: not the lists, not the descriptions, not the write tools
(they return references and names), and not errors.

| Tool | What it does | Available |
| --- | --- | --- |
| `op_list_vaults` | List the vaults it may use, with IDs, and which it may write to | always |
| `op_list_items` | List items in a vault: title, ID, category, tags. No values | always |
| `op_describe_item` | Show an item's fields: label, type, section and `op://` reference. No values | always |
| `op_list_environments` | List the 1Password Environments it may use | always (needs the CLI beta) |
| `op_describe_environment` | List an Environment's variable names. No values | always (needs the CLI beta) |
| `op_create_item` | Create an item; any field can be a random value the agent never sees | with `--write-vault` |
| `op_update_item` | Change one field of an item, or set it to a new random value | with `--write-vault` |
| `op_create_environment` | Create an Environment | with `--allow-create-environment` |
| `op_set_environment_variable` | Add or change a variable, or set it to a random value | with `--write-environment`, or in an Environment it created |

Write tools are only listed when they're turned on. Nothing can be deleted.
