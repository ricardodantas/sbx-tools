# Config sync: your agent config, inside the sandbox

The `omp` and `agy` templates should open with the MCP servers, skills,
agents, rules, models and settings you already set up on the host, for omp,
Claude and agy. This page describes how.

## Why it needs work

`sbx` does not import user-level agent config. From the
[sbx FAQ](https://docs.docker.com/ai/sandboxes/faq/): hooks, settings and
other files under directories such as `~/.claude` stay on the host. The only
exception is shared skills (`sbx skills`). Project-level config in the
workspace is visible, because the workspace is mounted.

So a fresh sandbox starts with an empty `~/.omp`, `~/.claude` and `~/.gemini`.

## What sbx gives us to work with

| Mechanism | What it does | Limits |
| --- | --- | --- |
| Extra workspace `PATH:TARGET[:ro]` on `sbx run` | Binds any host directory (or, read-only, a single file) at a sandbox path we choose. | Set at create. The host path must be given every time, so it needs a wrapper or an env file. |
| `host-mount@1` + `--mount HOST:PATH` | The kit declares a sandbox path; sbx backs it with a managed host folder (shared across sandboxes of the kit, kept after `sbx rm`) or with a folder you pass. | The kit picks the sandbox path, not the host path. No read-only option. |
| `lifecycle@1` `install` / `startup` / `files` | Runs commands at create and on every boot, writes files. | `startup` must be idempotent. Runs as `agent` unless `user:` says otherwise. |
| `credential@1` | The host proxy injects API keys or OAuth tokens into outgoing requests; the sandbox only sees a placeholder. | Only for agents and providers declared in the kit. |
| `sbxenv.yaml` (`sbx env`, experimental) | Records workspace, kits, env and `mounts:` in a file. | `mounts:` only binds kit-declared `host-mount@1` paths. Absolute host paths make it per-user. |

## Options considered

**A. Bind the host config folders read-write** (`~/.omp:/home/agent/.omp`).
Simple, and edits flow back. Rejected as the default:

- The sandboxed agent can read and change every token and key in those
  folders, which defeats the point of a sandbox.
- omp and agy keep live SQLite databases with WAL files in these folders
  (`agent.db`, `history.db`, `transcripts.db`, `conversation_summaries.db`).
  Two processes writing the same SQLite file across the VM file share is a
  corruption risk.
- Host config holds macOS paths (`/Users/<you>/...`), and symlinks that point
  outside the folder. The FAQ notes a sandboxed agent can't follow symlinks
  to host paths. Example: `~/.claude/agents` is a symlink into another repo.

**B. Stage on the host, mount read-only, copy in on start.** Recommended:

1. The wrapper (`bin/sbx-omp`, `bin/sbx-agy`) copies an **allowlist** of
   config from each agent folder into a staging folder on the host, resolving
   symlinks (`rsync -aL` with include rules). Secrets and state are never
   copied (see below).
2. The wrapper starts the sandbox with the staging folder as a read-only
   extra workspace at a fixed target: `<staging>:/run/host-config:ro`.
3. The template's entrypoint is a small launcher (`sbx-launch omp`). It runs
   `sbx-config-sync`, which copies `/run/host-config/<agent>/` into the right
   place under `/home/agent`, rewrites the host home path to `/home/agent` in
   text config, and prints a short report of what it could not carry over.
   Then it `exec`s the agent. This is not a `lifecycle@1` `startup` hook:
   Docker's claude kit notes that startup hooks run concurrently with the live
   session, so the agent could read its config before the copy finished.

What this gives: no secrets in the sandbox unless you ask, no shared SQLite
files, no write-back, symlinks already resolved, and the latest host config on
every `sbx-omp` run (the wrapper restages before it starts or re-attaches).

**C. sbxenv.yaml only.** Kept as a documented alternative for people who
don't want a wrapper. It can mount the staging folder but cannot filter or
stage, so it relies on a staging folder made some other way.

## What gets copied

The lists live in `shared/sbx-config-sync` and the wrappers, in one table per
agent, so adding a path is a one-line change. Starting point, from the
layouts found on a real macOS host:

| Agent | Host folder | Copied | Never copied |
| --- | --- | --- | --- |
| omp | `~/.omp/agent/` | `config.yml`, `mcp.json`, `models.yml`, `agents/`, `hooks/` | `*.db*`, `*.lock`, `*.bak-*`, `sessions/`, `terminal-sessions/`, `blobs/`, `cache/`, `predict/`, `custom-session-files/` |
| Claude | `~/.claude/`, `~/.claude.json` | `settings.json`, `CLAUDE.md` and files it `@`-imports, `agents/`, `skills/`, `rules/`, `hooks/`, `plugins/` (config only); from `~/.claude.json` only the `mcpServers` key | `.credentials.json`, `history.jsonl`, `projects/`, `sessions/`, `session-env/`, `file-history/`, `todos/`, `cache/`, `telemetry/`, `statsig/`, `downloads/`, `backups/`, `*.lock`, `daemon*`; every other key of `~/.claude.json` |
| agy | `~/.gemini/config/`, `~/.gemini/antigravity/`, `~/.gemini/antigravity-cli/` | `config/{config.json,hooks.json,mcp_config.json,agents/,skills/}`, `antigravity/mcp_config.json`, `antigravity-cli/settings.json`, `antigravity-cli/mcp/`, `GEMINI.md` | `antigravity-oauth-token`, `mcp_oauth_tokens.json*`, `*.db`, `*.pb*`, `history.jsonl`, `conversations/`, `brain/`, `log/`, `cache/`, `daemon/`, `crashes/`, `persistent_terminals/`, `scratch/` |

Phase 2 confirms each path against the current omp and agy versions, since
both change their layouts between releases.

## Fixing things up inside the sandbox

`sbx-config-sync` adjusts the copied files, and reports every change:

- **Home path.** Replace the host home path (passed in by the wrapper as
  `SBX_HOST_HOME`) with `/home/agent` in text config files.
- **Claude settings.** Merge the host `settings.json` into the one the
  template seeds, so the sandbox keys (`permissions.defaultMode`, the
  `apiKeyHelper` the credential proxy needs) win. Drop `hooks` and
  `statusLine` entries whose command doesn't exist in the sandbox. A host
  status-line script or a hook that calls a macOS-only binary would break
  every tool call otherwise.
- **Claude trust flags.** Keep the template's own `~/.claude.json` seed
  (onboarding done, workspace trusted, bypass mode accepted), and add only
  the host's `mcpServers`.
- **MCP servers.**
  - Remote (HTTP or SSE) servers: list their hosts, and have the wrapper
    allow them with `sbx policy allow network "<host>:443"`, so they aren't
    blocked by the network policy.
  - Local (stdio) servers that use `npx`, `uvx`, `bunx` or `node`: work when
    the `mise` kit is added, and are reported as "needs mise" when it isn't.
  - Local servers that point at a macOS binary path: disabled and reported.
- **Skills.** Since `sbx` already has a shared skills store, the sync copies
  agent-specific skill folders only. It does not fight `--skills`. For
  Claude, `~/.claude/skills` is where `agent-skills@1` mounts the shared
  store, so the host skills are imported with `sbx skills import` instead of
  copied.

## Credentials

Default: no host secret enters the sandbox.

| Agent | How it authenticates in the sandbox |
| --- | --- |
| `claude` | The template declares the same `credential@1` (service `anthropic`, API key or claude.ai OAuth) as Docker's claude kit. The proxy injects the real token; the sandbox holds a placeholder. Set up once on the host with `sbx secret set anthropic`, or `/login` inside. |
| `omp` | `credential@1` entries with `apiKey` + `inject` for the API-key providers it uses (OpenAI, OpenRouter, Google AI, DeepSeek, z.ai), each `optional: true`. Provider OAuth logins (Claude Pro/Max, ChatGPT, Copilot): log in once inside the sandbox. |
| `agy` | Google sign-in once inside the sandbox. The token is kept in the auth folder (below). |

**Auth folder.** Each template declares a `host-mount@1` at
`/home/agent/.sbx-auth`. sbx backs it with a managed host folder that is
shared by every sandbox of that template and kept after `sbx rm`. The sync
points each agent's token file at it (for example
`~/.gemini/antigravity-cli/antigravity-oauth-token ->
~/.sbx-auth/agy/antigravity-oauth-token`), so you sign in once per template,
not once per sandbox, and your host tokens stay untouched.

