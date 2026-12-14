---
title: Delegation
description: Hand a task from one sandboxed agent to omp or agy.
---

`sbx-tools mcp` is an MCP server that runs on the host. Register it with
`sbx` once, and an agent in one sandbox can hand a task to omp or agy in
another sandbox and get the answer back.

Use it to get a second opinion from another agent or model, or to run a
long task beside your session. For work you want to watch, start that agent
yourself with `sbx run` instead.

## Which agents

Two agents take part: the one you talk to, which asks, and the one that does
the task.

| Role | Agents |
| --- | --- |
| Does the task | `omp` or `agy` only. `delegate` rejects any other `agent`. |
| Asks for it | An agent in an sbx sandbox that loads MCP servers from sbx's MCP gateway |

Which agents load the gateway:

- **omp and agy.** The sbx-tools templates add the gateway when they start.
  Tested end to end with omp asking, handing tasks to omp and to agy.
- **claude, codex, devin, kiro and opencode.** Docker's
  [MCP gateway docs](https://docs.docker.com/ai/sandboxes/mcp-gateway/) say
  their sbx integrations register the gateway at startup, so they should get
  the tools. Not tested with sbx-tools yet; in a claude sandbox,
  `claude mcp list` shows sbx's `mcp-gateway`.
- **Other sbx agents** (copilot, cursor, docker-agent, droid): Docker's docs
  don't say. Load the server, then ask the agent to list its MCP tools. If
  `delegate` isn't there, that agent can't delegate.

The agent that does the task starts with no MCP servers
(`--static-mcp none`), so it can't hand the task on again.

## Register it

```console
$ sbx mcp add sbx-tools --command sbx-tools --args mcp,--allow-root,$HOME/dev
```

| Option | Use it when | Without it |
| --- | --- | --- |
| `--allow-root DIR` | Delegated agents should work on your real projects under `DIR`. Repeat it for more folders | Every delegation works in an empty scratch folder, and a `workspace` argument is refused |
| `--rex` | You want to watch each run live in a Rex pane on the host | Runs only write to a log file (below) |

`--args` is one comma-separated list, so repeat the flag inside it:

```console
$ sbx mcp add sbx-tools --command sbx-tools --args mcp,--allow-root,$HOME/dev,--allow-root,$HOME/work
```

Each folder must exist when sbx starts the server. Keep the roots narrow:
a delegated agent can change anything in the folder it gets.

**Scratch only.** For tasks that need no project files (questions,
reviews of text you paste into the task), leave the roots out:

```console
$ sbx mcp add sbx-tools --command sbx-tools --args mcp
```

**Watch runs in Rex.** `--rex` needs `rex` on the host's `PATH`; without
it, delegation works as usual and no pane opens:

```console
$ sbx mcp add sbx-tools --command sbx-tools --args mcp,--allow-root,$HOME/dev,--rex
```

**Change the flags later.** Remove the registration and add it again:

```console
$ sbx mcp rm sbx-tools
$ sbx mcp add sbx-tools --command sbx-tools --args mcp,--allow-root,$HOME/dev,--allow-root,$HOME/work
```

## Use it in a sandbox

```console
$ sbx run omp --static-mcp sbx-tools      # a new sandbox
$ sbx mcp load sbx-tools --sandbox omp-myproject   # one that already runs
```

`--static-mcp` only applies when the sandbox is created; use
`sbx mcp load` for a sandbox you already have.

Then ask in plain words. The agent calls `delegate`, then
`delegation_result` until the answer is ready. A run takes minutes; each
call returns within about 40 seconds, because sbx's gateway drops calls
that take longer.

### Review a project with another agent

> Ask agy to review the changes in $HOME/dev/myproject and tell me what it
> finds.

The folder must be inside an `--allow-root` folder. The agent sends
something like:

```json
{ "agent": "agy", "task": "Review the uncommitted changes in this repository and list bugs and risky changes.", "workspace": "/path/to/dev/myproject" }
```

The task text is all the delegated agent sees, so ask your agent to make
it complete.

### Use a different model

> Ask omp to write tests for src/parser.ts, using sonnet.

Your agent passes `"model": "sonnet"`, which reaches the delegated agent's
`--model`. Use it when one model's quota runs out or you want a second
opinion from another model. For agy, use a name from `agy models`.
Without `model`, the agent's own default applies.

### Give a long task more time

> Ask omp to upgrade the dependencies in $HOME/dev/myproject and run the
> tests; give it 60 minutes.

`timeout_minutes` defaults to 20 and goes up to 120. A run that takes
longer is stopped and returns the end of its output.

### Ask a question that needs no files

> Ask agy what the trade-offs of SQLite WAL mode are.

Without `workspace`, the agent works in an empty scratch folder kept on the
host under `~/.cache/sbx-tools/delegations/scratch/`.

### Clean up delegated sandboxes

> List the delegations, then remove dlg-omp-myproject.

`list_delegations` and `remove_delegation` only see sandboxes this server
started. All four tools are in the
[MCP tools reference](/docs/reference/mcp-tools/#delegation-mcp).

## Follow a run on the host

Each run writes its output to a log on the host, named after the
sandbox:

```console
$ tail -f ~/.cache/sbx-tools/delegations/dlg-omp-myproject.log
```

The answer returned to the caller is cut at 100,000 characters; the log
keeps everything.

## How it stays contained

- Each agent and workspace pair gets its own sandbox (`dlg-<agent>-<folder>`)
  and keeps it between tasks, so later tasks can build on earlier work. One
  task runs per sandbox at a time.
- Delegated sandboxes get your host config and the mise kit, like
  `sbx run`, but never your host sign-ins.
- The tools never run a host command and only touch sandboxes this server
  started.
- A delegated agent sees only its workspace and the task text, nothing else
  from the conversation.

## Sign-ins

The delegated agent needs its own sign-in: approve the `anthropic` binding
once with `sbx run omp`, or sign in to agy once with `sbx run agy`. Sandboxes
of the same template share sign-ins, so this covers every delegated sandbox
too. When one model's quota runs out, pass another in the `model` argument
(for agy, a name from `agy models`).
