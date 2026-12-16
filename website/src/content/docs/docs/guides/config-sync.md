---
title: Config sync and secrets
description: Which host config reaches the sandbox, and what stays on the host.
---

`sbx` doesn't bring your user-level agent config into a sandbox: a fresh
sandbox starts with an empty `~/.omp`, `~/.codex` or `~/.claude/skills`.
sbx-tools copies an allowlist of it in, on every start, for every agent but
`shell`, and leaves your secrets behind.

## How it works

1. **Stage on the host.** `sbx-tools` copies the allowlisted config for the
   agent into a private folder on the host (mode `0700`), following the
   symlinks you made in your config folders. Secrets and agent state are
   never copied, and secrets inside config files are taken out (see
   [below](#secrets-in-config-files)).
2. **Mount read-only.** The sandbox mounts that folder at
   `/run/host-config`, read-only.
3. **Copy in before the agent starts.** For omp and agy, the template's
   launcher copies it into `/home/agent` and rewrites your host home path
   to `/home/agent` in text config files. For sbx's own agents, sbx-tools
   runs the same copy with `sbx exec` before it attaches, then merges your
   MCP servers into the agent's MCP file
   ([below](#mcp-servers-of-sbxs-agents)). Then the agent starts.

So the sandbox never writes back to your host config, never shares a live
SQLite database with your host agent, and gets your latest config on every
`sbx run`. A file copied by an earlier run that is no longer on the host
(a skill you removed, say) is removed from the sandbox too. Files that
exist only in the sandbox are left alone.

For `sbx run`, the staging folder is
`~/.cache/sbx-tools/<sandbox>/config` (or under `$XDG_CACHE_HOME` when you
set it). For `sbx env run`, it is `.sbx/host-config` in the project. Each
staging folder holds a `.gitignore` (`*`), so git never picks it up.

## Choose what reaches the sandbox

| You want | Run | Notes |
| --- | --- | --- |
| Your config, no secrets | `sbx run claude` | The default, for every agent but `shell` |
| Your config and your host sign-ins | `sbx run omp --with-credentials` | claude, claude-acp, omp and agy only. Only for sandboxes you trust with those tokens |
| Only some of it | `sbx run codex --sync skills,mcp` | A comma list of `skills`, `agents` (subagents), `mcp` and `rules`; the default is `skills,agents,mcp`, or `SBX_TOOLS_SYNC`. omp and agy copy their whole list unless it is `none` |
| Your rules file too | `sbx run claude --sync skills,agents,mcp,rules` | Added as a marked block at the end of the agent's own rules file, so sbx's guidance stays |
| Nothing from the host | `sbx run omp --no-sync` | Same as `--sync none`. For omp and agy, what earlier runs copied is removed (files copied before CLI 1.20 stay); sbx's own agents keep it |

### Change your config and pick it up

Edit your host config as usual, then start the agent again. The copy runs
before every start, so there is nothing to remove or rebuild:

```console
$ sbx run codex
```

### See exactly what would be copied

`sbx-tools stage` makes a folder hold the allowlisted config for any
agent (`claude`, `codex`, `omp`, ...), the same way `sbx run` does with
the default `--sync`. Point it at a new folder and look:

```console
$ sbx-tools stage codex /tmp/codex-preview
$ find /tmp/codex-preview -type f
```

Use it to check that a file you rely on comes along, or that a file you
worry about doesn't.

:::caution
`stage` empties the folder before it copies. Never point it at a folder
that holds anything else. It refuses a folder, or a parent folder, that is
a symlink or belongs to another user.
:::

### See which MCP hosts would be allowed

`sbx-tools allow-mcp-hosts` reads the remote MCP servers in a staged
folder's MCP config files and allows their hosts for one sandbox, but only
hosts your own MCP config on the host names too. `sbx run` does this on every run;
`--dry-run` prints the command instead:

```console
$ sbx-tools allow-mcp-hosts /tmp/codex-preview codex-myproject --dry-run
+ 'sbx' 'policy' 'allow' 'network' 'mcp.linear.app:443' '--sandbox' 'codex-myproject'
```

Only public host names and public IPv4 addresses pass: `localhost`, private,
loopback and link-local addresses, IPv6 literals and names with wildcards
or commas are skipped. Files in skill or agent packages never add a host.
Run it without
`--dry-run` to allow the hosts for a sandbox you created some other way.

## What gets copied

| Agent | Copied, from your home folder |
| --- | --- |
| sbx's agents (claude, codex, copilot, cursor, devin, docker-agent, droid, kiro, opencode) | Each agent's own skills and subagent folders, and the MCP servers from its own config file that a sandbox can use (see [MCP servers of sbx's agents](#mcp-servers-of-sbxs-agents)), without literal secrets; its rules file with `--sync rules`. [Supported agents](/docs/reference/agents/) lists the paths for each one |
| omp | `.omp/agent/`: `config.yml`, `mcp.json`, `models.yml`, `AGENTS.md`, `SYSTEM.md`, `agents/`, `hooks/`, `skills/`, `commands/`, `rules/`; `.agents/skills/` |
| agy | `.gemini/GEMINI.md`, `.gemini/skills/`; `.gemini/config/`: `config.json`, `hooks.json`, `mcp_config.json`, `agents/`, `skills/`; `.gemini/antigravity/mcp_config.json`; `.gemini/antigravity-cli/settings.json`; `.agents/skills/` |

The `omp` template gets the omp and agy lists (it ships both agents); the
`agy` template gets the agy list.

A skill in an agent's own skills folder that is a link to a skill in
`~/.agents/skills` is copied once, into `.agents/skills`, for an agent that
reads both folders, so it isn't listed twice.

**Never copied**, even inside a copied folder: `*.db`, `*.db-*`,
`*.sqlite*`, `*.lock`, `*credentials*`, `*oauth*token*`, `.env`, `.env.*`,
`*.pem`, `*.key`, `*.p12`, `id_*`, `.git`, `node_modules` and `.DS_Store`.
Anything not on the allowlist (sessions, history, caches, logs,
conversations) stays on the host.

Symlinks in your own config folders are followed wherever they point. In a
folder one of them leads to (say, a skills repo you link in), a link is
followed only when it stays inside that folder, so a sandbox that can write
the repo can't link your SSH keys in.

### MCP servers of sbx's agents

For sbx's own agents, sbx-tools reads the MCP servers from the agent's own
config file on the host, in its own format, and stages only the servers,
never the rest of the file. Each run then merges them into the agent's MCP
file in the sandbox, in that file's format: the servers the last run added
are replaced, and every other entry stays, sbx's `mcp-gateway` included. A
server whose name the sandbox file already has for something else is left
out, with a log line.

Which servers come along (each one left out is logged with the reason):

- **Remote servers** (`url`, `serverUrl` or `httpUrl`) come along, and
  their hosts are allowed in the sandbox's network policy.
- **Local servers that run `npx`, `uvx`, `bunx`, `node`, `python3`, `uv`
  or `bun` by name** come along: the [mise kit](/docs/guides/mise-kit/)
  has those programs.
- **Local servers that run anything else** (a path such as
  `/opt/homebrew/bin/some-mcp`, or a program the sandbox doesn't have)
  stay on the host, and the log line says how to reach it from the sandbox
  instead: `sbx mcp add NAME --command CMD --args ...`, which runs it on
  the host, with your full permissions there, behind sbx's MCP gateway.
- **A server that runs `sbx-tools`** and an entry named `mcp-gateway`
  (sbx's own) never come along.

### Secrets in config files

Without `--with-credentials`, the config files on the list lose their
secrets before they are staged, and sbx-tools says what it left out:

- MCP `headers` and `env` values, unless the value only names a variable
  (`GITHUB_TOKEN`, `${GITHUB_TOKEN}`, `Bearer ${TOKEN}`) or a `!command`.
- Keys such as `apiKey`, `token`, `password` or `clientSecret` with a
  literal value. Names and `!commands` stay.
- A user name, password or query string in a server URL. A server whose
  URL path looks like a token is left out.
- A YAML file (`models.yml`, `config.yml`) with a literal secret stays on
  the host whole. Use an environment variable name or a `!command` for the
  key, or pass `--with-credentials`.

Folders (`skills/`, `agents/`, `hooks/`, ...) are copied as they are, so
keep keys out of hook scripts.

A file outside these lists doesn't come along. Put project-specific agent
config in the project instead: the workspace is mounted, so the agent sees
it.

## MCP servers

- **Remote (HTTP) servers** work once their hosts are allowed, which
  `sbx-tools run` does for each sandbox. Their OAuth tokens stay on the
  host, so they answer `401` until you sign in inside the sandbox or pass
  `--with-credentials`.
- **stdio servers** that use `npx`, `uvx`, `bunx` or `node` work with the
  [mise kit](/docs/guides/mise-kit/).
- **stdio servers** that point at a macOS-only program are copied as they
  are in omp's and agy's files; the agent reports them and skips them. For
  sbx's own agents they stay on the host
  ([above](#mcp-servers-of-sbxs-agents)).
- **sbx's MCP gateway** is added to omp and agy as `sbx-gateway`, so servers
  you register on the host with `sbx mcp add` reach them. sbx adds it
  itself to claude, codex, copilot, devin, kiro and opencode, as
  `mcp-gateway`. This is how [delegation](/docs/guides/delegation/) works.

## Credentials

By default, no host secret enters the sandbox.

| Agent | How it signs in |
| --- | --- |
| sbx's agents (claude, codex, copilot, ...) | The key or sign-in you store in `sbx` (`sbx secret set`), which sbx's proxy injects, or a sign-in inside the sandbox; [the line for each agent](/docs/guides/delegation/#agents-that-do-the-task) |
| omp, Anthropic | The Claude subscription or API key stored in `sbx`; sbx's proxy injects it and the sandbox only sees a placeholder |
| omp, other providers | `/login` once inside omp |
| agy | Google sign-in once inside the sandbox |

For omp and agy, sign-ins made inside a sandbox are saved to a store that
every sandbox of the same template shares, kept after `sbx rm`. Your host
tokens are never touched.

`--with-credentials` also copies your host sign-ins in, through a second
read-only mount (`/run/host-auth`). It works for claude, claude-acp, omp and agy; the
other agents refuse it:

| With | It copies |
| --- | --- |
| `sbx run omp` | agy's token files, the output of `omp auth export` on the host, and the omp and agy config files with their secrets |
| `sbx run agy` | agy's token files, and the agy config files with their secrets |
| `sbx run claude` | Your MCP servers from `~/.claude.json` with their `headers` (such as `Authorization` tokens), `env` values and full URLs |

```console
$ sbx run omp --with-credentials
```

Use it only for sandboxes you trust with those tokens, for example when a
remote MCP server answers `401` and you'd rather not sign in again inside.
In omp and agy, sign-ins copied this way are then saved to the template's
shared store like any other, so they stay after you stop passing the
flag. A run without the
flag empties the `/run/host-auth` mount again.

`sbx env run` has no equivalent; sign in inside the sandbox instead.

The design behind this, with the options that were rejected, is in
[docs/config-sync.md](https://github.com/ricardodantas/sbx-tools/blob/main/docs/config-sync.md)
on GitHub.
