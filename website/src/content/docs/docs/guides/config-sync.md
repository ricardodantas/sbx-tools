---
title: Config sync and secrets
description: Which host config reaches the sandbox, and what stays on the host.
---

`sbx` doesn't bring your user-level agent config into a sandbox: a fresh
sandbox starts with an empty `~/.omp` and `~/.gemini`. sbx-tools copies an
allowlist of it in, on every start, and leaves your secrets behind.

## How it works

1. **Stage on the host.** `sbx-tools` copies the allowlisted config for the
   agent into a private folder on the host (mode `0700`), following the
   symlinks you made in your config folders. Secrets and agent state are
   never copied, and secrets inside config files are taken out (see
   [below](#secrets-in-config-files)).
2. **Mount read-only.** The sandbox mounts that folder at
   `/run/host-config`, read-only.
3. **Copy in before the agent starts.** The template's launcher copies it
   into `/home/agent` and rewrites your host home path to `/home/agent` in
   text config files. Then it starts the agent.

So the sandbox never writes back to your host config, never shares a live
SQLite database with your host agent, and gets your latest config on every
`sbx run`. Files that exist only in the sandbox are left alone.

For `sbx run`, the staging folder is
`~/.cache/sbx-tools/<sandbox>/config` (or under `$XDG_CACHE_HOME` when you
set it). For `sbx env run`, it is `.sbx/host-config` in the project. Each
staging folder holds a `.gitignore` (`*`), so git never picks it up.

## Choose what reaches the sandbox

| You want | Run | Notes |
| --- | --- | --- |
| Your config, no secrets | `sbx run omp` | The default |
| Your config and your host sign-ins | `sbx run omp --with-credentials` | Only for sandboxes you trust with those tokens |
| Nothing from the host | `sbx run omp --name omp-clean --no-sync` | Use a new sandbox; an existing one keeps what earlier runs copied |

### Change your config and pick it up

Edit your host config as usual, then start the agent again. The copy runs
before every start, so there is nothing to remove or rebuild:

```console
$ sbx run omp
```

### See exactly what would be copied

`sbx-tools stage` makes a folder hold the allowlisted config for a
template (`omp`, `agy` or `claude`), the same way `sbx run` does. Point it
at a new folder and look:

```console
$ sbx-tools stage omp /tmp/omp-preview
$ find /tmp/omp-preview -type f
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
$ sbx-tools allow-mcp-hosts /tmp/omp-preview omp-myproject --dry-run
+ 'sbx' 'policy' 'allow' 'network' 'mcp.linear.app:443' '--sandbox' 'omp-myproject'
```

Only public host names and public IPv4 addresses pass: `localhost`, private,
loopback and link-local addresses, IPv6 literals and names with wildcards
or commas are skipped. Files in skill or agent packages never add a host.
Run it without
`--dry-run` to allow the hosts for a sandbox you created some other way.

## What gets copied

| Agent | Copied, from your home folder |
| --- | --- |
| omp | `.omp/agent/`: `config.yml`, `mcp.json`, `models.yml`, `AGENTS.md`, `SYSTEM.md`, `agents/`, `hooks/`, `skills/`, `commands/`, `rules/` |
| agy | `.gemini/GEMINI.md`, `.gemini/skills/`; `.gemini/config/`: `config.json`, `hooks.json`, `mcp_config.json`, `agents/`, `skills/`; `.gemini/antigravity/mcp_config.json`; `.gemini/antigravity-cli/settings.json` |
| claude | From `~/.claude.json`, only the `mcpServers` entries with a `url`, without their `headers` and without a user name, password or query string in the URL |

The `omp` template gets the omp and agy lists (it ships both agents); the
`agy` template gets the agy list.

**Never copied**, even inside a copied folder: `*.db`, `*.db-*`,
`*.sqlite*`, `*.lock`, `*credentials*`, `*oauth*token*`, `.env`, `.env.*`,
`*.pem`, `*.key`, `*.p12`, `id_*`, `.git`, `node_modules` and `.DS_Store`.
Anything not on the allowlist (sessions, history, caches, logs,
conversations) stays on the host.

Symlinks in your own config folders are followed wherever they point. In a
folder one of them leads to (say, a skills repo you link in), a link is
followed only when it stays inside that folder, so a sandbox that can write
the repo can't link your SSH keys in.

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
  are; the agent reports them and skips them.
- **sbx's MCP gateway** is added to omp and agy as `sbx-gateway`, so servers
  you register on the host with `sbx mcp add` reach them. This is how
  [delegation](/docs/guides/delegation/) and
  [1Password](/docs/guides/1password/) work.

## Credentials

By default, no host secret enters the sandbox.

| Agent | How it signs in |
| --- | --- |
| omp, Anthropic | The Claude subscription or API key stored in `sbx`; sbx's proxy injects it and the sandbox only sees a placeholder |
| omp, other providers | `/login` once inside omp |
| agy | Google sign-in once inside the sandbox |

Sign-ins made inside a sandbox are saved to a store that every sandbox of
the same template shares, kept after `sbx rm`. Your host tokens are never
touched.

`--with-credentials` also copies your host sign-ins in, through a second
read-only mount (`/run/host-auth`):

| With | It copies |
| --- | --- |
| `sbx run omp` | agy's token files, the output of `omp auth export` on the host, and the omp and agy config files with their secrets |
| `sbx run agy` | agy's token files, and the agy config files with their secrets |
| `sbx run claude` | Your remote MCP servers with their `headers` (such as `Authorization` tokens) and full URLs, and agy's token files |

```console
$ sbx run omp --with-credentials
```

Use it only for sandboxes you trust with those tokens, for example when a
remote MCP server answers `401` and you'd rather not sign in again inside.
Sign-ins copied this way are then saved to the template's shared store like
any other, so they stay after you stop passing the flag. A run without the
flag empties the `/run/host-auth` mount again.

`sbx env run` has no equivalent; sign in inside the sandbox instead.

The design behind this, with the options that were rejected, is in
[docs/config-sync.md](https://github.com/ricardodantas/sbx-tools/blob/main/docs/config-sync.md)
on GitHub.
