---
title: Config sync and secrets
description: Which host config reaches the sandbox, and what stays on the host.
---

`sbx` doesn't bring your user-level agent config into a sandbox: a fresh
sandbox starts with an empty `~/.omp` and `~/.gemini`. sbx-tools copies an
allowlist of it in, on every start, and leaves your secrets behind.

## How it works

1. **Stage on the host.** `sbx-tools` copies the allowlisted config for the
   agent into a private folder on the host (mode `0700`), following
   symlinks. Secrets and agent state are never copied.
2. **Mount read-only.** The sandbox mounts that folder at
   `/run/host-config`, read-only.
3. **Copy in before the agent starts.** The template's launcher copies it
   into `/home/agent` and rewrites your host home path to `/home/agent` in
   text config files. Then it starts the agent.

So the sandbox never writes back to your host config, never shares a live
SQLite database with your host agent, and gets your latest config on every
`sbx run`. `--no-sync` skips the copy.

## What gets copied

| Agent | Copied, from your home folder |
| --- | --- |
| omp | `.omp/agent/`: `config.yml`, `mcp.json`, `models.yml`, `AGENTS.md`, `SYSTEM.md`, `agents/`, `hooks/`, `skills/`, `commands/`, `rules/` |
| agy | `.gemini/GEMINI.md`, `.gemini/skills/`; `.gemini/config/`: `config.json`, `hooks.json`, `mcp_config.json`, `agents/`, `skills/`; `.gemini/antigravity/mcp_config.json`; `.gemini/antigravity-cli/settings.json` |
| claude | From `~/.claude.json`, only the `mcpServers` entries with a `url`, without their `headers` |

The `omp` template gets the omp and agy lists (it ships both agents); the
`agy` template gets the agy list.

**Never copied**, even inside a copied folder: `*.db`, `*.db-*`,
`*.sqlite*`, `*.lock`, `*credentials*`, `*oauth*token*`, `.git`,
`node_modules` and `.DS_Store`. Anything not on the allowlist (sessions,
history, caches, logs, conversations) stays on the host.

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

`--with-credentials` also copies your host sign-ins in (agy's token files,
and for omp the output of `omp auth export`), through a second read-only
mount. Use it only for sandboxes you trust with those tokens.

The design behind this, with the options that were rejected, is in
[docs/config-sync.md](https://github.com/ricardodantas/sbx-tools/blob/main/docs/config-sync.md)
on GitHub.
