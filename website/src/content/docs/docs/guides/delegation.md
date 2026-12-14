---
title: Delegation
description: Hand a task from one sandboxed agent to omp or agy.
---

`sbx-tools mcp` is an MCP server that runs on the host. Register it with
`sbx` once, and an agent in one sandbox can hand a task to omp or agy in
another sandbox and get the answer back.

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

`--allow-root DIR` names a host folder a delegated agent may use as its
workspace; repeat it for more. Without one, every delegation gets an empty
scratch folder. Add `--rex` to watch each run in a Rex pane on the host.

## Use it in a sandbox

```console
$ sbx run omp --static-mcp sbx-tools      # a new sandbox
$ sbx mcp load sbx-tools --sandbox omp-myproject   # one that already runs
```

Then ask in plain words: "ask agy to review the changes in this folder and
tell me what it finds." The agent calls `delegate`, then
`delegation_result` until the answer is ready. A run takes minutes; each
call returns within about 40 seconds, because sbx's gateway drops calls that
take longer.

The four tools are listed in the
[MCP tools reference](/docs/reference/mcp-tools/#delegation-mcp).

## How it stays contained

- Each agent and workspace pair gets its own sandbox (`dlg-<agent>-<folder>`)
  and keeps it between tasks, so later tasks can build on earlier work. One
  task runs per sandbox at a time.
- The tools never run a host command and only touch sandboxes this server
  started.
- A delegated agent sees only its workspace and the task text, nothing else
  from the conversation.

## Sign-ins

The delegated agent needs its own sign-in: approve the `anthropic` binding
once with `sbx run omp`, or sign in to agy once with `sbx run agy`. When one
model's quota runs out, pass another in the `model` argument (for agy, a
name from `agy models`).