Phase 0, step 5 checks that each agent keeps writing through the symlink when
it refreshes a token. For an agent that replaces the symlink with a regular
file, the sync copies the token back to the auth folder on start, and a
background `startup` hook watches the file and copies it back on change.

**Opt-in copy.** `sbx-omp --with-credentials` also stages the host token
files (`~/.claude/.credentials.json` where it exists, agy's OAuth token, omp's
auth database). The wrapper prints which files it copied. Use it only for
sandboxes you trust with those tokens.

## Wrapper behaviour (`bin/sbx-omp`, `bin/sbx-agy`)

```console
$ sbx-omp [--name NAME] [--with-credentials] [--no-sync] [--kit REF ...] [PATH] [-- OMP_ARGS...]
```

1. Resolve the sandbox name (`--name`, else `omp-<project folder>`).
2. Restage config into `${XDG_CACHE_HOME:-~/.cache}/sbx-kits/<name>/`, owned
   by you and mode `0700`, and delete stale files there.
3. Allow the hosts of remote MCP servers in the network policy.
4. Run `sbx run ghcr.io/ricardodantas/sbx-omp:<pinned> <PATH> <staging>:/run/host-config:ro --name <name> ...`,
   passing `SBX_HOST_HOME` with `-e`.
5. On re-attach to an existing sandbox, steps 2 and 3 still run, so the next
   agent launch picks up host changes. The mount itself was fixed at create,
   and stays the same staging folder.

The wrappers are plain POSIX `sh`, need only `rsync` and `sbx`, and work on
macOS and Linux hosts.
