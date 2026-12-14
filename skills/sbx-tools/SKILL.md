---
name: sbx-tools
description: Run AI coding agents (omp, agy, claude) in Docker Sandboxes with sbx-tools. Use when the user wants to start or re-attach to an `sbx run omp` / `sbx run agy` / `sbx run claude` sandbox, bring their MCP servers into one, install or set up sbx-tools, write a project's sbxenv.yaml, get a Claude subscription or agy sign-in working in a sandbox, hand a task to another agent in its own sandbox (sbx-tools mcp, `delegate`), or let sandboxed agents find and store 1Password secrets without ever seeing a value (sbx-tools op-mcp, `op_describe_item`).
---

# sbx-tools

`sbx-tools` starts the `omp` (Oh My Pi, with agy installed too) and `agy`
(Antigravity CLI) templates in Docker Sandboxes (`sbx`) microVMs, with the
user's host agent config copied in and secrets left on the host. Run every
command here **on the host**, unless the step says you are inside a sandbox.
`sbx-tools <command> --help` is the source of truth for flags.

## Install and set up

1. `sbx-tools --version`. If it's missing, install it with the user's OK:
   `curl -fsSL https://raw.githubusercontent.com/ricardodantas/sbx-tools/main/install.sh | sh`
   (or `brew install ricardodantas/tap/sbx-tools`, `cargo binstall sbx-tools`).
2. `sbx-tools setup`. It adds `eval "$(sbx-tools shell-init)"` to the shell
   rc, adds `ghcr.io/ricardodantas/sbx-tools/` to sbx's `kit.allowedSources`
   (an empty list `[]` it leaves alone and prints the command to run),
   registers again any sbx-tools MCP server that sbx starts from an old
   version's path (`--no-mcp-refresh` skips that) and installs this skill
   (`--no-skill` skips that); re-running it changes nothing. The hook loads in a new shell, so in the current one call
   `sbx-tools run …` directly.

Done when `sbx-tools setup` reports the shell hook and the kit images as
already in place.

## Start an agent

From the project folder: `sbx run omp` (or `sbx-tools run omp`; `agy` the
same way). The first run creates sandbox `<template>-<folder>`; later runs
re-attach to it. `sbx run claude` starts sbx's built-in Claude Code and adds
the user's remote MCP servers from `~/.claude.json` (headers and URL
credentials stay on the host without `--with-credentials`, as do keys in
omp/agy config files); a `claude-<folder>` sandbox made by
plain `sbx run claude` needs `sbx rm` once.

- Agent arguments go after `--`: `sbx run omp -- --model sonnet`.
- Options before `--`: `--name NAME`, `--no-mise` (leave out the mise kit),
  `--no-sync` (copy no host config), `--dry-run` (print the sbx commands),
  folders to mount as `PATH[:TARGET][:ro]` (the first is the workspace,
  default `.`, so pass `.` before extra folders). Any other flag goes to
  `sbx create`.
- Create-time options only apply when the sandbox is created. To change
  them on an existing one: `sbx rm <name>`, then run again.
- An existing sandbox is only reused from the folder it was made for. If
  another folder has the same name ("already exists for another folder"),
  pass `--name NAME`, or `sbx rm` the old sandbox.
- `--with-credentials` copies the host's agent sign-ins into the sandbox.
  Pass it only when the user asks for it.

## Credentials

- **Claude subscription in omp**: stored once in sbx (`sbx setup` or
  `sbx secret set`) plus an approved `anthropic` binding, which the first
  interactive `sbx run omp` asks for. The token stays in sbx's proxy; omp
  sees a placeholder. A 401 "x-api-key header is required" means the
  binding isn't approved.
- **agy**: no credential sbx can hold. The user signs in once inside
  `sbx run agy`; sandboxes of that template share the sign-in.
- **Blocked host**: the sandbox allows a fixed network list. The user runs
  `sbx policy allow network <host>` on the host.

## Project file

