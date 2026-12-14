---
title: Delegation
description: Hand a task from one sandboxed agent to omp or agy.
---

`sbx-tools mcp` is an MCP server that runs on the host. Register it with
`sbx` once, and an agent in one sandbox can hand a task to omp or agy in
another sandbox and get the answer back.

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
- Delegated sandboxes have no MCP servers, so they can't delegate further.
- The tools never run a host command and only touch sandboxes this server
  started.
- A delegated agent sees only its workspace and the task text, nothing else
  from the conversation.

## Sign-ins

The delegated agent needs its own sign-in: approve the `anthropic` binding
once with `sbx run omp`, or sign in to agy once with `sbx run agy`. When one
model's quota runs out, pass another in the `model` argument (for agy, a
name from `agy models`).
