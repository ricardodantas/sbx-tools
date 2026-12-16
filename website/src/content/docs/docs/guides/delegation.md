---
title: Delegation
description: Hand a task from one sandboxed agent to another coding agent in its own sandbox.
---

An agent in a sandbox can hand a task to another coding agent (omp, agy,
or any agent sbx runs) in a sandbox of its own and get the answer back.
It just works: every sandbox `sbx-tools run` makes, which includes
`sbx run AGENT` once `sbx-tools setup` has set up your shell, can do it
from the start. Ask in plain words:

> Ask codex to review the changes in this repository.

> Get a second opinion from claude on this plan.

The agent you talk to calls `delegate`, and the other agent works in the
same project folder. The work is done by `sbx-tools mcp`, an MCP server
that runs on the host: see [how it's set up](#how-its-set-up).

`delegate` creates a sandbox of its own for each agent and folder, named
`dlg-<agent>-<folder>`, even when you name a sandbox in your prompt. To
have it run tasks in a sandbox you already have, such as `omp-sbx`,
register the server with `--allow-sandbox NAME`: see
[Use a sandbox you already have](#use-a-sandbox-you-already-have).

Use it to get a second opinion from another agent or model, or to run a
long task beside your session. For work you want to watch, start that agent
yourself with `sbx run` instead.

## Which agents

Two agents take part: the one you talk to, which asks, and the one that does
the task.

| Role | Agents |
| --- | --- |
| Does the task | `omp`, `agy`, `claude`, `codex`, `copilot`, `cursor`, `devin`, `docker-agent`, `droid`, `kiro` or `opencode`. `delegate` refuses `shell` (a sandbox with no agent) and any other name. |
| Asks for it | An agent in an sbx sandbox that loads MCP servers from sbx's MCP gateway: omp, agy, claude, codex, copilot, devin, kiro and opencode |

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

- **Every agent** gets the sandbox `sbx-tools run` makes: your host
  skills, subagents and MCP servers for that agent and the mise kit, with
  `--static-mcp none` and `--no-delegate` (no sbx gateway and no
  delegation server, so no way to reach this server and start more
  sandboxes). A server that runs `sbx-tools` is never copied in.
- **cursor** loads an MCP server you added only once it is approved
  ([running agents](/docs/guides/running-agents/#agents-that-need-one-more-step)).
- **docker-agent** runs its built-in `default` coding agent, not an agent
  file from the workspace.
- **cursor** reads a task that is exactly one of its command names (`ls`,
  `login`, ...) as that command. Write tasks as sentences.

### Agents that ask

Which agents load the gateway:

- **omp and agy.** The sbx-tools templates add the gateway when they start.
  Tested end to end with omp asking, handing tasks to omp, agy and claude.
- **claude, codex, copilot, devin, kiro and opencode.** sbx writes an
  `mcp-gateway` entry into each one's MCP file when the sandbox starts
  (seen in a sandbox of each on sbx 0.56; Docker's
  [MCP gateway docs](https://docs.docker.com/ai/sandboxes/mcp-gateway/)
  leave copilot out), so they get the tools. Tested end to end with claude
  asking, handing tasks to omp and copilot; the others not tested as the
  asking agent yet.
- **cursor, docker-agent and droid** get no gateway entry. Load the server,
  then ask the agent to list its MCP tools. If `delegate` isn't there, that
  agent can't delegate.

A sandbox `delegate` creates starts with no MCP servers
(`--static-mcp none`), so the agent in it can't hand the task on again. A
sandbox of yours that you allow with `--allow-sandbox` keeps its own MCP
servers: see [the risks](#what-a-task-in-your-sandbox-can-reach).

## How it's set up

When `sbx-tools run` creates a sandbox, it registers the delegation
server for that sandbox alone and loads it there:

- The registration is named `sbx-tools-<sandbox>` and runs
  `sbx-tools mcp --caller <sandbox>`. sbx-tools writes the sandbox's name
  on the host, so a sandbox can't pass for another. `sbx mcp ls` lists one
  per sandbox.
- The sandbox is created with `--static-mcp sbx-tools-<sandbox>`, after
  any `--static-mcp` list of yours. A static set also means the agent can't
  find and load other registered MCP servers by itself, which sbx allows a
  sandbox made without `--static-mcp`.
- Without a `workspace`, a delegated agent works in the caller's own
  project folder, so it sees the files you see. It may also work in the
  caller's other writable workspaces, or in an empty scratch folder when
  the caller passes `"workspace": "scratch"` (ask for "a scratch folder").
- A sandbox made before this (or with delegation off) gets its
  registration and loads it the next time you open it with
  `sbx-tools run`, with one line saying so.
- `sbx rm` leaves the registration behind; `sbx-tools setup` (which the
  installers run after an upgrade) removes the ones whose sandbox is gone.
  `sbx-tools mcp refresh` does it by hand.

It is skipped, and the sandbox made as before, for:

| Run | Why |
| --- | --- |
| `--no-delegate`, or `SBX_TOOLS_DELEGATE=0` in the environment | You turned it off |
| `--static-mcp none` | You asked for no MCP servers |
| `--static-mcp sbx-tools` | That already loads the [shared registration](#plain-sbx-and-old-sandboxes); two would hide each other's tools |
| `shell` | No agent to ask |

```console
$ sbx-tools run claude --no-delegate ~/dev/myproject
$ SBX_TOOLS_DELEGATE=0 sbx run claude
```

## Plain sbx and old sandboxes

For a sandbox `sbx-tools run` didn't make, or to give delegated agents
folders beyond the caller's project, register one shared server yourself:

```console
$ sbx mcp add sbx-tools --command sbx-tools --args mcp,--allow-root,$HOME/dev
```

| Option | Use it when | Without it |
| --- | --- | --- |
| `--allow-root DIR` | Delegated agents should work on your real projects under `DIR`. Repeat it for more folders | Every delegation through this registration works in an empty scratch folder, and a `workspace` argument is refused |
| `--allow-sandbox NAME` | Tasks may run in `NAME`, a sandbox you made yourself, when the caller names it. Repeat it for more sandboxes | `delegate` refuses a `sandbox` argument and always uses its own `dlg-` sandboxes |
| `--rex` | You want to watch each run live in a Rex pane, a tab in the `sbx-tools` session: in Rex for Mac, or from a Rex app connected to a Linux host (below) | Runs only write to a log file (below) |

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

**Watch runs in Rex.** `--rex` opens a Rex pane on the host for each
delegated run, so it needs `rex` on the host's `PATH`:

```console
$ sbx mcp add sbx-tools --command sbx-tools --args mcp,--allow-root,$HOME/dev,--rex
```

Where you see the pane depends on the host:

- **macOS with Rex for Mac.** The app runs the Rex server on your Mac, so
  the pane opens in the app.
- **Linux.** Rex ships only the server for Linux (a Linux app isn't out
  yet). The pane opens on that machine's server and shows only in a Rex app
  on another computer connected to it, such as Rex for Mac with the Linux
  machine added as a host. With no app connected, nobody sees it. FreeBSD
  and Windows are the same, apart from the Windows app in alpha for testers.

The panes go to a Rex session of their own, `sbx-tools`, whatever other
sessions you have. The first run makes it; each run then gets a tab named
for its sandbox (`dlg-omp-myproject`), opened without taking focus, and the
tab closes when the run ends. Rex keeps the session, empty, between runs;
close it whenever you like, and the next run makes it again.

The session name `sbx-tools` is **reserved** for sbx-tools: it only adds
tabs there, and when two sessions share the name it uses the oldest. Don't
name a session of your own `sbx-tools`.

For a sandbox's own server, `sbx run AGENT --rex` adds `--rex` to its
registration (`sbx-tools-<sandbox>`); on a sandbox that already has one,
it registers it again and reloads it.

When no pane opens, because `rex` isn't on `PATH` or fails (for example,
no Rex server is running and autostart is off), the run's log (below) gets
one line that says why, such as `rex: not found on PATH`, and the run goes
on as usual.

**Change the flags later.** Remove the registration and add it again:

```console
$ sbx mcp rm sbx-tools
$ sbx mcp add sbx-tools --command sbx-tools --args mcp,--allow-root,$HOME/dev,--allow-root,$HOME/work
```

### Check that it's registered

On the host, `sbx mcp ls` lists `sbx-tools` as `ready`, and
`sbx mcp inspect sbx-tools` shows the command it runs and its arguments:

```console
$ sbx mcp ls
$ sbx mcp inspect sbx-tools
```

In the sandbox, ask the agent which MCP tools it has: run `/mcp` in
Claude, or ask "list your MCP tools". It should show `delegate`,
`delegation_result`, `list_delegations` and `remove_delegation`. If they
are missing, the sandbox was made without the server: open it again with
`sbx-tools run`, load the shared server into it, or create the sandbox
again with `--static-mcp sbx-tools`:

```console
$ sbx mcp load sbx-tools --sandbox NAME
```

### After upgrading sbx-tools

sbx stores the `--command` you gave `sbx mcp add` as you wrote it, and
runs it each time it starts the server:

- **The name `sbx-tools`**, as above: sbx looks it up on its own `PATH`
  when it starts the server, so it finds the upgraded binary. The
  `Resolved:` path in `sbx mcp inspect` is what the name meant when you
  added it, shown for reference; it may still name an old version.
- **A full path** runs that file. A stable one, such as Homebrew's
  `/opt/homebrew/bin/sbx-tools`, `~/.local/bin/sbx-tools` from the install
  script or mise's `latest` folder, reaches the new version. A path into
  one version's folder, such as mise's `installs/<tool>/<version>/`, keeps
  running the old version, and fails once that version is removed.

`sbx-tools setup` registers the stale ones again, with the same arguments,
and the install script, mise and Homebrew's reminder all run it after an
upgrade. It only changes `sbx-tools mcp` registrations whose full path
isn't the sbx-tools you just installed, and says what it changed. To
check or do it by hand:

```console
$ sbx-tools mcp refresh --dry-run   # what would change
$ sbx-tools mcp refresh             # register the stale ones again
```

An upgrade doesn't reach sandboxes that have the server running: the
server keeps the old version until you load it again, and restarting the
sandbox doesn't restart it. A server that was registered again is worse
off until then: sandboxes that had it loaded refuse its tools. In both
cases, load it again with `sbx mcp load sbx-tools --sandbox NAME`.

### Load the shared server in a sandbox

```console
$ sbx run omp --static-mcp sbx-tools      # a new sandbox
$ sbx mcp load sbx-tools --sandbox omp-myproject   # one that already runs
```

`--static-mcp` only applies when the sandbox is created; use
`sbx mcp load` for a sandbox you already have. Through the shared server,
a delegation without `workspace` works in an empty scratch folder: the
server can't tell which sandbox calls it.

## Use it in a sandbox

Ask in plain words. The agent calls `delegate`, which waits up to 30
seconds and returns the answer when the delegated agent is done by then.
A longer run returns its name, and the agent calls `delegation_result`
until the answer is ready. Each call returns within about 40 seconds,
because sbx's gateway drops calls that take longer.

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

> Ask codex, in a scratch folder, what the trade-offs of SQLite WAL mode
> are.

With `"workspace": "scratch"` (or, through the shared registration,
without `workspace`), the agent works in an empty scratch folder kept on
the host under `~/.cache/sbx-tools/delegations/scratch/`.

### Use a sandbox you already have

Without `--allow-sandbox`, `delegate` starts a new `dlg-<agent>-<folder>`
sandbox, such as `dlg-omp-myproject`. To run the task in one of your own
sandboxes instead, give it a name, allow it, and ask from another sandbox.
Here, a Copilot sandbox called `reviewer`:

1. **Name it when you create it.** `--allow-sandbox` takes a sandbox's
   name, so pick one you'll recognise in a prompt:

   ```console
   $ sbx run copilot --name reviewer
   ```

   - Without `--name`, the name is `<agent>-<folder>`, such as
     `omp-myproject` or `omp-sbx`. `sbx ls` shows it.
   - `sbx run AGENT` goes through `sbx-tools run` for every agent but
     `shell`, and `--name` names the sandbox: `sbx run omp --name omp-review`.
   - The name is fixed when the sandbox is created. To change it, `sbx rm`
     the sandbox and create it again.
   - Names starting with `dlg-` can't be allowed: those are the sandboxes
     the server makes itself.
   - Open it again later with `sbx run --name reviewer`. sbx reads the
     agent from the existing sandbox.

2. **Allow it when you register the server.** Repeat the flag for more
   sandboxes:

   ```console
   $ sbx mcp rm sbx-tools
   $ sbx mcp add sbx-tools --command sbx-tools --args mcp,--allow-root,$HOME/dev,--allow-sandbox,reviewer
   ```

   This is the shared registration from
   [Plain sbx and old sandboxes](#plain-sbx-and-old-sandboxes); the
   per-sandbox ones `sbx-tools run` makes allow no sandbox of yours.

3. **Ask from another sandbox** that has `sbx-tools` loaded, not from
   `reviewer` itself (see
   [What a task in your sandbox can reach](#what-a-task-in-your-sandbox-can-reach)):

   ```console
   $ sbx run claude --static-mcp sbx-tools
   ```

   (`--static-mcp sbx-tools` skips the sandbox's own registration, so the
   agent sees one `delegate` tool.)

   Or load it in a sandbox you already use:
   `sbx mcp load sbx-tools --sandbox NAME`. Then, in Claude, ask:

   > Ask reviewer to review the changes in this repository and list the
   > riskiest ones.

   Claude sends the sandbox's name, and can leave `agent` out:

   ```json
   { "sandbox": "reviewer", "task": "Review the uncommitted changes in this repository and list the riskiest ones." }
   ```

- **Opt-in only.** A `sandbox` the server wasn't registered with is
  refused, with the flag that would allow it. `delegate` never falls back
  to a new sandbox when `sandbox` is given.
- **Its own agent.** The agent is read from `sbx ls`. If the caller also
  passes an `agent` that differs, the task is refused. The sandbox's agent
  must be one `delegate` can run (the table above), so a `shell` sandbox is
  refused.
- **Its own workspace.** The task runs in the sandbox's primary workspace
  (`sbx exec -w`). A `workspace` argument must be inside an `--allow-root`
  folder and already mounted in that sandbox at the same path; otherwise
  it's refused.
- **Stopped sandboxes.** `sbx exec` starts a stopped sandbox (about a
  second) and leaves it running afterwards.
- **Never removed.** The server doesn't create, stop or remove your
  sandbox. `list_delegations` shows it as a user sandbox, and
  `remove_delegation` refuses it.

#### What a task in your sandbox can reach

The task runs with that sandbox's own config, sign-ins and MCP servers,
not the bare setup a `dlg-` sandbox gets. The agent there can use every
MCP server loaded in it, `sbx-tools` itself included, so it can hand tasks on again
(a loop). The host runs at most 4 delegated tasks at once, which limits
a loop but doesn't stop it.

The shared server can't tell which sandbox is calling it: sbx gives a local
(stdio) MCP server no caller identity. So it can't refuse the caller's own
sandbox. Don't allow the sandbox you delegate from, and allow only
sandboxes whose MCP servers you'd let a delegated task use.

### Clean up delegated sandboxes

> List the delegations, then remove dlg-omp-myproject.

`list_delegations` and `remove_delegation` only see sandboxes for folders
this server allows, plus the sandboxes you allowed with `--allow-sandbox`,
which are listed but never removed. The host keeps at most 12 delegated
sandboxes, so remove the ones you're done with. All four tools are in the
[MCP tools reference](/docs/reference/mcp-tools/#delegation-mcp).

## Follow it in a chat

Open the other agent in a second terminal, on the same project, and the
question shows up there instead of in a sandbox of its own:

```console
$ cd ~/dev/my-app
$ sbx run codex          # terminal 1: a normal codex chat
$ sbx run claude         # terminal 2
> ask codex to review the uncommitted changes
```

Terminal 1 gets a new message, as if you had pasted it:

```text
[sbx-tools] claude-my-app asks (id 7f3a0c1d9e8b4a2f6c5d1e0b9a8f7c6d):
Review the uncommitted changes in this repository.

When you have the answer, call the answer_delegation tool with id "7f3a…" and your full answer as answer. ...
```

codex works on it there, where you can watch, scroll or step in, then
calls `answer_delegation`, and claude carries on with the answer in
terminal 2. This works for omp, agy, claude, codex and copilot, in any
terminal on macOS and Linux, and for opencode opened with
[`--live`](#live-paths-with---live); with the other agents a question
always runs in a sandbox of their own.

- **How it gets in.** `sbx-tools run` starts `sbx run` on a
  pseudo-terminal it owns and passes your keys and the screen through
  unchanged. It types a question only after you pressed Enter once in that
  chat (first-run screens are behind you), when nothing was typed for 3
  seconds, nothing typed since your last Enter is waiting, and the screen
  hasn't changed for 2 seconds (an agent at work redraws its spinner).
  Then it pastes the text and presses Enter once the prompt shows it. If
  the prompt doesn't show it (a menu was open) or you start typing, Enter
  is left to you, and the asking agent hears so.
- **One question at a time.** A chat takes the next question when the
  last one is answered or times out, and holds at most 3 waiting. An agent
  can't ask a chat that is waiting on a question leading back to it, and a
  question can be passed on once (claude asks codex, codex asks copilot),
  not twice.
- **What the chat agent can reach.** The question runs in that chat with
  its sandbox's own config, sign-ins and MCP servers. That is why, by
  default, an agent only asks chats on its own project (the same main
  workspace). `sbx run claude --ask codex-api` lets claude ask the chat in
  `codex-api`, on another project, too.
- **Text only.** Only printable text is typed (no escape sequences), at
  most 32 KiB, through a socket in `~/.cache/sbx-tools/chats` that only
  your user can open. Nothing new is mounted into a sandbox.
- **Opting out.** `sbx run codex --no-chat` (or `SBX_TOOLS_CHAT=0`)
  starts `sbx run` exactly as before; nothing is typed into that chat. A
  chat opened with `--no-delegate` has no `answer_delegation` tool, so it
  is never asked. The asking agent can also skip chats with `mode`
  `headless`.

With no chat open, the task runs in a sandbox of its own, as described
next, and the answer ends with how to open one for the next question.

**A new chat in Rex, on a Mac.** When the asking agent's sandbox was
started with `--rex` (`sbx run claude --rex`), a `delegate` with `mode`
`chat` and no chat of that agent open opens one for you: a tab named for
the sandbox (`codex-my-app`) in Rex's `sbx-tools` session, running
`sbx-tools run codex` in your project folder, as if you had typed it. The
question is typed into that chat once it is ready and you have pressed
Enter in it once (the same rule as any chat: first-run screens are behind
you). On Linux, or a Mac without Rex for Mac, nothing changes: `mode`
`chat` with no open chat is refused, and `auto` runs the agent in a
sandbox of its own. What the server may do in Rex is fixed in code (see
[How it stays contained](#how-it-stays-contained)).

### Live paths with `--live`

Three agents can take a message into an open chat their own way, without
the relay typing it. `sbx run AGENT --live` (or `SBX_TOOLS_LIVE=1`) uses
that way, and falls back to typing when it fails. It is optional: without
it these agents start exactly as before and get questions typed in.

| Agent | What `--live` changes | How a question arrives |
| --- | --- | --- |
| claude (and claude-acp) | The chat starts a background session (`claude --bg`, with a first prompt that asks it to reply "ready") and attaches to it, so `/exit` leaves that session running in the sandbox | `claude --resume <session> "<question>"` joins it; it waits while claude is waiting on you |
| codex (and codex-acp) | Nothing: codex's TUI already runs on its app-server | `codex queue --thread <open thread> --message "<question>" --resume` |
| opencode | Nothing: the TUI already shares opencode's background service | `opencode run --session <newest session> "<question>"` |

The question is the same text, sanitised the same way, passed as one
argument; the agent still answers with `answer_delegation`. A failed
delivery (no open thread yet, a session that ended) types the question
in instead, and the run's log says why.

## How a delegated agent runs

omp, agy, claude, codex and copilot run over
[ACP](https://agentclientprotocol.com), the Agent Client Protocol: the
server starts the agent's ACP command in the sandbox
(`sbx exec -i`) and talks to it as an editor would. It opens a session in
the workspace and sends the task as a prompt; the agent streams its
messages, tool calls and plan back. The answer is the agent's last message
of the turn. claude and codex speak ACP through adapters, so their
sandboxes are made from this project's `claude-acp` and `codex-acp`
templates instead of sbx's images. The other agents (cursor, devin,
docker-agent, droid, kiro, opencode) run their headless command until a
signed-in ACP run of theirs passes; the
[MCP tools reference](/docs/reference/mcp-tools/#what-each-agent-runs)
lists both commands.

- **The agent can't reach your files.** The server offers the agent no
  file or terminal access over ACP; the agent uses its own tools inside
  the sandbox. A request for a host file gets "method not found".
- **Permission requests** follow the sandbox. In a `dlg-` sandbox tool use
  is approved: the server picks "allow once", and puts the session in the
  agent's approve-all mode when it has one (claude's `bypassPermissions`,
  codex's full access, copilot's autopilot, agy's `auto`). In a sandbox of
  yours allowed with `--allow-sandbox`, a request means your settings
  there didn't approve that tool, so the server denies it and lists it at
  the end of the answer ("copilot asked to run `npm install`; denied").
- **Follow-ups.** The session stays open 10 minutes after a turn. Ask
  "now have it add a test", and your agent sends a `delegate` with
  `follow_up` set to the run's name: the same agent continues in the same
  session, with what it learned. After 10 minutes, agents that can load a
  session again (all but kiro) still continue it, as long as the server
  that ran the first turn runs.
- **Older sandboxes.** A `dlg-claude-*` or `dlg-codex-*` sandbox made from
  sbx's own image before the templates has no adapter: the task runs
  headless, and the log says to `sbx rm` it so the next task makes it from
  the template.
- **An ACP command that isn't there** (an older image): the run says so in
  its log and runs the headless command instead.

## Follow a run on the host

Each run writes a transcript to a log on the host, named after the
sandbox: the task, the agent's messages, one line per tool call
(`> tool: Run tests [completed]`), the plan, permission requests and their
answers, and the stop reason. A follow-up continues the same log.

```console
$ tail -f ~/.cache/sbx-tools/delegations/dlg-omp-myproject.log
```

The raw ACP messages go beside it, in `dlg-omp-myproject.acp.jsonl` (up to
10 MB), for debugging. A headless run's log holds its output instead.

The answer returned to the caller keeps the last 100,000 characters of the
answer; the log keeps everything.

With `--rex`, the pane shows the output with terminal control sequences
removed, so a delegated agent can't change your terminal (titles,
clipboard, screen). It stops following the log when the run ends.

## How it stays contained

- **Rex.** No sandbox gets the Rex socket. Only the server on the host
  runs `rex`, and only three commands: `ls --json`, and a new tab in the
  `sbx-tools` session (`window new` or `new sbx-tools --window`) that runs
  either the run's log pane or `sbx-tools run AGENT FOLDER`, the agent from
  the list of agents with a chat and the folder from the caller's own
  registration, never text from the caller. It never types into, reads or
  closes a tab (`send`, `send-key`, `capture`); any other command is
  refused before `rex` runs.
- Each agent and workspace pair gets its own sandbox (`dlg-<agent>-<folder>`)
  and keeps it between tasks, so later tasks can build on earlier work. One
  task runs per sandbox at a time. A sandbox is only reused for the folder
  it was made for: when two folders map to one name (such as `My App` and
  `my_app`), the second is refused until you `sbx rm` the sandbox.
- The `workspace` must be an absolute folder inside the caller's
  writable workspaces or an `--allow-root` folder, without `:`. It is
  checked by name before anything on the host
  is looked up, then resolved (so a symlink can't lead out of a root) and
  checked again right before the sandbox is made. Every refused folder
  gets the same answer, so a caller can't probe which host paths exist.
- The host runs at most 4 delegated tasks at once and keeps at most 12
  delegated sandboxes, counted across every server (each sandbox has its
  own). Runs still going when a server stops are stopped with it.
- Every delegated sandbox gets your host config for its agent and the mise
  kit, like `sbx run`, but no MCP server that runs `sbx-tools`, no
  registration of its own and no sbx gateway. None gets your host
  sign-ins; sign-ins come from sbx (above).
- The tools never run a host command and only touch sandboxes for folders
  this server allows, and the sandboxes you named with `--allow-sandbox`.
  Those run tasks with their own config, sign-ins and MCP servers, and are
  never created, stopped or removed by the server.
- A delegated agent sees only its workspace and the task text, nothing else
  from the conversation.

## Sign-ins

The delegated agent needs its own sign-in, set up once on the host: see
the table in [Agents that do the task](#agents-that-do-the-task). For omp
and agy, sandboxes of the same template share sign-ins; for the other
agents sbx's credential proxy serves the stored secret to every sandbox,
except kiro, which signs in per sandbox. When one model's quota runs out,
pass another in the `model` argument.