`sbx-tools init --yes --agent omp` writes `sbxenv.yaml` (default kit:
mise; `--kit REF` repeatable, `--no-kits`, `--name`, `--force`). Without
`--yes` it asks interactively, so use `--yes` when you run it yourself.

## Hand a task to another agent

On the host, once:
`sbx mcp add sbx-tools --command sbx-tools --args mcp,--allow-root,$HOME/dev`,
then start the caller with `--static-mcp sbx-tools` or
`sbx mcp load sbx-tools --sandbox <name>`. To check it: `sbx mcp ls` on
the host lists `sbx-tools` as `ready` (`sbx mcp inspect sbx-tools` shows
its command and arguments); in the sandbox, your tools should include
`delegate`, `delegation_result`, `list_delegations` and
`remove_delegation`. If they don't, the sandbox was made without the
server: the user runs `sbx mcp load sbx-tools --sandbox <name>`. After an
upgrade of sbx-tools, `sbx-tools setup` (run by the installers) registers
again any sbx-tools server that sbx starts by a full path to an old version,
keeping its arguments; `sbx-tools mcp refresh [--dry-run]` does it by hand.
One registered as the name `sbx-tools` needs nothing: sbx looks it up on its
PATH at each start. Either way, a server already running for a sandbox
keeps the old version (and one registered again has its tools refused)
until the user runs `sbx mcp load NAME --sandbox <name>`; restarting the
sandbox isn't enough.

The caller can be any agent whose sandbox loads sbx's MCP gateway (omp
and agy do; Docker documents claude, codex, devin, kiro and opencode; only
omp is tested as the caller). If `delegate` isn't among your tools, this
agent can't delegate. The task runs in `omp`, `agy`, or any agent sbx
runs: `claude`, `codex`, `copilot`, `cursor`, `devin`, `docker-agent`,
`droid`, `kiro`, `opencode` (headless, tool use approved). `shell` is
refused.

Inside the calling sandbox, the MCP tools:

