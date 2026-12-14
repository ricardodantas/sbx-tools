---
title: Running agents
description: Start claude, omp, agy or any sbx agent with your host config.
---

From a project folder:

```console
# omp, with your host omp and agy config and the mise kit
$ sbx run omp

# agy, the same way
$ sbx run agy

# the built-in Claude agent from sbx, plus your remote MCP servers
$ sbx run claude

# any other agent, plus the mise toolchain
$ sbx run codex --kit ghcr.io/ricardodantas/sbx-tools/mise:1
```

`sbx run omp`, `sbx run agy` and `sbx run claude` go through
`sbx-tools run` (the shell hook from [setup](/docs/install/#what-setup-does)
routes them). They create the sandbox `<agent>-<folder>` the first time, for
example `omp-myproject`, and re-attach to it after that. Every other agent,
like `codex`, is plain `sbx`.

## Options

| Option | Effect |
| --- | --- |
| `--name NAME` | Use this sandbox name instead of `<agent>-<folder>` |
| `--with-credentials` | Also hand over your host sign-ins |
| `--no-sync` | Don't copy your host config |
| `--no-mise` | Leave out the mise kit |
| `--dry-run` | Print the `sbx` commands instead of running them |

Other flags go to `sbx create`, plain arguments are extra workspaces
(`PATH[:TARGET][:ro]`), and arguments after `--` go to the agent:

```console
$ sbx run omp --cpus 4 ../shared-lib:ro -- --model sonnet
```

Kits, create flags and workspaces only take effect when the sandbox is
created. To change them for an existing sandbox, remove it (`sbx rm
omp-myproject`) and run again. Your host config is copied in again on every
run, so config changes don't need that.

## Claude and MCP servers

`sbx run claude` keeps sbx's built-in Claude agent and adds your user-level
MCP servers from `~/.claude.json`:

- **Remote servers come along.** Servers with a `url` are added to Claude in
  the sandbox, and their hosts are allowed in its network policy.
- **Local servers are skipped.** stdio servers run host commands, which
  don't exist in the Linux sandbox.
- **Tokens stay on the host.** A server's `headers` (such as an
  `Authorization` token) are left out unless you pass `--with-credentials`.
- **OAuth sign-in hosts need one approval.** A server that signs in with
  OAuth finds its sign-in host at run time, so sbx asks first: approve it
  with `sbx policy approval ls` on the host.

:::note[A claude sandbox from before sbx-tools]
A sandbox made with plain `sbx run claude` has no staging mount, so it can't
pick up your servers. Remove it once, then start it again:

```console
$ sbx rm claude-myproject
$ sbx run claude
```
:::

## Sign in once

Sign-ins made inside a sandbox are kept by `sbx` in a store shared by every
sandbox of the same template, and kept after `sbx rm`. So you sign in once
per template, not once per project.

- **omp with a Claude subscription.** Store it in `sbx` once (`sbx setup` or
  `sbx secret set`), then approve the `anthropic` binding when the first
  interactive `sbx run omp` asks. The token stays outside the sandbox; sbx's
  proxy puts it into requests. You can also write the approval yourself in
  `~/.config/sbx/credentials.yaml`:

  ```yaml
  bindings:
    anthropic:
      oauth:
        domains: [api.anthropic.com, platform.claude.com]
  ```

  Or sign in inside omp with `/login anthropic`.
- **omp with other providers.** Sign in inside omp with `/login`.
- **agy.** Run `agy` once in the sandbox and finish the Google sign-in.

To reuse your host sign-ins instead, pass `--with-credentials`. Use it only
for sandboxes you trust with those tokens; see
[Config sync and secrets](/docs/guides/config-sync/#credentials).

## Environment overrides

`SBX_OMP_KIT`, `SBX_AGY_KIT`, `SBX_MISE_KIT` and `SBX_CLAUDE_KIT` replace
the kit references `sbx-tools run` uses, and `SBX_BIN` the `sbx` binary.
