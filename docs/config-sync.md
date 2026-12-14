# Config sync: your agent config, inside the sandbox

The `omp` and `agy` templates open with the MCP servers, skills, agents,
rules, models and settings you already set up on the host for omp and agy.
This page describes how.

## Why it needs work

`sbx` does not import user-level agent config. From the
[sbx FAQ](https://docs.docker.com/ai/sandboxes/faq/): hooks, settings and
other files under directories such as `~/.claude` stay on the host. The only
exception is shared skills (`sbx skills`). Project-level config in the
workspace is visible, because the workspace is mounted.

So a fresh sandbox starts with an empty `~/.omp` and `~/.gemini`.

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

## Host side: `sbx-tools run omp|agy`

`sbx run omp` reaches this command through the shell function that
`eval "$(sbx-tools shell-init)"` defines. Code: `cli/src/run.rs`.

```console
$ sbx-tools run omp|agy [--name NAME] [--with-credentials] [--no-sync] [--no-mise] [--dry-run] [SBX_CREATE_FLAGS...] [PATH[:TARGET][:ro]...] [-- AGENT_ARGS...]
```

1. Resolve the sandbox name: `--name`, else `<template>-<project folder>`,
   lowercased to `[a-z0-9-]`, at most 63 characters.
2. Stage config into `${XDG_CACHE_HOME:-$HOME/.cache}/sbx-tools/<name>/config`
   (mode `0700`) with `sbx-tools stage`. `--no-sync` leaves it empty. The
   sibling `auth/` folder is empty unless `--with-credentials` is passed.
   Both folders are emptied and refilled in place, so a running sandbox
   keeps its mounts. A `--name` must be up to 63 letters, digits, `.`, `_`
   and `-`, not starting with `.` or `-`, so it can't leave the cache
   folder; a cache folder that is a symlink or belongs to another user is
   refused.
3. If `sbx inspect <name>` finds no sandbox, create one:
   `sbx create --name <name> [SBX_CREATE_FLAGS] --kit ghcr.io/ricardodantas/sbx-tools/mise:1 ghcr.io/ricardodantas/sbx-tools/<template>:1 <PATH>... <config>:/run/host-config:ro <auth>:/run/host-auth:ro`.
   `--no-mise` drops the mise kit. The first `PATH` (default `.`) is the
   workspace.
4. Allow the remote MCP hosts found in the staged config, for this sandbox
   only (`sbx-tools allow-mcp-hosts`, below).
5. Hand the terminal to `sbx run --name <name> [-- AGENT_ARGS]`.

On re-attach, steps 2 and 4 still run, so the next agent launch picks up
host changes. Step 3 is skipped, so kits, create flags and workspaces only
take effect when the sandbox is created; `sbx rm` it to change them.

`--dry-run` prints the `sbx` commands instead of running them (it still
stages, but runs no host program: `--with-credentials` skips
`omp auth export`). Environment overrides: `SBX_OMP_KIT`, `SBX_AGY_KIT` and
`SBX_MISE_KIT` replace the kit references, `SBX_BIN` the `sbx` binary.

The building blocks are commands too:

- `sbx-tools stage TEMPLATE DIR` makes `DIR` hold exactly the allowlisted
  config for `TEMPLATE` (secrets in config files taken out), plus
  `.sbx-meta` (`host_home=<your $HOME>`) and `.gitignore` (`*`). See
  [The staging folder](#the-staging-folder) for how it treats `DIR`.
- `sbx-tools allow-mcp-hosts DIR SANDBOX [--dry-run]` reads the MCP config
  files `stage` writes under `DIR` (`.omp/agent/mcp.json`,
  `.gemini/config/mcp_config.json`, `.gemini/antigravity/mcp_config.json`,
  `.claude/mcp-servers.json`), collects the `url`, `serverUrl` and
  `httpUrl` of each `mcpServers` entry, and runs `sbx policy allow network
  <host:port,...> --sandbox SANDBOX`. A host passes only when the user's
  own MCP config on the host (the same files under `$HOME`, and
  `~/.claude.json`) names it too, since `DIR` may be in a project a sandbox
  writes; skipped hosts are logged. Only public DNS names and public IPv4
  addresses pass: no `localhost`, private, loopback, link-local or CGNAT
  addresses, IPv6 literals, user names, wildcards or commas. Files of the
  same name inside skill or agent packages are never read. With
  `--with-credentials`, `run` also reads the `auth/` folder, so a Claude
  server staged only there is reachable.

## What gets copied

The lists live in `cli/src/stage.rs` (`allow_list`, `EXCLUDES`). Paths are
relative to `$HOME`; folders are copied whole, minus the exclusions.

| Template | Agents | Copied |
| --- | --- | --- |
| `omp` | omp, agy | the omp list and the agy list |
| `agy` | agy | the agy list |

| Agent | Copied |
| --- | --- |
| omp | `.omp/agent/`: `config.yml`, `mcp.json`, `models.yml`, `AGENTS.md`, `SYSTEM.md`, `agents/`, `hooks/`, `skills/`, `commands/`, `rules/` |
| agy | `.gemini/GEMINI.md`, `.gemini/skills/`; `.gemini/config/`: `config.json`, `hooks.json`, `mcp_config.json`, `agents/`, `skills/`; `.gemini/antigravity/mcp_config.json`; `.gemini/antigravity-cli/settings.json` |

**Never copied**, even inside a copied folder: `*.db`, `*.db-*`,
`*.sqlite*`, `*.lock`, `*credentials*`, `*oauth*token*`, `.env`, `.env.*`,
`*.pem`, `*.key`, `*.p12`, `id_*`, `.git`, `node_modules`, `.DS_Store`.
Anything not on the allowlist (sessions, history, caches, logs,
conversations) stays on the host.

One stage copies at most 20,000 files and folders and 256 MiB; past that
it stops with an error naming the path (a link loop or a huge folder).

To carry a new path, add it to `allow_list`. Keep the exclusions.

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

## Claude Code: `sbx run claude`

`claude` is sbx's built-in agent, so its entrypoint is sbx's, not
`sbx-launch`, and nothing in the sandbox copies host config. sbx-tools
still routes `sbx run claude`, for one thing: your user-level MCP servers.

1. Stage: from `mcpServers` in `~/.claude.json`, the servers with a `url`
   go to `.claude/mcp-servers.json` in the staging folder. Nothing else in
   that file leaves the host (it holds account and project state). Local
   (stdio) servers are skipped: their host commands don't exist in the
   Linux sandbox. `headers` (bearer tokens, API keys) are dropped, URLs
   lose their user name, password and query string, and a server whose
   URL path looks like a token is left out (see
   [Secrets in config files](#secrets-in-config-files)); with
   `--with-credentials` the full entries go to the `auth/` folder instead.
   An entry named `mcp-gateway` is skipped: that name is sbx's gateway.
2. Create the sandbox as for the templates, with `claude` (the built-in
   agent; `SBX_CLAUDE_KIT` overrides it) in place of the template image.
3. Allow the servers' hosts for the sandbox (`allow-mcp-hosts`).
4. Before each attach, `sbx exec <name> sh -c ...` merges the staged
   servers into the sandbox's `~/.claude.json` with `jq` (built into sbx's
   claude image), replacing the servers it merged last time (their names
   are kept in `~/.claude/.sbx-tools-mcp.json`) and leaving every other
   entry alone, sbx's `mcp-gateway` included. `sbx exec` starts a stopped
   sandbox first.

Tested with sbx v0.56: servers written this way survive sbx's launcher and
show up in `claude mcp list`. A sandbox made earlier by plain
`sbx run claude` has no staging mount, so sbx-tools says to `sbx rm` it
once. A remote server that signs in with OAuth discovers its sign-in host
at run time (for example `api.polar.sh` behind `mcp.polar.sh`), which no
allowlist can know ahead: sbx holds the request and `claude mcp list` shows
"Review and respond with: sbx policy approval ls". Approve it once on the
host. Servers on a private network (a tailnet host) stay unreachable.

## Sandbox side

### `sbx-launch`

The templates' entrypoint (`ENTRYPOINT ["sbx-launch", "omp"]`, or `agy`).
Source: `shared/bin/sbx-launch`, copied into each template by
`scripts/sync-shared`. On every start it:

1. Exports the `KEY=VALUE` lines in `/etc/sbx/agent.env`, which the
   template's install hooks write. A variable already set wins.
2. Runs `sbx-config-sync`. If it fails, the agent still starts with the
   sandbox's own config.
3. Registers sbx's MCP gateway (below).
4. Restores sign-ins from the auth store (below).
5. Runs the agent in the foreground. Every 30 seconds
   (`SBX_AUTH_INTERVAL`) and on exit it saves sign-ins back to the store.

### `sbx-config-sync`

Source: `shared/bin/sbx-config-sync`. It:

- copies every file under `/run/host-config` (except `.sbx-meta`) to the
  same path under `$HOME`, replacing existing files. Files that exist only
  in the sandbox stay.
- replaces the host home path from `.sbx-meta` with `/home/agent` in copied
  `.json`, `.yml`, `.yaml`, `.toml`, `.md`, `.sh` and `.txt` files.
- never fails the launch: problems are logged to stderr.

It does nothing else. In particular, it does not edit MCP server entries:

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
An entry of the same name from the host config wins. This is how the
`sbx-tools mcp` delegation server (plan D11) reaches the agents.

## Credentials

Default: no host secret enters the sandbox.

| Agent | How it authenticates in the sandbox |
| --- | --- |
| omp, Anthropic | The `omp` template declares an optional `credential@1` for service `anthropic` (API key or Claude subscription OAuth). Its install hook reads `SBX_CRED_ANTHROPIC_MODE` and writes `/etc/sbx/agent.env` with the sbx placeholder: `ANTHROPIC_OAUTH_TOKEN=sk-ant-oat01-proxy-managed` for OAuth, `ANTHROPIC_API_KEY=proxy-managed` for a key. sbx reports `none` to third-party templates even with an approved binding, so for `none` `sbx-launch` sends one request with the subscription placeholder and exports it when the proxy answers 200. The proxy swaps in the real token. Store it once on the host (`sbx setup` or `sbx secret set`) and approve the binding the first time an interactive `sbx run omp` asks. |
| omp, other providers | Sign in once inside omp (`/login`). Kept in the auth store. Without a binding, `/login anthropic` works too. |
| agy | Google sign-in once inside the sandbox. Kept in the auth store. |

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
files are then also copied with their secrets.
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
equivalent here; sign in inside the sandbox instead. For a built-in agent
(`claude`, `codex`, ...) the file only lists the kits.