1. `delegate` {agent, task, workspace?, model?, timeout_minutes?,
   sandbox?} returns at once with a run name. By default it creates its
   own sandbox, `dlg-<agent>-<folder>`, even if the user named another
   sandbox. The task text is all the other agent
   sees, so make it complete. `workspace` must be an absolute folder,
   without `:`, inside an `--allow-root` folder; without it the agent gets
   a scratch folder. At most 4 tasks run at once and at most 12 delegated
   sandboxes are kept: `remove_delegation` frees one. "already exists for
   another folder" means two folders map to one sandbox name; the user
   removes that sandbox on the host with `sbx rm NAME`.
   **A sandbox the user already has** ("ask omp-sbx to ..."): pass
   `sandbox: "omp-sbx"` and leave `agent` out. It works only if the server
   was registered with `--allow-sandbox omp-sbx`; otherwise the error says
   so, and you tell the user to register it again with
   `--args mcp,...,--allow-sandbox,omp-sbx` (don't fall back to a new
   sandbox without asking). To give a sandbox a name for this, the user
   creates it with `sbx run <agent> --name NAME` (default
   `<agent>-<folder>`; renaming means `sbx rm` and creating it again;
   `dlg-` names can't be allowed). The sandbox's own agent, workspace (a
   `workspace` must be mounted in it), config, sign-ins and MCP servers
   are used, so the task can reach 1Password or this server there. Never
   name the sandbox you are running in. `remove_delegation` never removes
   it.
2. `delegation_result` {name, wait_seconds ≤ 40}: poll until the answer
   comes back. "still working" means call it again. sbx's gateway drops
   calls that take longer than about 50 seconds, which is why `delegate`
   doesn't wait.
3. `list_delegations`, `remove_delegation` {name}: list or delete the
   delegated sandboxes for folders this server allows (the list also shows
   the user's allowed sandboxes, which can't be removed).

On a quota error ("Individual quota reached"), call `delegate` again with
another `model` (for agy, a name from `agy models`; for opencode and
docker-agent, `provider/model`). A failed run returns the agent's error and
how that agent signs in (for example `sbx secret set openai --oauth` for
codex, `sbx secret set github --command 'gh auth token'` for copilot,
`sbx exec -it dlg-kiro-<folder> kiro-cli login --use-device-flow` for kiro);
pass that line to the user, who runs it on the host. omp, agy, claude and
copilot are tested end to end; codex runs with its sbx sign-in and takes
`model`, but a full answer is unconfirmed (the test account hit its Codex
usage limit); the other agents' commands were checked in a sandbox without
a sign-in.

## 1Password through a service account

`sbx-tools op-mcp` gives sandboxed agents 1Password while the service
account token stays on the host, and **never returns a secret value**:
there is no tool for it and no flag to add one. Full guide: `docs/1password-mcp.md` in
the sbx-tools repo. On the host, once (the user creates the service
account and stores its token in 1Password):

`sbx-tools op-mcp add --token-ref "op://Private/<item>/credential" --vault <vault>`

It checks the token and vaults, then runs `sbx mcp add` (`--dry-run`
prints that command). The token comes from a 1Password item
(`--token-ref`, recommended; may ask the user to unlock 1Password once per
sandbox) or a 0600 file (`--token-file PATH`, no prompts), or, with neither
flag, `OP_SERVICE_ACCOUNT_TOKEN`: `add` checks it from the user's shell and
registers no token flag, but the server reads it from the sbx daemon's
environment, so it works only if the daemon was started with it set. Add
`--op-bin <1Password CLI beta>` for Environments, and `--replace` to change
an existing registration. Writes need no flag: agents can create and
update items, vaults and Environments wherever the service account can
write (within `--vault` and `--environment`), and nothing can be deleted.
For a read-only server, the user gives the service account read-only access
in 1Password (a new service account; 1Password can't change one). Then start the
sandbox with `--static-mcp 1password` or `sbx mcp load 1password --sandbox
<name>`. Warn the user that a sandbox created **without** `--static-mcp`
can add any registered server itself (sbx's `mcp-add`), this one included.

Inside the sandbox: `op_list_vaults`, `op_list_items` {vault},
`op_describe_item` {vault, item}, `op_list_environments`,
`op_describe_environment` {environment} return names and `op://`
references. To use a secret, write its reference into the project's
config (for example `.env.op` with `NAME="op://vault/item/field"`) and
tell the user to run the command outside the sandbox with
`op run --env-file .env.op -- <command>` or `op inject`. Reference only
the vaults `op_list_vaults` shows, and remind the user to check the
references before resolving them with their own 1Password session (it can
reach vaults the server doesn't allow), or to resolve them with the
service account token. Never ask the user for a value, and never try to
recover one. `op_create_vault` {name, description?, icon?} (always
listed) makes a new vault and returns its name and ID; it refuses a name
that is already a vault, and you may then create and update items in it.
`op_list_vaults` marks [write] the vaults the service account can write
items in. Writes (always listed): `op_create_item` {vault, title,
category, fields: [{label, value | generate: true}]}, `op_update_item`
{reference, value | generate}, `op_create_environment` {name},
`op_set_environment_variable` {environment, name, value | generate}.
`generate: true` stores a random value and never returns it. Nothing can
be deleted. "the service account can't write to vault X" (or Environment
X) means 1Password refused: tell the user the service account needs write
access there, rather than working around it. "not allowed here" means the
registration's `--vault` or `--environment` leaves it out. "that item is not in vault X" means the item ID or link
points into another vault. "this service account token has no permission
to create vaults": tell the user the service account needs
`--can-create-vaults` (a new one; 1Password can't change it). "a vault
called X already exists": pick another name, don't retry with variants of
an existing vault's name. "rate limited ... retry in Ns" (30 `op` runs a
minute per server): wait, don't loop. "the item changed in 1Password while
it was being updated": nothing was written; call `op_update_item` again.
