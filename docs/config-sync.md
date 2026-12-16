# Config sync: your agent config, inside the sandbox

Every agent `sbx-tools run` takes, sbx's own and this repo's two
templates, opens with the skills, subagents and MCP servers you already set
up on the host for that agent; rules come too with `--sync rules`. The `omp`
and `agy` templates also bring their rules, models and settings. This page
describes how. The user-facing list of each agent's folders is the
[supported agents page](https://sbxtools.dev/docs/reference/agents/)
(`website/src/content/docs/docs/reference/agents.md`, checked against
`cli/src/agents.rs` by a unit test).

## Why it needs work

`sbx` does not import user-level agent config. From the
[sbx FAQ](https://docs.docker.com/ai/sandboxes/faq/): hooks, settings and
other files under directories such as `~/.claude` stay on the host. The only
exception is shared skills (`sbx skills`). Project-level config in the
workspace is visible, because the workspace is mounted.

So a fresh sandbox starts with an empty `~/.claude/skills`, `~/.codex`,
`~/.omp` or `~/.gemini`.

## What sbx gives us to work with

| Mechanism | What it does | Limits |
| --- | --- | --- |
| Extra workspace `PATH:TARGET[:ro]` on `sbx create` / `sbx run` | Binds any host directory (or, read-only, a single file) at a sandbox path we choose. | Set at create. The host path must be given every time, so it needs a wrapper (`sbx-tools`) or an env file. |
| `host-mount@1` + `--mount HOST:PATH` | The kit declares a sandbox path; sbx backs it with a managed host folder (shared across sandboxes of the kit, kept after `sbx rm`) or with a folder you pass. | The kit picks the sandbox path, not the host path. No read-only option. |
| `lifecycle@1` `install` / `startup` / `files` | Runs commands at create and on every boot, writes files. | `startup` must be idempotent and runs alongside the agent. Runs as `agent` unless `user:` says otherwise. |
| `credential@1` | The host proxy injects API keys or OAuth tokens into outgoing requests; the sandbox only sees a placeholder. | Only for services declared in the kit. |
| `sbxenv.yaml` (`sbx env`, experimental) | Records workspace, kits, env, extra workspaces and host-side lifecycle commands in a file. | Expands only project-relative paths, so it can't point at `$HOME`. |

## Options considered

**A. Bind the host config folders read-write** (`~/.omp:/home/agent/.omp`).
Simple, and edits flow back. Rejected:

- The sandboxed agent can read and change every token and key in those
  folders, which defeats the point of a sandbox.
- omp and agy keep live SQLite databases with WAL files in these folders.
  Two processes writing the same SQLite file across the VM file share is a
  corruption risk.
- Host config holds macOS paths (`/Users/<you>/...`), and symlinks that point
  outside the folder. The FAQ notes a sandboxed agent can't follow symlinks
  to host paths.

**B. Stage on the host, mount read-only, copy in on start.** Built (plan
decision D5):

1. `sbx-tools` copies an **allowlist** of config from each agent folder into
   a private staging folder on the host, following the symlinks the user
   made (see [Symlinks](#symlinks)). Secrets and agent state are never
   copied, and secrets in config files are taken out (see below).
2. The sandbox mounts the staging folder read-only at a fixed target:
   `<staging>:/run/host-config:ro`.
3. The template's entrypoint, `sbx-launch`, runs `sbx-config-sync` before it
   starts the agent. The sync copies `/run/host-config/` into
   `/home/agent` and rewrites the host home path. This is not a
   `lifecycle@1` `startup` hook: startup hooks run alongside the live
   session, so the agent could read its config before the copy finished.

This gives: no secrets in the sandbox unless you ask, no shared SQLite
files, no write-back, symlinks already resolved, and the latest host config
on every `sbx run omp`.

**C. `sbxenv.yaml`.** Also built, for people who start sandboxes with
`sbx env run`. `sbx-tools init` writes the file (see
[below](#with-sbxenvyaml)).

## Host side: `sbx-tools run AGENT`

`sbx run AGENT` reaches this command, for every agent with a row but
`shell`, through the shell function that `eval "$(sbx-tools shell-init)"`
defines (its patterns come from the table). Code: `cli/src/run.rs`.

```console
$ sbx-tools run AGENT [--name NAME] [--with-credentials] [--sync LIST] [--no-sync] [--no-mise] [--dry-run] [SBX_CREATE_FLAGS...] [PATH[:TARGET][:ro]...] [-- AGENT_ARGS...]
```

`--sync LIST` picks the parts: a comma list of `skills`, `agents`
(subagents), `mcp` and `rules`, or `none` (`--no-sync`). Unset, it is
`SBX_TOOLS_SYNC`, else `skills,agents,mcp`. Templates copy their whole
list unless it is `none`.

1. Resolve the sandbox name: `--name`, else `<template>-<project folder>`,
   lowercased to `[a-z0-9-]`, at most 63 characters.
2. Stage config into `${XDG_CACHE_HOME:-$HOME/.cache}/sbx-tools/<name>/config`
   (mode `0700`) with `sbx-tools stage`. `--sync none` leaves it empty
   (still mounted, so a later run can sync). `shell` stages nothing. The
   sibling `auth/` folder is empty unless `--with-credentials` is passed.
   Both folders are emptied and refilled in place, so a running sandbox
   keeps its mounts. A `--name` must be up to 63 letters, digits, `.`, `_`
   and `-`, not starting with `.` or `-`, so it can't leave the cache
   folder; a cache folder that is a symlink or belongs to another user is
   refused.
3. If `sbx inspect <name>` finds no sandbox, create one:
   `sbx create --name <name> [SBX_CREATE_FLAGS] --kit ghcr.io/ricardodantas/sbx-tools/mise:1 ghcr.io/ricardodantas/sbx-tools/<template>:1 <PATH>... <config>:/run/host-config:ro <auth>:/run/host-auth:ro`.
   `--no-mise` drops the mise kit. The first `PATH` (default `.`) is the
   workspace. For sbx's own agents the image is the agent name (`claude`,
   `codex`, ...); `claude-acp` and `codex-acp` take this project's image.
   For claude, codex, cursor, opencode and the two ACP images, `--skills off` is
   added when skills are synced and the create flags have no `--skills`:
   sbx otherwise mounts its skills store read-only over their skills folder
   (plan decision 9).
4. Allow the remote MCP hosts found in the staged config, for this sandbox
   only (`sbx-tools allow-mcp-hosts`, below).
5. For sbx's own agents, copy and merge (`run::sync_into`; see
   [sbx's own agents](#sbxs-own-agents-sbx-exec)).
6. Hand the terminal to `sbx run --name <name> [-- AGENT_ARGS]`.

On re-attach, steps 2, 4 and 5 still run, so the next agent launch picks up
host changes. Step 3 is skipped, so kits, create flags and workspaces only
take effect when the sandbox is created; `sbx rm` it to change them.

`--dry-run` prints the `sbx` commands instead of running them (it still
stages, and logs the staged totals against the limits below, but runs no
host program: `--with-credentials` skips `omp auth export`). Environment overrides: `SBX_OMP_KIT`, `SBX_AGY_KIT` and
`SBX_MISE_KIT` replace the kit references, `SBX_BIN` the `sbx` binary.

The building blocks are commands too:

- `sbx-tools stage AGENT DIR` makes `DIR` hold exactly the allowlisted
  config for `AGENT` (secrets in config files taken out), plus
  `.sbx-meta` (`host_home=<your $HOME>`) and `.gitignore` (`*`). See
  [The staging folder](#the-staging-folder) for how it treats `DIR`.
- `sbx-tools allow-mcp-hosts DIR SANDBOX [--dry-run]` reads the MCP config
  files `stage` writes under `DIR` (`.omp/agent/mcp.json`,
  `.gemini/config/mcp_config.json`, `.gemini/antigravity/mcp_config.json`,
  and `.sbx-tools/mcp/<agent>.json` for each of sbx's agents), collects the
  `url`, `serverUrl` and `httpUrl` of each `mcpServers` entry, and runs
  `sbx policy allow network <host:port,...> --sandbox SANDBOX`. A host
  passes only when the user's own MCP config on the host names it too
  (every agent's MCP file under `$HOME`, in its own format:
  `~/.claude.json`, `~/.codex/config.toml`,
  `~/.config/opencode/opencode.json` and the rest of the table), since `DIR` may be in a project a sandbox
  writes; skipped hosts are logged. Only public DNS names and public IPv4
  addresses pass: no `localhost`, private, loopback, link-local or CGNAT
  addresses, IPv6 literals, user names, wildcards or commas. Files of the
  same name inside skill or agent packages are never read. With
  `--with-credentials`, `run` also reads the `auth/` folder, so a Claude
  server staged only there is reachable.

## What gets copied

The lists live in the adapter table, `cli/src/agents.rs` (one row per
agent `sbx-tools run` takes; a unit test fails when a name in
`stage::TEMPLATES` or `init::BUILTIN_AGENTS` has no row), and `EXCLUDES`
in `cli/src/stage.rs`. Paths are relative to `$HOME`; folders are copied
whole, minus the exclusions.

| Template | Agents | Copied |
| --- | --- | --- |
| `omp` | omp, agy | the omp list and the agy list |
| `agy` | agy | the agy list |

| Agent | Copied |
| --- | --- |
| omp | `.omp/agent/`: `config.yml`, `mcp.json`, `models.yml`, `AGENTS.md`, `SYSTEM.md`, `agents/`, `hooks/`, `skills/`, `commands/`, `rules/`; `.agents/skills/` |
| agy | `.gemini/GEMINI.md`, `.gemini/skills/`; `.gemini/config/`: `config.json`, `hooks.json`, `mcp_config.json`, `agents/`, `skills/`; `.gemini/antigravity/mcp_config.json`; `.gemini/antigravity-cli/settings.json`; `.agents/skills/` |

sbx's own agents get the skills and subagent folders of their row (plan
"Per-agent locations"), their MCP servers (see
[Built-in agents: MCP servers](#built-in-agents-mcp-servers)) and, only
when asked for, their rules. Never their settings file (sbx writes its
own), plugins, history, sessions, caches, logs, SQLite files or sign-ins:
a unit test fails when a built-in row names one.

| Agent | Skills | Subagents | Rules (`to` in the sandbox) |
| --- | --- | --- | --- |
| claude | `.claude/skills/` | `.claude/agents/` | `.claude/CLAUDE.md` to `.claude/rules/sbx-tools-host.md` |
| codex | `.agents/skills/`, `.codex/skills/` | `.codex/agents/` | `.codex/AGENTS.md`, as a marked block in sbx's file |
| copilot | `.copilot/skills/`, `.agents/skills/` | `.copilot/agents/` | none yet |
| cursor | `.cursor/skills/` | none | none |
| devin | `.agents/skills/`, `.config/devin/skills/` | `.config/devin/agents/` | `.config/devin/AGENTS.md` |
| docker-agent | `.agents/skills/` | none | none |
| droid | `.factory/skills/`, `.agents/skills/` | `.factory/droids/` | `.factory/AGENTS.md` |
| kiro | `.kiro/skills/`, `.agents/skills/` | `.kiro/agents/` | none yet |
| opencode | `.config/opencode/skills/`, `.claude/skills/`, `.agents/skills/` | `.config/opencode/agents/` | `.config/opencode/AGENTS.md`, as a marked block in sbx's file |
| shell | none | none | none |
| claude-acp | as claude | as claude | as claude |
| codex-acp | as codex | as codex | as codex |

`claude-acp` and `codex-acp` are this project's images of Claude Code and
Codex ([templates/claude-acp.md](templates/claude-acp.md),
[templates/codex-acp.md](templates/codex-acp.md)) but are treated as sbx's
agents here: their rows reuse claude's and codex's paths and MCP file, the
copy runs with `sbx exec` after the start, and MCP servers are merged on
the host. Only the image differs (`run::kit_ref`, overridden with
`SBX_CLAUDE_ACP_KIT` and `SBX_CODEX_ACP_KIT`).

A rule that goes into a file sbx owns is staged under
`.sbx-tools/rules/<path>` (for example `.sbx-tools/rules/.codex/AGENTS.md`)
for the in-sandbox step to add between `<!-- sbx-tools:host-rules start -->`
and `<!-- sbx-tools:host-rules end -->`, with `--sync` containing `rules`.

**Copy each skill once.** For an agent that reads `.agents/skills` and
another skills folder, an entry of the other folder whose real path is
also an entry of `~/.agents/skills` (a link to it) is left out there, so
the agent doesn't list it twice. An agent that doesn't read
`.agents/skills` (claude) gets the real copy in its own folder.

**Never copied**, even inside a copied folder: `*.db`, `*.db-*`,
`*.sqlite*`, `*.lock`, `*credentials*`, `*oauth*token*`, `.env`, `.env.*`,
`*.pem`, `*.key`, `*.p12`, `id_*`, `.git`, `node_modules`, `.DS_Store`.
Anything not on the allowlist (sessions, history, caches, logs,
conversations) stays on the host.

One stage copies at most 20,000 files and folders and 256 MiB; past that
it stops with an error naming the path (a link loop or a huge folder).

To carry a new path, add it to the agent's row. Keep the exclusions.

### Secrets in config files

The allowlisted `.json` and `.yml` files are config files that often hold
keys. Without `--with-credentials` they are staged with their secrets
taken out (`stage_config_file` in `cli/src/stage.rs`), and each removal is
logged by name, never by value:

- **JSON** (`mcp.json`, `mcp_config.json`, `config.json`, `hooks.json`,
  `settings.json`): `headers` and `env` entries are dropped unless the
  value only refers to a secret: an environment variable name
  (`GITHUB_TOKEN`), `${VAR}` around short words (`Bearer ${TOKEN}`), or a
  `!command`, which omp resolves itself. Keys named like a secret
  (`apiKey`, `token`, `password`, `clientSecret`, `Authorization`, ...;
  not `maxTokens`) lose literal string values. `url`, `serverUrl` and
  `httpUrl` lose their user name, password, query string and fragment; a
  server whose URL path looks like a token (a UUID, or 16 or more mixed
  letters and digits) is left out, because the token can't be cut out
  safely. A file that isn't plain JSON stays on the host.
- **YAML** (`models.yml`, `config.yml`): there is no YAML parser in the
  CLI, so a file is never edited. One with a literal secret (a
  secret-named key, any key under `headers:` or `env:`, a URL with
  credentials; block or flow style) stays on the host whole, with a
  message. omp reads `apiKey` as an environment variable name or a
  `!command` first, so those stay.
- Folders (`hooks/`, `skills/`, `agents/`, ...) are copied as they are.
  A key written into a hook script reaches the sandbox.

`--with-credentials` copies the config files as they are, into the same
`config/` folder (the templates' `sbx-config-sync` reads only
`/run/host-config`).

### Symlinks

Config folders are often links into a dotfiles or skills repo. The copy
dereferences links, with one rule. In the user's own config folders
(`~/.omp`, `~/.gemini`, wherever they really live) every link is followed:
the user made it, and no sandbox writes there. In a folder one of those
links leads to, a link is followed only when it resolves inside that
folder, because that folder may be a sandbox's workspace and an agent
could plant `notes -> ~/.ssh` in it. A link back into a folder the walk
is already in is skipped, so link loops end at once.

### The staging folder

For `sbx env run` the staging folder is `.sbx/host-config` in the project,
which sandboxes can write. So `stage` and `init`:

- refuse a staging folder or parent (`.sbx`) that is a symlink, isn't a
  folder, or belongs to another user. A symlink owned by root (macOS's
  `/tmp`) is resolved instead;
- build the new copy in a sibling folder with a random name, created
  exclusively, and remove it if staging fails;
- chmod through an open handle and delete without following links;
- write a `.gitignore` (`*`) into the staging folder on every stage, so
  git ignores it in a fresh clone and whatever `.sbx/.gitignore` says.

These are separate checks and writes, not one atomic step: a sandbox that
swaps `.sbx/host-config` for a link in the instant between them could
still redirect a write. `sbx-tools run` stages into the private cache
instead and isn't exposed.

## Built-in agents: MCP servers

`cli/src/host_mcp.rs` reads the host MCP file of each of sbx's agents in its own
format (the row's `mcp`): `mcpServers` JSON (Claude's `~/.claude.json`,
copilot, cursor, devin, droid, kiro), Codex's `[mcp_servers.NAME]` tables
in `~/.codex/config.toml` (with `toml_edit`, which keeps comments and
layout for the later merge), and opencode's `mcp` object (`type: local`
with a `command` array, or `type: remote`). Each server becomes one shape:
local `{command, args, env, cwd}` or remote `{type: http|sse, url,
headers}`, plus the entry's other keys as they are (Codex's
`bearer_token_env_var`, opencode's `enabled`, ...). Codex's `http_headers`
and opencode's `environment` map to `headers` and `env`.

Then, per server, with one log line for each one left out:

1. `mcp-gateway` is sbx's own gateway entry: left out.
2. A server whose command, or any argument word, is `sbx-tools` (by base
   name) is left out: a sandbox must not reach the delegation server this
   way.
3. A local server that runs `npx`, `uvx`, `bunx`, `node`, `python3`, `uv`
   or `bun` by name is kept: the mise kit has them.
4. A local server whose command is a path inside a folder the same stage
   copies (a script in a staged skill) is kept.
5. Any other local server is left out, and the line says how to run it on
   the host behind sbx's gateway instead:
   `sbx mcp add NAME --command CMD --args ...` (its arguments are never
   logged; they may hold a key). It then runs with the user's full host
   permissions.
6. Secrets are taken out as in any config file (below): `env` and
   `headers` values that only name a variable stay, literal ones go; URLs
   lose credentials and query strings; a token-like URL path drops the
   server.

The kept servers go to `.sbx-tools/mcp/<agent>.json` in the staging folder,
as `{"mcpServers": {...}}`; with `--with-credentials` the unscrubbed
entries (still filtered) go to the `auth/` folder at the same path. Only
the servers leave the host, never the rest of the file. `--sync` without
`mcp` stages none.

## sbx's own agents: `sbx exec`

sbx's own agents (claude, codex, copilot, cursor, devin, docker-agent,
droid, kiro, opencode) start from sbx's entrypoint, not `sbx-launch`, so
nothing in the sandbox copies host config. `sbx-tools run` does it from the
host, after `sbx create` and before `sbx run` attaches (`run::sync_into`).
`sbx exec` starts a stopped sandbox first, so this runs after sbx's
container start, which rewrites devin's and kiro's MCP files; servers
written after it survive the agent's launch (plan step 0). Nothing runs
with `--sync none`.

1. **Copy.** `sbx exec <name> sh -c <sbx-config-sync>`: the same POSIX
   script `sbx-launch` runs ([below](#sbx-config-sync)), embedded in the
   CLI. Exit 3 means the sandbox has no staging mount (made by plain
   `sbx run` or an older sbx-tools): sbx-tools prints one line, "NAME was
   not made by sbx-tools, so your config can't reach it; to fix: sbx rm
   NAME, then sbx-tools run AGENT", and skips the merge.
2. **Merge MCP servers** (with `mcp` in `--sync`, for a row with an MCP
   file). One `sbx exec` reads the sandbox's `$HOME`, the names the last
   merge added (`~/.sbx-tools/mcp-<agent>.json`; for claude, the old
   `~/.claude/.sbx-tools-mcp.json` the first time) and the agent's MCP file
   (at most 16 MiB). The merge runs on the host, in Rust
   (`host_mcp::merge`), in the file's own format: JSON `mcpServers`;
   Codex TOML `[mcp_servers.NAME]` (`headers` becomes `http_headers`, no
   `type`; sbx's comments and order stay); opencode's `mcp.NAME` or
   `mcp.servers.NAME`, whichever the file uses (`command` as one array,
   `env` as `environment`, `type` `local` or `remote`). The last run's
   names are removed first; every other entry stays, `mcp-gateway`
   included; a staged name the file still has is left out with a log line.
   The host home path in local servers' strings becomes the sandbox's
   `$HOME`. A second `sbx exec -i` writes the file through a temp file and
   `mv` (so a link there is replaced, not written through) and the names.
   An unchanged file is not rewritten.
3. **Notes.** cursor loads a new server only once approved
   (`cursor-agent mcp enable NAME` or `--approve-mcps`): sbx-tools says so
   when it adds one. opencode's background service caches its config:
   `opencode service restart` in the sandbox after a run that changed its
   servers (documented, not automated).

A failure in either step is logged and the agent still starts. With
`--dry-run` both steps print a placeholder `sbx exec` line.

Tested with sbx v0.56 for claude: servers written this way survive sbx's
launcher and show up in `claude mcp list`. A remote server that signs in with OAuth discovers its sign-in host
at run time (for example `api.polar.sh` behind `mcp.polar.sh`), which no
allowlist can know ahead: sbx holds the request and `claude mcp list` shows
"Review and respond with: sbx policy approval ls". Approve it once on the
host. Servers on a private network (a tailnet host) stay unreachable.

## Sandbox side

### `sbx-launch`

The templates' entrypoint (`ENTRYPOINT ["sbx-launch", "omp"]`, or `agy`).
Source: `shared/bin/sbx-launch`, copied into each template by
`scripts/sync-shared`. `omp` and `agy` on `PATH` run it too: they are links
to `sbx-agent`, which starts `sbx-launch AGENT ...` with
`SBX_LAUNCH_SYNC=once`, so `sbx exec NAME omp` gets the same setup
([details](templates/omp.md#sbx-exec)). On every start it:

1. Exports the `KEY=VALUE` lines in `/etc/sbx/agent.env`, which the
   template's install hooks write. A variable already set wins.
2. Runs `sbx-config-sync`. If it fails, the agent still starts with the
   sandbox's own config.
3. Registers sbx's MCP gateway (below).
4. Restores sign-ins from the auth store (below).
5. Runs the agent in the foreground, with `SBX_LAUNCHED=1`. Every 30
   seconds (`SBX_AUTH_INTERVAL`) and on exit it saves sign-ins back to the
   store.

Steps 2 to 4 hold a lock (`flock` on `/tmp/sbx-launch-<uid>/lock`), and
so does each save, so launches side by side (an `sbx exec` session next to
the entrypoint's) never run over each other. With `SBX_LAUNCH_SYNC=once`
step 2 is skipped when a sync already ran since the sandbox started (same
boot id); the entrypoint's default, `always`, syncs every time
(`sbx exec NAME env SBX_LAUNCH_SYNC=always omp` forces it from an exec).
The programs the setup and saves run get the lock fds closed and stdin
from `/dev/null`, so a leftover process can't keep the lock and input
piped into `sbx exec -i NAME omp` reaches the agent. With
`SBX_LAUNCHED` set, `sbx-launch` only runs its command, and `sbx-agent`
runs the real binary from `/usr/local/libexec/sbx-tools/`, so the agent,
`omp auth export` and `import`, and anything the agent starts never set up
again.

### `sbx-config-sync`

Source: `shared/bin/sbx-config-sync`, POSIX `sh` (it runs under dash and
bash; the suite runs both). One script, two callers: the templates run it
from `sbx-launch`, and the CLI embeds a copy (`cli/src/sbx-config-sync.sh`,
written by `scripts/sync-shared`, so the crate packs on its own) to run it
in sbx's own agents' sandboxes with `sbx exec NAME sh -c SCRIPT`. It:

- copies every file under `/run/host-config` to the same path under
  `$HOME`, replacing existing files, except `.sbx-meta`, the root
  `.gitignore` and `.sbx-tools/` (the CLI's: it merges the MCP servers
  staged there itself). Files that exist only in the sandbox stay.
- puts each `.sbx-tools/rules/PATH` into `~/PATH` between
  `<!-- sbx-tools:host-rules start -->` and
  `<!-- sbx-tools:host-rules end -->`, replacing the block from the last
  run, and removes the block once those rules are no longer staged. The
  rest of the file is sbx's and stays.
- records the files it copied in `~/.sbx-tools/managed` (and the files it
  put a block in, in `~/.sbx-tools/rule-blocks`). On the next run it
  removes listed files that are no longer staged, then the folders that
  leaves empty, up to `$HOME`. Files it didn't copy are never removed, so
  a skill removed on the host disappears from the sandbox and anything the
  agent made stays.
- never writes through a symlink: when a part of the target path is a
  link (sbx links its skills store entries in read-only for copilot, devin
  and droid), that copy is skipped with one line per link and the store's
  copy wins.
- skips a read-only folder with one line (sbx's store mounted over the
  skills folder of a claude, codex, cursor or opencode sandbox made
  without `--skills off`).
- replaces the host home path from `.sbx-meta` with `$HOME` in the
  `.json`, `.yml`, `.yaml`, `.toml`, `.md`, `.sh` and `.txt` files it
  copied, and in rule blocks.
- exits 0 (problems are logged to stderr, never fatal), 3 when there is no
  `/run/host-config` (`sbx-launch` says nothing then; `sbx-tools run`
  prints the "`sbx rm` once" note), or 1 when `~/.sbx-tools` isn't a
  folder it can use.

It does nothing else. In particular, it does not edit MCP server entries
(for sbx's own agents the CLI merges them; see
[Built-in agents: MCP servers](#built-in-agents-mcp-servers)):

- Remote (HTTP) servers work once their hosts are allowed (step 4 of
  `sbx-tools run`). Their OAuth tokens stay on the host, so they answer
  `401` until you sign in inside the sandbox or pass `--with-credentials`.
- Stdio servers that use `npx`, `uvx`, `bunx` or `node` work with the mise
  kit, which `sbx-tools run` adds by default.
- Stdio servers that point at a macOS-only program are copied as they are;
  the agent reports them and skips them.

### MCP gateway

Every sandbox gets `MCP_GATEWAY_URL`, sbx's gateway to MCP servers
registered on the host with `sbx mcp add`. `sbx-launch` adds it as an
`sbx-gateway` entry to `~/.omp/agent/mcp.json` (`type: http`) and
`~/.gemini/config/mcp_config.json` (`serverUrl`), when those folders exist.
An entry of the same name from the host config wins. sbx itself writes an
`mcp-gateway` entry into the MCP file of claude, codex, copilot, devin,
kiro and opencode (plan phase 15.0); the host-side merge keeps it, and a
host server of that name is left out. This is how the `sbx-tools mcp`
delegation server (plan D11) reaches the agents. The gateway serves the
sandbox's static MCP set: `sbx-tools run` registers the sandbox's own
delegation server, `sbx-tools-<sandbox>` (`sbx-tools mcp --caller
<sandbox>`), and adds `--static-mcp sbx-tools-<sandbox>` to `sbx create`
(docs/delegation-plan.md, DL1 to DL3; `--no-delegate` leaves it out).
That registration is made on the host and never comes from a staged
config.

## Credentials

Default: no host secret enters the sandbox.

| Agent | How it authenticates in the sandbox |
| --- | --- |
| omp, Anthropic | The `omp` template declares an optional `credential@1` for service `anthropic` (API key or Claude subscription OAuth). Its install hook reads `SBX_CRED_ANTHROPIC_MODE` and writes `/etc/sbx/agent.env` with the sbx placeholder: `ANTHROPIC_OAUTH_TOKEN=sk-ant-oat01-proxy-managed` for OAuth, `ANTHROPIC_API_KEY=proxy-managed` for a key. sbx reports `none` to third-party templates even with an approved binding, so for `none` `sbx-launch` sends one request with the subscription placeholder and exports it when the proxy answers 200. The proxy swaps in the real token. Store it once on the host (`sbx setup` or `sbx secret set`) and approve the binding the first time an interactive `sbx run omp` asks. |
| omp, other providers | Sign in once inside omp (`/login`). Kept in the auth store. Without a binding, `/login anthropic` works too. |
| agy | Google sign-in once inside the sandbox. Kept in the auth store. |
| sbx's own agents | Whatever sbx gives that agent: a secret stored with `sbx secret set` and injected by sbx's proxy, or a sign-in inside the sandbox, which sbx keeps. sbx-tools adds nothing. |

**Auth store.** Each template declares a `host-mount@1` at
`/home/agent/.sbx-auth` (mode `0700`). sbx backs it with a managed host
folder shared by every sandbox of that template and kept after `sbx rm`, so
you sign in once per template, not once per sandbox, and your host tokens
stay untouched.

What `sbx-launch` keeps is listed in `/etc/sbx/auth-files` (in the repo:
`templates/<t>/etc/sbx/auth-files`), one path relative to `$HOME` per line:

- both templates: `.gemini/antigravity-cli/antigravity-oauth-token`,
  `antigravity-oauth-token-unified` and `antigravity-oauth-token-unified-session`
  (agy 1.5 on Linux signs in to these, the macOS build to the first), and
  `.gemini/antigravity-cli/mcp_oauth_tokens.json`.
- `omp` also has `@omp`: omp keeps sign-ins in an encrypted SQLite
  database, so they move as `omp-auth.json` with `omp auth export` and
  `omp auth import`. The export runs every tenth save and on exit.

Files are copied, never symlinked: agents replace token files with
write-temp-then-rename, which would turn a symlink into a plain file. A file
that holds a `proxy-managed` placeholder is neither saved nor overwritten,
since sbx's own injection is in use for it.

**Opt-in copy.** `sbx-tools run ... --with-credentials` stages your host
sign-ins into the `auth/` folder, mounted at `/run/host-auth`: agy's two
token files, and for `omp` the output of `omp auth export` on the host,
run in that private folder (omp loads project config from the folder it
runs in, and the project is sandbox-writable). The omp and agy config
files are then also copied with their secrets. For claude, whose row lists
no sign-in file, it stages the MCP servers from `~/.claude.json` with their
headers, `env` values and full URLs, merged instead of the scrubbed ones.
Every other agent refuses the flag (plan decision 5).
`sbx-launch` restores the newer of each file from `/run/host-auth` and the
auth store. Use it only for sandboxes you trust with those tokens.

## With `sbxenv.yaml`

`sbx-tools init` (code: `cli/src/init.rs`) writes an `sbxenv.yaml`,
interactively or from `--agent`, `--kit`, `--no-kits`, `--name`, `--yes`,
`--force` and `--output`. For `omp` or `agy` the file has:

- `kits:` the template and, by default, the mise kit.
- `additionalWorkspaces:` `.sbx/host-config` at `/run/host-config`,
  read-only.
- `lifecycle.initialize`: `sbx-tools stage <agent> .sbx/host-config`, a host
  command, so `sbx env run` restages before each start.
- `lifecycle.postCreate`:
  `sbx-tools allow-mcp-hosts .sbx/host-config "$SBX_SANDBOX_NAME"`.

The staging folder sits in the project because env files can't refer to
`$HOME`. `init` creates it with a `.gitignore` (`*`), and `stage` writes
that file again on every start, so a clone that only has `sbxenv.yaml` is
covered. `init` refuses a symlink at `sbxenv.yaml` (or `--output`, a plain
file name), `.sbx` or `.sbx/host-config`, even with `--force`, and writes
the file to a new temporary file renamed into place.

`postCreate` reads the staged copy in the project, which a sandbox can
change; `allow-mcp-hosts` grants only hosts the host's own MCP config also
names, so a planted file can't add one.

**Residual risk.** Between starts, the staged config stays in the
project folder. With secrets taken out it holds no keys, but any sandbox
that mounts the project, or a parent of it, can read the rest of the
config (MCP server names and URLs, skills, the host home path in
`.sbx-meta`). Moving it out of the workspace needs a design change, since
env files can't point at `$HOME`.
There is no `/run/host-auth` mount, so `--with-credentials` has no
equivalent here; sign in inside the sandbox instead. For sbx's own agents
(`claude`, `codex`, ...) the file only lists the kits: their copy runs
with `sbx exec` after the sandbox starts and before the agent attaches,
and `sbx env run` has no host hook at that point (`initialize` runs
before the start). Plan decision 6.
