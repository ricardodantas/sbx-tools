---
title: CLI commands and flags
description: Every sbx-tools command and flag. sbx-tools <command> --help prints the same.
---

`sbx-tools <command> --help` is the source of truth; this page lists the
same commands and flags. Run every command on the host.

| Command | What it does |
| --- | --- |
| [`run`](#sbx-tools-run) | Start or re-attach to a sandbox with your host config |
| [`setup`](#sbx-tools-setup) | One-time setup of your shell and `sbx`; safe to re-run |
| [`shell-init`](#sbx-tools-shell-init) | Print the shell function behind `sbx run` |
| [`init`](#sbx-tools-init) | Write a project's `sbxenv.yaml` |
| [`stage`](#sbx-tools-stage) | Copy the allowlisted host config into a folder |
| [`allow-mcp-hosts`](#sbx-tools-allow-mcp-hosts) | Allow the remote MCP hosts in a staged config |
| [`mcp`](#sbx-tools-mcp) | The delegation MCP server |
| [`op-mcp`](#sbx-tools-op-mcp) | The 1Password MCP server |
| [`op-mcp add`](#sbx-tools-op-mcp-add) | Check and register the 1Password server with `sbx` |

`sbx-tools --version` prints the version.

## sbx-tools run

```console
$ sbx-tools run TEMPLATE [--name NAME] [--with-credentials] [--no-sync] [--no-mise] [--dry-run] [SBX_CREATE_FLAGS...] [PATH[:TARGET][:ro]...] [-- AGENT_ARGS...]
```

`TEMPLATE` is `omp`, `agy` or `claude` (sbx's built-in agent, plus your MCP
servers). The shell hook makes `sbx run omp|agy|claude` call this.

| Flag | Effect |
| --- | --- |
| `--name NAME` | Sandbox name (default `<template>-<folder>`, lowercased, at most 63 characters) |
| `--with-credentials` | Also hand your host sign-ins over |
| `--no-sync` | Copy no host config |
| `--no-mise` | Leave the mise kit out |
| `--dry-run` | Print the `sbx` commands instead of running them (it still stages) |

Every other flag goes to `sbx create`; plain arguments are workspace paths
(`PATH[:TARGET][:ro]`, the first is the main workspace); arguments after
`--` go to the agent. See [Running agents](/docs/guides/running-agents/).

## sbx-tools setup

```console
$ sbx-tools setup [--no-modify-rc] [--no-sbx-settings] [--no-skill] [--shell SHELL] [--path-dir DIR]
```

| Flag | Effect |
| --- | --- |
| `--no-modify-rc` | Leave your shell rc file alone |
| `--no-sbx-settings` | Leave `sbx`'s `kit.allowedSources` alone |
| `--no-skill` | Don't install the sbx-tools agent skill |
| `--shell SHELL` | Shell to set up, `zsh` or `bash` (default: from `$SHELL`) |
| `--path-dir DIR` | Also put `DIR` on `PATH` in the rc file when it isn't already |

## sbx-tools shell-init

```console
$ eval "$(sbx-tools shell-init)"
```

Prints a shell function that makes `sbx run omp`, `sbx run agy` and
`sbx run claude` call `sbx-tools run`, and passes every other `sbx` command
through. `setup` adds the line above to your rc file.

## sbx-tools init

```console
$ sbx-tools init [--agent AGENT] [--kit KIT]... [--no-kits] [--name NAME] [-y] [--force] [-o FILE] [DIR]
```

| Flag | Effect |
| --- | --- |
| `--agent AGENT` | `omp`, `agy`, or a built-in sbx agent such as `claude` |
| `--kit KIT` | Kit to add: `mise`, or any kit reference. Repeatable |
| `--no-kits` | Add no kits (the default is mise) |
| `--name NAME` | Sandbox name (default `<agent>-<folder>`) |
| `-y`, `--yes` | Don't ask; use flags and defaults |
| `--force` | Replace an existing file |
| `-o`, `--output FILE` | File name to write (default `sbxenv.yaml`) |
| `DIR` | Project folder (default `.`) |

Without `--yes` it asks. See [Projects and sbxenv.yaml](/docs/guides/projects/).

## sbx-tools stage

```console
$ sbx-tools stage TEMPLATE DIR
```

Makes `DIR` hold exactly the allowlisted host config for `TEMPLATE`, plus a
`.sbx-meta` file with your home path, which the sandbox uses to rewrite
paths. See [Config sync](/docs/guides/config-sync/#what-gets-copied).

## sbx-tools allow-mcp-hosts

```console
$ sbx-tools allow-mcp-hosts DIR SANDBOX [--dry-run]
```

Reads every `mcp*.json` under `DIR`, collects the `url`, `serverUrl` and
`httpUrl` hosts, and allows them for `SANDBOX` with
`sbx policy allow network`. `localhost`, `127.*` and `0.0.0.0` are skipped.
`--dry-run` prints the command instead.

## sbx-tools mcp

```console
$ sbx mcp add sbx-tools --command sbx-tools --args mcp,--allow-root,$HOME/dev
```

The delegation MCP server (stdio). You register it with `sbx`, which starts
it. See [Delegation](/docs/guides/delegation/).

| Flag | Effect |
| --- | --- |
| `--allow-root DIR` | Host folder a delegated sandbox may use as its workspace. Repeatable. Without one, delegations get a scratch folder |
| `--rex` | Show each delegated run in a Rex pane on the host |

## sbx-tools op-mcp

The 1Password MCP server (stdio) that sbx starts. Register it with
[`op-mcp add`](#sbx-tools-op-mcp-add), which passes these flags for you;
run it directly only from another MCP client or to test it.

It takes the service account token from the first of `--token-ref`,
`--token-file` and `OP_SERVICE_ACCOUNT_TOKEN` in its environment. Started
by sbx, that environment is the sbx daemon's, not your shell's. See
[Give it the token](/docs/guides/1password/#give-it-the-token).

| Flag | Effect | When to use it |
| --- | --- | --- |
| `--token-ref op://...` | Reference to the service account token, read with your own `op` when the server starts | The default way to give the token |
| `--token-file PATH` | File holding the token (mode 0600), instead | The unlock prompt per sandbox is too often |
| `--vault NAME` | Vault agents may use, by name or ID. Repeatable; default every vault the service account sees | Always, to name the vaults agents get |
| `--environment NAME` | Environment agents may use. Repeatable; default every Environment it sees | To narrow Environments |
| `--allow-write` | Turn on the write tools (with the three flags below) | Only when you register by hand; `add` sets it for you |
| `--write-vault NAME` | Vault agents may create and update items in. Repeatable | Agents store new keys there |
| `--write-environment NAME` | Environment agents may set variables in. Repeatable | Agents change that Environment |
| `--allow-create-environment` | Let agents create Environments and set their variables | Agents set up new Environments |
| `--op-bin PATH` | The `op` to run, such as the 1Password CLI beta for Environments | Any use of Environments |
| `--name NAME` | Label for this server in the audit log | Several servers write to one log |

```console
$ OP_SERVICE_ACCOUNT_TOKEN="$(op read "op://Private/sbx agents service account/credential")" sbx-tools op-mcp --vault Agents
```

## sbx-tools op-mcp add

```console
$ sbx-tools op-mcp add --token-ref "op://Private/sbx agents service account/credential" --vault Agents
$ sbx-tools op-mcp add --token-file ~/.config/sbx-tools/op-token --vault Agents --write-vault Agents
```

Checks the token and vaults, then registers the server with `sbx mcp add`.
Any `--write-*` flag turns writes on. One of `--token-ref` and
`--token-file` is required: `add` can't use `OP_SERVICE_ACCOUNT_TOKEN`.

| Flag | Effect | When to use it |
| --- | --- | --- |
| `--token-ref op://...` | Reference to the service account token | The default way to give the token |
| `--token-file PATH` | File holding the token (mode 0600), instead. Stored as an absolute path | The unlock prompt per sandbox is too often |
| `--vault NAME` | Vault agents may look in. Repeatable; default every vault the service account sees | Always, to name the vaults agents get |
| `--write-vault NAME` | Vault agents may also create and update items in. Repeatable; added to the `--vault` list | Agents store new keys or generated values |
| `--environment NAME` | Environment agents may look in. Repeatable; default all | To narrow Environments |
| `--write-environment NAME` | Environment agents may also set variables in. Repeatable | Agents change that Environment |
| `--allow-create-environment` | Let agents create Environments | Agents set up new Environments |
| `--op-bin PATH` | The `op` to run, such as the 1Password CLI beta (needed for Environments) | Any use of Environments |
| `--name NAME` | Name to register under (default `1password`), used with `--static-mcp` and `sbx mcp load` | A second server with other access |
| `--replace` | Register again over an existing server of that name | After changing any flag |
| `--no-check` | Skip the check that the token and vaults work | You can't run the check now, for example offline |
| `--dry-run` | Print the `sbx` commands instead of running them. Checks nothing | To preview, or to register by hand |

See [1Password for agents](/docs/guides/1password/), with an example for
each flag in [Choose the flags](/docs/guides/1password/#choose-the-flags).
