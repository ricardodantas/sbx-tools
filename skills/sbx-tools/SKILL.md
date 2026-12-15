---
name: sbx-tools
description: Run any Docker Sandboxes agent (claude, codex, copilot, opencode and the rest, or the omp and agy templates) with the user's skills, subagents and MCP servers, using sbx-tools. Use when the user wants to start or re-attach to an `sbx run <agent>` sandbox, bring their skills, subagents or MCP servers into one, install or set up sbx-tools, write a project's sbxenv.yaml, get a Claude subscription or agy sign-in working in a sandbox, hand a task to another agent in its own sandbox (sbx-tools mcp, `delegate`), or use 1Password secrets with `op` inside a sandbox through a service account token (OP_SERVICE_ACCOUNT_TOKEN).
---

# sbx-tools

`sbx-tools` starts any agent sbx ships in a Docker Sandboxes (`sbx`)
microVM with the user's own host config for that agent (skills, subagents,
MCP servers), the mise toolchain kit and secrets left on the host. It also
ships two extra agents as templates: `omp` (Oh My Pi, with agy installed
too) and `agy` (Antigravity CLI). Run every
command here **on the host**, unless the step says you are inside a sandbox.
`sbx-tools <command> --help` is the source of truth for flags.

## Install and set up

1. `sbx-tools --version`. If it's missing, install it with the user's OK:
   `curl -fsSL https://raw.githubusercontent.com/ricardodantas/sbx-tools/main/install.sh | sh`
   (or `brew install ricardodantas/tap/sbx-tools`, `cargo binstall sbx-tools`).
2. `sbx-tools setup`. It adds `eval "$(sbx-tools shell-init)"` to the shell
   rc, adds `ghcr.io/ricardodantas/sbx-tools/` to sbx's `kit.allowedSources`
   (an empty list `[]` it leaves alone and prints the command to run),
   registers again any `sbx-tools mcp` server that sbx starts from an old
   version's path (`--no-mcp-refresh` skips that) and installs this skill
   (`--no-skill` skips that); re-running it changes nothing. The hook loads in a new shell, so in the current one call
   `sbx-tools run …` directly.

Done when `sbx-tools setup` reports the shell hook and the kit images as
already in place.

## Start an agent

From the project folder: `sbx run AGENT` (or `sbx-tools run AGENT`), for
any sbx agent (claude, codex, copilot, cursor, devin, docker-agent, droid,
kiro, opencode) or the omp and agy templates. The first run creates sandbox
`<agent>-<folder>`; later runs re-attach to it. Each agent gets its own
host skills, subagents and MCP servers (copied in, and merged into its MCP
file with `sbx exec` for sbx's agents, keeping sbx's `mcp-gateway`): remote
servers, and local ones that run `npx`, `uvx`, `bunx`, `node`, `python3`,
`uv` or `bun` (other local servers stay on the host; the log names the
`sbx mcp add` command to serve one through sbx's gateway). Literal header,
env and URL secrets stay on the host without `--with-credentials` (claude,
omp and agy only; refused for the rest). A sandbox made by plain
`sbx run AGENT`, or by sbx-tools 1.18 or 1.19 for an agent other than
claude, omp and agy, has no staging mount and needs `sbx rm` once
(sbx-tools says so). Where each agent's config comes from:
https://sbxtools.dev/docs/reference/agents/.

- `shell` has nothing to bring: `sbx run shell` stays sbx's own command;
  `sbx-tools run shell` adds the mise kit and the 1Password token.
  `command sbx run AGENT` is plain sbx for any agent.
- claude, codex, cursor and opencode sandboxes are made with
  `--skills off` when skills sync: the host skills replace sbx's skills
  store there. A user-passed `--skills` keeps the store and skips the
  host skills for that folder.
- cursor: approve a new MCP server with `cursor-agent mcp enable NAME` (or
  start it with `--approve-mcps`). opencode: after a run that changed its
  servers, `sbx exec NAME opencode service restart`.
- Agent arguments go after `--`: `sbx run omp -- --model sonnet`.
- Options before `--`: `--name NAME`, `--no-mise` (leave out the mise kit),
  `--sync LIST` (comma list of `skills`, `agents`, `mcp`, `rules`, or
  `none`; default `skills,agents,mcp`, or `SBX_TOOLS_SYNC`; `rules` adds
  the host rules file as a marked block), `--no-sync` (same as
  `--sync none`), `--no-op-token` (don't pass
  `OP_SERVICE_ACCOUNT_TOKEN` in), `--dry-run` (print the sbx commands and
  the staged totals), folders to mount as `PATH[:TARGET][:ro]` (the first is the workspace,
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
- **sbx's own agents**: a key or sign-in the user stores in sbx
  (`sbx secret set openai --oauth` for codex, for example), served by
  sbx's proxy, or a sign-in inside the sandbox. The delegation section
  below has the line per agent.
- **Blocked host**: the sandbox allows a fixed network list. The user runs
  `sbx policy allow network "<host>:443" --sandbox NAME` on the host. A
  sandbox created before a mise kit release lacks the hosts that release
  added; `sbx-tools run` names them when it re-attaches.

## Project file

`sbx-tools init --yes --agent omp` writes `sbxenv.yaml` (default kit:
mise; `--kit REF` repeatable, `--no-kits`, `--name`, `--force`). Without
`--yes` it asks interactively, so use `--yes` when you run it yourself.
For omp and agy the file copies the host config before each start; for
sbx's own agents it only adds the kits (their copy runs after the sandbox
starts, where `sbx env run` has no host step), so use `sbx run AGENT` when
the user wants their config there.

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
and agy do; sbx adds it to claude, codex, copilot, devin, kiro and
opencode; only omp is tested as the caller). If `delegate` isn't among your tools, this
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
   are used, so the task can reach any MCP server loaded there, this one
   included. Never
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

