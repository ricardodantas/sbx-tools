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
| `answer_delegation` | Send the answer to a question another agent typed into this chat: `id` and `answer`. Only on a sandbox's own registration (`--caller`) |

When the user has a chat of the agent open (see [Follow it in a
chat](/docs/guides/delegation/#follow-it-in-a-chat)), `delegate` types the
task into that chat instead of starting a sandbox, and the agent there
answers with `answer_delegation`.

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
| `follow_up` | None: a new task | The next turn of a finished run, in the same agent session, so the agent keeps its context. Give the run's name and the `task`; agent, sandbox and workspace come from that run. Only for a run that went over ACP; the session stays open 10 minutes, and agents that can load a session (all but kiro) continue it after that within the same server |
| `mode` | `auto`: an open chat of that agent the caller may ask (on the same project, or allowed with `--ask`), else a `dlg-` sandbox | `chat` to ask only in an open chat (refused when none is, unless the server has `--rex` on a Mac: then it opens one for the user in a Rex tab), `headless` to never use one. An open chat works in its own folder with its own model, so `auto` skips chats when `model` is given, or a `workspace` other than `scratch` or the chat's own folder |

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

A follow-up, once the first answer is back: the next turn in the same
session, so the agent remembers the first.

```json
{ "follow_up": "dlg-omp-my-app", "task": "Now add a test for the bug you fixed." }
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
far). Call delegation_result again.` with the end of its transcript. When
it finishes, it returns the agent's answer: over ACP, its last message of
the turn, followed by any denied permission requests. If the agent exits with an error
(for example it isn't signed in), the answer gives the end of its output
and how that agent signs in, such as `sbx secret set openai --oauth` for
codex.

### What each agent runs

Every agent gets the sandbox `sbx-tools run` makes, with your host skills,
subagents and MCP servers for it, created with `--static-mcp none`; for
`claude` and `codex` it is made from the `claude-acp` and `codex-acp`
templates. Then `delegate` runs the agent one of two ways, never through a
shell:

- **Over ACP** ([Agent Client Protocol](https://agentclientprotocol.com)),
  for the agents marked so below: `sbx exec -i -w WORKSPACE SANDBOX
  <ACP command>`, and the server speaks JSON-RPC to it: `initialize` (no
  file or terminal access offered), `session/new` in the workspace, the
  task as `session/prompt`. The task is never on a command line. `model`
  sets the session's model option. The session stays open 10 minutes for
  a `follow_up`.
- **Headless**, for the others, and for a `dlg-claude-*` or `dlg-codex-*`
  sandbox made from sbx's own image before the templates: the command
  below, with `TASK` as a single argument and `--model M` before it.

| `agent` | ACP command | Runs | Headless command |
| --- | --- | --- | --- |
| `omp` | `sbx-launch omp acp` | ACP | `sbx-launch omp -p TASK` |
| `agy` | `sbx-launch agy acp` | ACP | `sbx-launch agy -p TASK --dangerously-skip-permissions` |
| `claude` | `claude-agent-acp` (the `claude-acp` template) | ACP | `claude -p --dangerously-skip-permissions -- TASK` |
| `codex` | `codex-acp` (the `codex-acp` template) | ACP | `codex exec --dangerously-bypass-approvals-and-sandbox --skip-git-repo-check -- TASK` |
| `copilot` | `copilot --acp --stdio` | ACP | `copilot --yolo --no-ask-user -s --prompt=TASK` |
| `cursor` | `cursor-agent acp` | headless | `cursor-agent -p --force --trust --output-format text -- TASK` |
| `devin` | `devin acp` | headless | `devin --permission-mode dangerous --respect-workspace-trust=false -p -- TASK` |
| `docker-agent` | `docker-agent serve acp` | headless | `docker-agent run default --exec --yolo --last -- TASK` |
| `droid` | `droid exec --output-format acp` | headless | `droid exec --skip-permissions-unsafe -- TASK` |
| `kiro` | `kiro-cli acp --trust-all-tools` | headless | `kiro-cli chat --no-interactive --trust-all-tools --trust-workspace -- TASK` |
| `opencode` | `opencode acp` | headless | `opencode run --auto -- TASK` |

The six headless ones switch to ACP once a signed-in run passes end to end.
If an ACP command exits before it says anything (an image without it), the
run says so in its log and runs the headless command instead.

**Permission requests** an agent sends over ACP are answered by where it
runs: approved in a `dlg-` sandbox (where tool use is approved anyway, and
the session is put in the agent's approve-all mode when it has one),
denied in one of the user's own sandboxes, whose own settings didn't
approve that tool. Denied requests are listed at the end of the answer:
`codex asked to run npm install; denied`.

In an open chat, `delegate` returns `Sent the question to the open codex
chat in codex-my-app, where the user sees it; codex answers there.`, and
`delegation_result` (with that sandbox's name) returns `codex answered in
its chat in codex-my-app:` and the answer. With no answer within
`timeout_minutes` it returns `No answer yet; the question is in
codex-my-app's chat.`, adding that the user needs to press Enter there
when the chat didn't show the pasted text (a menu was open, or the user
was typing). A chat takes one question at a time and holds 3 more; a
fourth gets `codex-my-app's chat already has 3 questions waiting`. An ask
that would loop back to the caller, or a third hop, is refused and says
which question to answer instead.

When `auto` found no open chat for an agent that has one (omp, agy,
claude, codex, copilot), the answer ends with how to follow the next
question in a chat: `(No codex chat is open on this project, so it ran in
dlg-codex-my-app. To follow the next question in a chat, the user can open
sbx run codex in /srv/dev/my-app.)`

### answer_delegation

The agent in a chat calls it after a message like this appears in its
chat:

```text
[sbx-tools] claude-my-app asks (id 7f3a0c1d9e8b4a2f6c5d1e0b9a8f7c6d):
Review the uncommitted changes in this repository.

When you have the answer, call the answer_delegation tool with id "7f3a0c1d9e8b4a2f6c5d1e0b9a8f7c6d" and your full answer as answer. The asking agent only sees what you send with that tool.
```

```json
{ "id": "7f3a0c1d9e8b4a2f6c5d1e0b9a8f7c6d", "answer": "Two issues: ..." }
```

It returns `Sent your answer to claude-my-app.` It is only listed on a
sandbox's own registration (`sbx-tools mcp --caller NAME`), and accepts an
answer only for a question asked to that sandbox, once, before the asker
stopped waiting; the answer keeps its first 100,000 characters.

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
with the agent and state of the last task in this session. Open chats the
caller may ask come last: `codex-my-app  open chat of codex  (delegate
with agent codex asks it there, where the user sees it)`.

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
