---
title: Delegation
description: Hand a task from one sandboxed agent to another coding agent in its own sandbox.
---

`sbx-tools mcp` is an MCP server that runs on the host. Register it with
`sbx` once, and an agent in one sandbox can hand a task to another coding
agent (omp, agy, or any agent sbx runs) in another sandbox and get the
answer back.

Use it to get a second opinion from another agent or model, or to run a
long task beside your session. For work you want to watch, start that agent
yourself with `sbx run` instead.

## Which agents

Two agents take part: the one you talk to, which asks, and the one that does
the task.

| Role | Agents |
| --- | --- |
| Does the task | `omp`, `agy`, `claude`, `codex`, `copilot`, `cursor`, `devin`, `docker-agent`, `droid`, `kiro` or `opencode`. `delegate` refuses `shell` (a sandbox with no agent) and any other name. |
| Asks for it | An agent in an sbx sandbox that loads MCP servers from sbx's MCP gateway |

### Agents that do the task

Each one runs headless in its sandbox with tool use approved: the sandbox
is the permission boundary. It needs a sign-in you set up once on the host;
sbx's credential proxy hands it to every sandbox of that agent, except for
kiro, which keeps its sign-in inside the sandbox.

| `agent` | Sign in once | Tested with sbx-tools |
| --- | --- | --- |
| `omp` | Approve the `anthropic` binding with `sbx run omp` | End to end: answered |
| `agy` | Sign in to Google with `sbx run agy` | End to end: answered (host sign-in copied in) |
| `claude` | `/login` in `sbx run claude`, or an API key with `sbx secret set anthropic` | End to end: answered, also with `model` |
| `codex` | `sbx secret set openai --oauth` (ChatGPT sign-in, runs on the host) or an API key with `sbx secret set openai` | Runs with the sbx sign-in through sbx's proxy, and `model` is passed (checked with `gpt-5.6-luna`). A full answer is unconfirmed: the test account hit its Codex usage limit |
| `copilot` | A GitHub token with Copilot access: `sbx secret set github --command 'gh auth token'` | End to end: answered |
| `cursor` | An API key with `sbx secret set cursor`, or sign in with `sbx run cursor` | Command checked in a sandbox; not signed in |
| `devin` | Sign in with `sbx run devin` | Command checked in a sandbox; not signed in |
| `docker-agent` | An API key per model provider: `sbx secret set openai` (or `anthropic`, `google`, `xai`, `nebius`, `mistral`, `openrouter`) | Command checked; it reached the provider and was refused without an API key |
| `droid` | A Factory API key with `sbx secret set droid`, or sign in with `sbx run droid` | Command checked in a sandbox; not signed in |
| `kiro` | In each delegated sandbox: `sbx exec -it dlg-kiro-<folder> kiro-cli login --use-device-flow` | Command checked in a sandbox; not signed in |
| `opencode` | An API key per model provider: `sbx secret set anthropic` (or `openai`, `google`, `xai`, `groq`, `aws`, `openrouter`; a `github` secret covers GitHub Copilot) | Command checked; it reached the provider and was refused without an API key |

"Command checked" means the headless command, its flags and the way it
reads the task were confirmed in a sandbox of that agent (sbx 0.56), but
no answer came back, because that sign-in isn't set up on the test host.
When a delegated agent isn't signed in, `delegation_result` returns the
end of its output and the sign-in line above.

A Claude subscription signed in with `/login` covers `claude` and `omp`
only. `docker-agent` and `opencode` call the Anthropic API with a key, so
give them an API key (`sbx secret set anthropic`) or another provider.

Notes per agent:

- **omp, agy and claude** get the sandbox `sbx-tools run` makes: your host
  config for that agent and the mise kit. The others start as sbx ships
  them, with no host config.
- **docker-agent** runs its built-in `default` coding agent, not an agent
  file from the workspace.
- **cursor** reads a task that is exactly one of its command names (`ls`,
  `login`, ...) as that command. Write tasks as sentences.

### Agents that ask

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
opinion from another model. Use a name that agent takes: for agy, one from
`agy models`; for opencode and docker-agent, `provider/model` (for example
`anthropic/claude-sonnet-5`). Without `model`, the agent's own default
applies.

### Give a long task more time

> Ask omp to upgrade the dependencies in $HOME/dev/myproject and run the
> tests; give it 60 minutes.

`timeout_minutes` defaults to 20 and goes up to 120. A run that takes
longer is stopped and returns the end of its output.

### Ask a question that needs no files

> Ask codex what the trade-offs of SQLite WAL mode are.

Without `workspace`, the agent works in an empty scratch folder kept on the
host under `~/.cache/sbx-tools/delegations/scratch/`.

### Clean up delegated sandboxes

> List the delegations, then remove dlg-omp-myproject.

`list_delegations` and `remove_delegation` only see sandboxes for folders
this server allows. Each server keeps at most 12 delegated sandboxes, so
remove the ones you're done with. All four tools are in the
[MCP tools reference](/docs/reference/mcp-tools/#delegation-mcp).

## Follow a run on the host

Each run writes its output to a log on the host, named after the
sandbox:

```console
$ tail -f ~/.cache/sbx-tools/delegations/dlg-omp-myproject.log
```

The answer returned to the caller keeps the last 100,000 characters of the
output, where agents put their final answer; the log keeps everything.

With `--rex`, the pane shows the output with terminal control sequences
removed, so a delegated agent can't change your terminal (titles,
clipboard, screen). It stops following the log when the run ends.

## How it stays contained

- Each agent and workspace pair gets its own sandbox (`dlg-<agent>-<folder>`)
  and keeps it between tasks, so later tasks can build on earlier work. One
  task runs per sandbox at a time. A sandbox is only reused for the folder
  it was made for: when two folders map to one name (such as `My App` and
  `my_app`), the second is refused until you `sbx rm` the sandbox.
- The `workspace` must be an absolute folder inside an `--allow-root`
  folder, without `:`. It is checked by name before anything on the host
  is looked up, then resolved (so a symlink can't lead out of a root) and
  checked again right before the sandbox is made. Every refused folder
  gets the same answer, so a caller can't probe which host paths exist.
- One server runs at most 4 tasks at once and keeps at most 12 sandboxes.
  Runs still going when the server stops are stopped with it.
- Delegated omp, agy and claude sandboxes get your host config and the
  mise kit, like `sbx run`; the other agents' sandboxes get neither. None
  gets your host sign-ins; sign-ins come from sbx (above).
- The tools never run a host command and only touch sandboxes for folders
  this server allows.
- A delegated agent sees only its workspace and the task text, nothing else
  from the conversation.

## Sign-ins

The delegated agent needs its own sign-in, set up once on the host: see
the table in [Agents that do the task](#agents-that-do-the-task). For omp
and agy, sandboxes of the same template share sign-ins; for the other
agents sbx's credential proxy serves the stored secret to every sandbox,
except kiro, which signs in per sandbox. When one model's quota runs out,
pass another in the `model` argument.