## 1Password in the sandbox

Agents run the real `op` inside the sandbox, signed in as a 1Password
service account through `OP_SERVICE_ACCOUNT_TOKEN`. Full guide: `docs/1password.md` in the sbx-tools repo.

On the host (the user does this; never handle the token yourself):

1. The user creates a service account limited to an agents vault,
   read-only unless agents must write:
   `op service-account create sbx-agents --vault Agents:read_items --expires-in 30d`,
   and saves the token it prints in their own 1Password.
2. The user exports `OP_SERVICE_ACCOUNT_TOKEN` in the shell, then runs
   `sbx-tools run <agent>`: it adds `-e OP_SERVICE_ACCOUNT_TOKEN` (by name,
   never the value) when the sandbox is **created**, and says so on stderr.
   `--no-op-token` skips it. An existing sandbox keeps its old token (or
   none): to change it, `sbx rm <name>` and run again. The delegation
   server passes the token from sbx's daemon environment to the sandboxes
   it creates.
3. The mise kit installs `op` on first use and allows the 1Password hosts.
   Without it, `op` and the hosts (`*.1password.com:443` and the others in
   the guide) must be added by hand.

Inside the sandbox:

- Check with `test -n "$OP_SERVICE_ACCOUNT_TOKEN" && op whoami`. If the
  token is missing, tell the user to export it on the host and recreate the
  sandbox; don't ask them to paste it into the chat.
- **Never print a secret value**: not to the terminal, a file, a commit, a
  note or the chat. Never echo, log or copy `OP_SERVICE_ACCOUNT_TOKEN`.
- Prefer `op run`, which resolves `op://` references only for the command
  and masks them in its output:
  `HCLOUD_TOKEN=op://Agents/Hetzner/credential op run -- hcloud server list`,
  or `op run --env-file .env.op -- <command>` with `NAME=op://vault/item/field`
  lines (references are safe to commit; values are not).
- `op read op://vault/item/field` only piped straight into the tool that
  needs it. Find items with `op item list --vault <vault>` and fields with
  `op item get <item> --vault <vault> --format json`, reading field labels
  and references, not values.
- Writes (`op item create`, `op item edit`) work only where the service
  account has `write_items`; a permission error means it doesn't. Tell the
  user rather than working around it. Never delete items unless asked.
- Rate limits: `(429) Too Many Requests` means an hourly per-token or daily
  per-account limit is spent; it says when to retry. Don't loop or retry
  sooner. Check with `op service-account ratelimit`. In long sessions,
  resolve once: wrap the long-running process in `op run` instead of
  calling `op` per command.
- For a key the user wants you never to see, point them at
  `sbx secret set-custom --host <api host> --env <VAR> --ref op://...` on
  the host (experimental; HTTP headers only; it didn't swap the value in
  an earlier test on sbx v0.56.0, so it needs checking first).
