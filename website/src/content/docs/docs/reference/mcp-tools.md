---
title: MCP tools
description: Every tool the delegation and 1Password servers give sandboxed agents.
---

Both servers run on the host and reach sandboxes through sbx's MCP gateway.
Agents pick the tools themselves; you ask in plain words. For each tool
below, "Ask" is a prompt that makes an agent call it, and "Arguments" is
what the agent then sends.

## Delegation (mcp)

Set up in [Delegation](/docs/guides/delegation/). Any agent that loads sbx's
MCP gateway can call these tools; the task goes to omp, agy or one of
sbx's built-in agents (see
[Which agents](/docs/guides/delegation/#which-agents)).

| Tool | What it does |
| --- | --- |
| `delegate` | Start a task with another coding agent in its own `dlg-` sandbox: `agent` (one of the values below; `shell` and anything else are refused), `task`, an optional `workspace` inside an `--allow-root` folder (or an empty scratch folder), `model` and `timeout_minutes` (default 20). With `sandbox`, run it in one of the user's own sandboxes allowed with `--allow-sandbox` instead. Returns at once with the run's name |
| `delegation_result` | Wait up to `wait_seconds` (default 25) for the agent's final answer; while it still works, return its latest output |
| `list_delegations` | List the delegated sandboxes for folders this server allows, with their agent and workspace, and the user's sandboxes allowed with `--allow-sandbox` |
| `remove_delegation` | Remove a delegated sandbox this server created for a folder it allows; never one of the user's own |

A delegation runs in the background because sbx's gateway drops a tool call
after about 50 seconds. The agent calls `delegate`, then
`delegation_result` until the answer comes back.

### delegate

Ask: "Have omp in its own sandbox run the tests in my-app and fix what
fails, then tell me what it changed."

| Argument | Default | Use it when |
| --- | --- | --- |
| `agent` | Required, unless `sandbox` is given | Whichever agent should do the work: `omp`, `agy`, `claude`, `codex`, `copilot`, `cursor`, `devin`, `docker-agent`, `droid`, `kiro` or `opencode`. With `sandbox`, leave it out (the sandbox's own agent runs) or give that same agent |
| `task` | Required | Always: it's all the other agent sees, so it must be complete |
| `sandbox` | None: a new `dlg-<agent>-<folder>` sandbox | The user asked for one of their own sandboxes by name, and allowed it with `--allow-sandbox`. The task runs with that sandbox's agent, config, sign-ins and MCP servers |
| `workspace` | An empty scratch folder per agent; with `sandbox`, that sandbox's primary workspace | The task needs a project. An absolute host folder inside an `--allow-root` folder, without `:`; with `sandbox`, also mounted in that sandbox at the same path |
| `model` | The agent's default | One model's quota ran out, or the task needs a stronger or cheaper one. A name that agent's `--model` takes: for agy, one from `agy models`; for opencode and docker-agent, `provider/model` |
| `timeout_minutes` | `20` (1 to 120) | The task is long, such as a full test run or a refactor |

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
1Password or this server itself (a loop); see
[the risks](/docs/guides/delegation/#what-a-task-in-your-sandbox-can-reach).

It answers at once: `Started dlg-omp-my-app. Call delegation_result with
name "dlg-omp-my-app" to get the answer`. The sandbox is named
`dlg-<agent>-<folder>` and is reused by the next task for the same agent and
folder; one task runs in it at a time.

It refuses, with an error the agent can pass on:

| Error | Why | What to do |
| --- | --- | --- |
| `... is not a folder inside the allowed folders` | The folder is missing, not a folder, outside every `--allow-root` folder, relative or holds a `:`. The text is the same in every case | Pass an absolute folder inside an allowed one |
| `sandbox dlg-... already exists for another folder` | Two folders map to one sandbox name (such as `My App` and `my_app`) | The user runs `sbx rm dlg-...` on the host |
| `4 delegated tasks are already running` | One server runs at most 4 tasks at once | Wait for one with `delegation_result` |
| `this server already has 12 delegated sandboxes` | One server keeps at most 12 sandboxes | Remove one with `remove_delegation` |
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
when `model` is set. omp, agy and claude get the sandbox `sbx-tools run`
makes; the others get plain `sbx create <agent>`. Every one is created with
`--static-mcp none`.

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

## 1Password (op-mcp)

Set up in [1Password for agents](/docs/guides/1password/). **No tool returns
a secret value**: not the lists, not the descriptions, not the write tools
(they return references and names), and not errors.

| Tool | What it does | Available |
| --- | --- | --- |
| `op_list_vaults` | List the vaults it may use, with IDs; `[write]` marks those the service account can write items in | always |
| `op_list_items` | List items in a vault: title, ID, category, tags. No values | always |
| `op_describe_item` | Show an item's fields: label, type, section and `op://` reference. No values | always |
| `op_list_environments` | List the 1Password Environments it may use | always (needs the CLI beta) |
| `op_describe_environment` | List an Environment's variable names. No values | always (needs the CLI beta) |
| `op_create_vault` | Create a new vault; returns its name and ID | always (works if the service account has `--can-create-vaults`) |
| `op_create_item` | Create an item; any field can be a random value the agent never sees | always (works where the service account can write items) |
| `op_update_item` | Change one field of an item, or set it to a new random value | always (works where the service account can write items) |
| `op_create_environment` | Create an Environment | always (needs the CLI beta; works if 1Password lets the service account) |
| `op_set_environment_variable` | Add or change a variable, or set it to a random value | always (needs the CLI beta; works where the service account can write) |

Every tool is always listed. What agents can write is what the service
account can write, within `--vault` and `--environment`: 1Password decides
each write, and a refusal comes back as "the service account can't write to
vault X". Nothing can be deleted. For a read-only server, give the service
account read-only access in 1Password.
To use a secret, the agent writes its `op://` reference into config, and you
resolve it outside the sandbox with `op run` or `op inject`.

### Read tools

| Tool | Ask | Arguments |
| --- | --- | --- |
| `op_list_vaults` | "Which 1Password vaults can you use?" | `{}` |
| `op_list_items` | "List the API credentials in the Agents vault." | `{"vault": "Agents", "category": "API Credential"}` |
| `op_describe_item` | "Find the Stripe test key in 1Password and put its reference in `.env.op`." | `{"vault": "Agents", "item": "Stripe test"}` |
| `op_list_environments` | "Which 1Password Environments can you see?" | `{}` |
| `op_describe_environment` | "Which variables does the my-app-staging Environment have?" | `{"environment": "my-app-staging"}` |

- `op_list_items` takes `vault` (required), and `tag` or `category` to
  narrow a long vault. Neither may start with `-`.
- `op_describe_item` takes `vault` and `item`, each a name or ID. It
  returns each field's `op://` reference, such as
  `op://Agents/Stripe test/credential`. An item `op` finds in another
  vault (an ID or link can point anywhere the service account sees) is
  refused: "that item is not in vault Agents".
- `op_describe_environment` takes `environment`, a name or ID.

### Write tools

Each value can be given, or generated with `generate: true`: 1Password
stores a random 32-character value and the agent never sees it. Pass one
of `value` and `generate`, not both. Fields are concealed unless the agent
passes `"concealed": false`.

`op_create_item`. Ask: "Create a my-app Postgres item in Agents with
username app and a generated password, and put the references in
`.env.op`." `category` is one of `api_credential`, `password`, `login`,
`secure_note` or `database`; `fields` holds 1 to 50 fields; `tags` is
optional. It returns the new fields' references.

```json
{
  "vault": "Agents",
  "title": "my-app Postgres",
  "category": "database",
  "fields": [
    { "label": "username", "value": "app", "concealed": false },
    { "label": "password", "generate": true }
  ],
  "tags": ["my-app"]
}
```

`op_update_item`. Ask: "Rotate the my-app Postgres password to a new
random value." `reference` names an existing field.

```json
{ "reference": "op://Agents/my-app Postgres/password", "generate": true }
```

It sends the whole item back to 1Password with that one field changed, so
it reads the item's version again just before writing; if someone changed
the item in between, nothing is written and the error says to call it
again.

`op_create_vault`. Ask: "Make a 1Password vault called my-app-preview
and store a generated session secret in it." `name` is required and must
not be a vault the service account already sees (by name or ID);
`description` and `icon` (one of the keywords `op vault create --icon`
takes, such as `gears` or `vault-door`) are optional. It returns
`Created vault my-app-preview (ID).`, and the agent may then use
`op_create_item` and `op_update_item` there. It works only if the service
account was created with `--can-create-vaults`; otherwise it answers "this
service account token has no permission to create vaults".

```json
{ "name": "my-app-preview", "description": "Preview secrets", "icon": "gears" }
```

`op_create_environment`. Ask: "Create a 1Password Environment called
my-app-preview."

```json
{ "name": "my-app-preview" }
```

`op_set_environment_variable`. Ask: "Set SESSION_SECRET in
my-app-preview to a random value."

```json
{ "environment": "my-app-preview", "name": "SESSION_SECRET", "generate": true }
```

A value to store (a field or a variable) that holds an `op://` reference
must name an allowed vault: whoever resolves it later does so with their
own access.

When 1Password refuses a write, the error says "the service account can't
write to vault X" (or Environment X), with 1Password's reason. The fix is
a service account with write access there, not a different call or a flag:
see [What agents can write](/docs/guides/1password/#what-agents-can-write).
A vault or Environment outside `--vault` or `--environment` is refused
before 1Password is asked.

Each server (one per sandbox) runs `op` at most 30 times a minute; past
that, a call answers "rate limited: ... retry in Ns".
