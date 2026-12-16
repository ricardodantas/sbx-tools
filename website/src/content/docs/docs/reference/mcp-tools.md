---
title: MCP tools
description: Every tool the delegation server gives sandboxed agents.
---

The delegation server runs on the host and reaches sandboxes through sbx's
MCP gateway.
Agents pick the tools themselves; you ask in plain words. For each tool
below, "Ask" is a prompt that makes an agent call it, and "Arguments" is
what the agent then sends.

## Delegation (mcp)

Set up in [Delegation](/docs/guides/delegation/). Any agent that loads sbx's
MCP gateway can call these tools; the task goes to any of sbx's agents or
the omp and agy templates (see
[Which agents](/docs/guides/delegation/#which-agents)).

| Tool | What it does |
| --- | --- |
| `delegate` | Start a task with another coding agent in its own `dlg-` sandbox: `agent` (one of the values below; `shell` and anything else are refused), `task`, an optional `workspace` (by default the caller's own project folder, or `scratch`), `model`, `timeout_minutes` (default 20) and `wait_seconds` (default 30). With `sandbox`, run it in one of the user's own sandboxes allowed with `--allow-sandbox` instead. Returns the answer when the run ends within `wait_seconds`, else the run's name |
| `delegation_result` | Wait up to `wait_seconds` (default 25) for the agent's final answer; while it still works, return its latest output |
| `list_delegations` | List the delegated sandboxes for folders this server allows, with their agent and workspace, and the user's sandboxes allowed with `--allow-sandbox` |
| `remove_delegation` | Remove a delegated sandbox this server created for a folder it allows; never one of the user's own |

A delegation runs in the background because sbx's gateway drops a tool call
after about 50 seconds. The agent calls `delegate`, which waits up to 30
seconds; a run that takes longer returns its name, and the agent calls
`delegation_result` until the answer comes back.

### delegate

Ask: "Have omp in its own sandbox run the tests in my-app and fix what
fails, then tell me what it changed."

| Argument | Default | Use it when |
| --- | --- | --- |
| `agent` | Required, unless `sandbox` is given | Whichever agent should do the work: `omp`, `agy`, `claude`, `codex`, `copilot`, `cursor`, `devin`, `docker-agent`, `droid`, `kiro` or `opencode`. With `sandbox`, leave it out (the sandbox's own agent runs) or give that same agent |
| `task` | Required | Always: it's all the other agent sees, so it must be complete |
| `sandbox` | None: a new `dlg-<agent>-<folder>` sandbox, made as `sbx-tools run` makes it, with your host skills, subagents and MCP servers for that agent (never this server) | The user asked for one of their own sandboxes by name, and allowed it with `--allow-sandbox`. The task runs with that sandbox's agent, config, sign-ins and MCP servers |
| `workspace` | The caller's own project folder (its sandbox's primary workspace) through the sandbox's own registration `sbx-tools-<sandbox>`; an empty scratch folder per agent through a shared registration; with `sandbox`, that sandbox's primary workspace | The task needs another folder: an absolute host folder inside one of the caller's writable workspaces or an `--allow-root` folder, without `:`; with `sandbox`, also mounted in that sandbox at the same path. `"scratch"` asks for the empty scratch folder |
| `model` | The agent's default | One model's quota ran out, or the task needs a stronger or cheaper one. A name that agent's `--model` takes: for agy, one from `agy models`; for opencode and docker-agent, `provider/model` |
| `timeout_minutes` | `20` (1 to 120) | The task is long, such as a full test run or a refactor |
| `wait_seconds` | `30` (0 to 40) | `0` to return the run's name at once, such as when starting several tasks side by side |

```json
{
  "agent": "omp",
  "task": "Run the test suite, fix the failing tests, and reply with a summary of each change.",
  "workspace": "/srv/dev/my-app",
  "model": "sonnet",
  "timeout_minutes": 45
}
```

A question for another vendor's agent, with no project files:

```json
{
  "agent": "codex",
  "task": "Review this SQL migration for locking problems on a large Postgres table: ALTER TABLE orders ADD COLUMN note text DEFAULT '';",
  "model": "gpt-5"
}
```

In one of the user's own sandboxes, `omp-sbx`, which the server was
registered with (`--allow-sandbox,omp-sbx`):

```json
{
  "sandbox": "omp-sbx",
  "task": "Review the uncommitted changes in this repository and list what you would fix."
}
```

That task runs in the sandbox's primary workspace with omp, the agent
`sbx ls` shows for it. `sbx exec` starts the sandbox if it is stopped. The
agent there keeps every MCP server loaded in that sandbox, which can include
this server itself (a loop); see
[the risks](/docs/guides/delegation/#what-a-task-in-your-sandbox-can-reach).

When the agent finishes within `wait_seconds`, `delegate` returns its
answer, as `delegation_result` would. Otherwise it returns `Started
dlg-omp-my-app. Call delegation_result with name "dlg-omp-my-app" to get
the answer`. The sandbox is named
`dlg-<agent>-<folder>` and is reused by the next task for the same agent and
folder; one task runs in it at a time.

It refuses, with an error the agent can pass on:

| Error | Why | What to do |
| --- | --- | --- |
| `... is not a folder inside the allowed folders` | The folder is missing, not a folder, outside the caller's writable workspaces and every `--allow-root` folder, relative or holds a `:`. The text is the same in every case | Pass an absolute folder inside an allowed one |
| `sandbox dlg-... already exists for another folder` | Two folders map to one sandbox name (such as `My App` and `my_app`) | The user runs `sbx rm dlg-...` on the host |
| `... is still working on a task` | That sandbox already runs a task, from this server or another | Wait for it with `delegation_result` |
| `4 delegated tasks are already running on this host` | The host runs at most 4 delegated tasks at once, across every server | Wait for one with `delegation_result` |
| `there are already 12 delegated sandboxes on this host` | The host keeps at most 12 delegated sandboxes | Remove one with `remove_delegation`, or the user runs `sbx rm` on one |
| `this server may not run tasks in existing sandboxes` | `sandbox` was given, and the server was registered without `--allow-sandbox` | The user registers it again with `--allow-sandbox NAME`, or the caller leaves `sandbox` out |
| `... is not a sandbox this server may use (allowed: ...)` | That name wasn't allowed with `--allow-sandbox` | Use an allowed name, or the user adds the flag for this one |
| `sandbox ... runs omp, not copilot` | `agent` differs from the agent of the named sandbox | Leave `agent` out, or leave `sandbox` out for a new sandbox |
| `... is not mounted in sandbox ...` | The `workspace` is allowed but not mounted in the named sandbox at the same path | Leave `workspace` out to use the sandbox's own |

### delegation_result

Ask: "Check on the omp task." Agents usually call it on their own after
`delegate`.

| Argument | Default | Use it when |
| --- | --- | --- |
| `name` | Required | The name `delegate` returned |
| `wait_seconds` | `25` (0 to 40) | `0` to peek at the latest output without waiting |

```json
{ "name": "dlg-omp-my-app", "wait_seconds": 25 }
```

While the agent works it returns `dlg-omp-my-app is still working (42s so
far). Call delegation_result again.` with the end of its output. When it
finishes, it returns the agent's answer. If the agent exits with an error
(for example it isn't signed in), the answer gives the end of its output
and how that agent signs in, such as `sbx secret set openai --oauth` for
codex.

### What each agent runs

`delegate` runs one of these in the sandbox with `sbx exec`, never through
a shell; `TASK` is a single argument, and `--model M` goes before the task
when `model` is set. Every agent gets the sandbox `sbx-tools run` makes,
with your host skills, subagents and MCP servers for it, and is created
with `--static-mcp none`.

| `agent` | Command |
| --- | --- |
| `omp` | `sbx-launch omp -p TASK` |
| `agy` | `sbx-launch agy -p TASK --dangerously-skip-permissions` |
| `claude` | `claude -p --dangerously-skip-permissions -- TASK` |
| `codex` | `codex exec --dangerously-bypass-approvals-and-sandbox --skip-git-repo-check -- TASK` |
| `copilot` | `copilot --yolo --no-ask-user -s --prompt=TASK` |
| `cursor` | `cursor-agent -p --force --trust --output-format text -- TASK` |
| `devin` | `devin --permission-mode dangerous --respect-workspace-trust=false -p -- TASK` |
| `docker-agent` | `docker-agent run default --exec --yolo --last -- TASK` |
| `droid` | `droid exec --skip-permissions-unsafe -- TASK` |
| `kiro` | `kiro-cli chat --no-interactive --trust-all-tools --trust-workspace -- TASK` |
| `opencode` | `opencode run --auto -- TASK` |

### list_delegations

Ask: "Which delegated sandboxes are there?" It takes no arguments:

```json
{}
```

It returns one line per sandbox, such as
`dlg-omp-my-app  agent=omp  workspace=/srv/dev/my-app`, or `No delegations
yet.` Every `sbx-tools mcp` registration shares one list on the host; each
shows only the sandboxes whose folder it allows (inside its `--allow-root`
folders, or a scratch folder). The user's sandboxes allowed with
`--allow-sandbox` come after them, marked
`omp-sbx  user sandbox (allowed with --allow-sandbox; not removable here)`,
with the agent and state of the last task in this session.

### remove_delegation

Ask: "Remove the omp sandbox you delegated to for my-app." Use it when
you're done with a project, or to start the next task from a fresh
sandbox.

```json
{ "name": "dlg-omp-my-app" }
```

It returns `Removed dlg-omp-my-app.` It refuses a sandbox for a folder this
server doesn't allow, one that is still working, and every sandbox allowed
with `--allow-sandbox`: the server never removes the user's own sandboxes.
