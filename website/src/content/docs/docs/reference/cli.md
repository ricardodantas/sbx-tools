---
title: CLI commands and flags
description: Every sbx-tools command and flag. sbx-tools <command> --help prints the same.
---

`sbx-tools <command> --help` is the source of truth; this page lists the
same commands and flags, with each flag's default, when to reach for it,
and an example. Run every command on the host, not inside a sandbox.

| Command | What it does |
| --- | --- |
| [`run`](#sbx-tools-run) | Start or re-attach to a sandbox with your host config |
| [`setup`](#sbx-tools-setup) | One-time setup of your shell and `sbx`; safe to re-run |
| [`shell-init`](#sbx-tools-shell-init) | Print the shell function behind `sbx run` |
| [`init`](#sbx-tools-init) | Write a project's `sbxenv.yaml` |
| [`stage`](#sbx-tools-stage) | Copy the allowlisted host config into a folder |
| [`allow-mcp-hosts`](#sbx-tools-allow-mcp-hosts) | Allow the remote MCP hosts in a staged config |
| [`mcp`](#sbx-tools-mcp) | The delegation MCP server |
| [`mcp refresh`](#sbx-tools-mcp-refresh) | After an upgrade, point `sbx`'s registrations of sbx-tools servers at the new binary |
| [`op-mcp`](#sbx-tools-op-mcp) | The 1Password MCP server |
| [`op-mcp add`](#sbx-tools-op-mcp-add) | Check and register the 1Password server with `sbx` |

## Version and help

```console
$ sbx-tools --version         # prints the version, such as "sbx-tools 1.8.1"
$ sbx-tools init --help       # flags of one command
$ sbx-tools help run          # run hands its flags to sbx, so ask help for it
```

`run` reads its own flags and passes every other one to `sbx create`, so
`sbx-tools run --help` is rejected; use `sbx-tools help run` instead.

## Environment variables

sbx-tools reads these on the host. Leave them unset unless one of the
reasons below applies.

| Variable | Default | Use it when |
| --- | --- | --- |
| `SBX_BIN` | `sbx` | Your `sbx` isn't on `PATH`, or you want sbx-tools to call a wrapper or another build |
| `SBX_OMP_KIT`, `SBX_AGY_KIT`, `SBX_MISE_KIT` | `ghcr.io/ricardodantas/sbx-tools/<image>:1` | You want a pinned release (such as `omp:1.2.0`) instead of the newest `1.x` |
| `SBX_CLAUDE_KIT` | `claude` | You start `claude` from another kit than sbx's built-in agent |
| `XDG_CACHE_HOME` | `$HOME/.cache` | You keep caches elsewhere. Staged config goes to `$XDG_CACHE_HOME/sbx-tools/<sandbox>/`, delegation state to `$XDG_CACHE_HOME/sbx-tools/delegations/` |

A new image only reaches a new sandbox, so give a pinned run its own name:

```console
$ SBX_OMP_KIT=ghcr.io/ricardodantas/sbx-tools/omp:1.2.0 sbx-tools run omp --name omp-pinned
```

## sbx-tools run

```console
$ sbx-tools run TEMPLATE [--name NAME] [--with-credentials] [--no-sync] [--no-mise] [--dry-run] [SBX_CREATE_FLAGS...] [PATH[:TARGET][:ro]...] [-- AGENT_ARGS...]
```

Use it to work in a project with omp, agy or Claude Code in a sandbox that
has your host config. `TEMPLATE` is `omp`, `agy` or `claude` (sbx's
built-in agent, plus your MCP servers). After [`setup`](#sbx-tools-setup),
`sbx run omp|agy|claude` calls it for you; type `sbx-tools run` in a shell
that hasn't loaded the hook yet.

```console
$ cd my-project
$ sbx-tools run omp                         # creates omp-my-project, or re-attaches to it
$ sbx-tools run claude --name claude-api    # a name that isn't tied to the folder
$ sbx-tools run agy --no-sync --no-mise     # a clean agy: no host config, no mise kit
```

Each run copies your host config again, creates the sandbox if it doesn't
exist, allows the remote MCP hosts in that config, then attaches. For
`claude` it also merges your MCP servers into the sandbox's
`~/.claude.json`.

| Flag | Default | Use it when |
| --- | --- | --- |
| `--name NAME` | `<template>-<folder>`, lowercased, letters, digits and dashes, at most 63 characters | You want two sandboxes for one folder, or another folder with the same name already has a sandbox. Up to 63 letters, digits, `.`, `_` and `-`, not starting with `.` or `-` |
| `--with-credentials` | Off: tokens, sign-ins, MCP `headers` and keys in config files stay on the host | You trust this sandbox with your host sign-ins and don't want to sign in again inside it |
| `--no-sync` | Off: your config is copied on every run | You want the agent without your MCP servers, skills and settings, for example to rule them out while debugging |
| `--no-mise` | Off: the mise kit is added | The project doesn't need the toolchain, or you add your own kit. Applies only when the sandbox is created |
| `--dry-run` | Off | You want to see the `sbx` commands (name, kits, mounts) before anything is created. It still copies your config, but runs no host program (`omp auth export`) |

`--dry-run` prints each command quoted, one per line. From `my-project`,
with your home folder in place of `$HOME`:

```console
$ sbx-tools run omp --dry-run
+ 'sbx' 'create' '--name' 'omp-my-project' '--kit' 'ghcr.io/ricardodantas/sbx-tools/mise:1' 'ghcr.io/ricardodantas/sbx-tools/omp:1' '.' '$HOME/.cache/sbx-tools/omp-my-project/config:/run/host-config:ro' '$HOME/.cache/sbx-tools/omp-my-project/auth:/run/host-auth:ro'
+ 'sbx' 'run' '--name' 'omp-my-project'
```

Everything else on the line goes somewhere else:

- **Other flags go to `sbx create`**, such as `--cpus`, `--memory`,
  `-e KEY=VALUE`, `--publish` or `--static-mcp`. Use them for more
  resources, environment variables, ports, or a fixed set of MCP servers.
  `command sbx create --help` lists them all.
- **Plain arguments are workspaces**, as `PATH[:TARGET][:ro]`. The default
  is `.`. The first one is the main workspace and names the sandbox, so
  list `.` first when you add a second folder.
- **Arguments after `--` go to the agent**, on every run. Use them to pick
  a model or another agent flag for this session.

```console
$ sbx run omp --cpus 4 --memory 8g            # more resources (first run only)
$ sbx run omp . ../shared-lib:ro              # the project, plus a read-only folder next to it
$ sbx run claude --static-mcp sbx-tools       # only the sbx-tools MCP server
$ sbx run omp -- --model sonnet               # an omp flag for this session
```

An existing sandbox is only reused from the folder it was made for (its
main workspace). When a sandbox with the name exists for another folder,
such as `~/oss/app` and `~/dev/app`, `run` stops before copying anything
and says so: pass `--name`, or `sbx rm` the old sandbox. This keeps your
config and `--with-credentials` sign-ins out of another project's sandbox.

`--no-mise`, `sbx create` flags and extra workspaces only apply when the
sandbox is created. On an existing sandbox they're ignored with a warning;
`sbx rm` it and run again to change them. See
[Running agents](/docs/guides/running-agents/).

## sbx-tools setup

```console
$ sbx-tools setup [--no-modify-rc] [--no-sbx-settings] [--no-mcp-refresh] [--no-skill] [--shell SHELL] [--path-dir DIR]
```

Run it once after installing. The install script and mise run it for you;
after Homebrew, Cargo or a downloaded binary, run it yourself. Run it again
whenever you like: it changes nothing that is already in place.

```console
$ sbx-tools setup
  sbx: allowed ghcr.io/ricardodantas/sbx-tools/ in kit.allowedSources

Done. Open a new terminal, then from any project folder:
  sbx run omp
```

Above the `sbx:` line, a `shell:` line names the rc file it changed; below
it, `mcp:` lines (only when sbx-tools servers are registered) say what
[`mcp refresh`](#sbx-tools-mcp-refresh) did, and a `skill:` line says
whether the skill was installed. On a second run
they report that the hook is already loaded and the images already
allowed. An empty `kit.allowedSources` (`[]`, no remote kits at all) is
left alone, with the command to allow the images. [Install](/docs/install/#what-setup-does)
explains each step.

| Flag | Default | Use it when |
| --- | --- | --- |
| `--no-modify-rc` | Off: adds the hook to your rc file | You manage your dotfiles yourself and add `eval "$(sbx-tools shell-init)"` by hand |
| `--no-sbx-settings` | Off: adds the images to `kit.allowedSources` | Someone else manages your `sbx` settings, or you set the list by hand |
| `--no-mcp-refresh` | Off: runs [`mcp refresh`](#sbx-tools-mcp-refresh), which registers sbx-tools servers that run an old binary again | You manage your `sbx mcp` registrations yourself |
| `--no-skill` | Off: installs the agent skill with `npx skills add` | You don't use coding agents on the host, have no Node.js, or install skills another way |
| `--shell SHELL` | From `$SHELL` | `$SHELL` isn't the shell you use, such as in a script. `zsh` or `bash`; any other shell is skipped with a note |
| `--path-dir DIR` | None | The binary is in a folder that isn't on `PATH`. Setup adds an `export PATH` line for it, always with an absolute path (a relative `DIR` is taken from the current folder). The install script passes its `--dir` |

The rc file is `${ZDOTDIR:-$HOME}/.zshrc` for zsh, and `~/.bashrc` for bash
(`~/.bash_profile` on macOS). An empty `ZDOTDIR` counts as unset. A relative
`ZDOTDIR` is skipped with a note, since zsh resolves it against the folder
each shell starts in: set it to an absolute path and run setup again.

```console
$ sbx-tools setup --no-modify-rc --no-skill   # only the sbx steps
$ sbx-tools setup --shell bash                # set up bash, whatever $SHELL says
$ sbx-tools setup --path-dir "$HOME/bin"      # the binary lives in ~/bin
```

Setup refuses a `--path-dir` whose name holds `"`, `$`, `` ` ``, `\`, `:` or
a control character, which the rc line can't hold as one plain `PATH`
entry. With `--path-dir`, the block it appends looks like this (`$HOME`
stays literal):

```sh
# sbx-tools: `sbx run omp` and `sbx run agy`
export PATH="$HOME/bin:$PATH"
eval "$(sbx-tools shell-init)"
```

## sbx-tools shell-init

```console
$ eval "$(sbx-tools shell-init)"
```

Prints the shell function behind `sbx run`. `setup` adds the line above to
your rc file, so you only call it yourself when you skipped that step
(`--no-modify-rc`), or to load the hook in the current shell without
opening a new terminal. It works in bash and zsh. It prints:

```sh
# sbx-tools: `sbx run omp`, `sbx run agy` and `sbx run claude` start with
# your host config; every other sbx command is unchanged.
sbx() {
  case "${1-} ${2-}" in
    "run omp"|"run agy"|"run claude") shift; command sbx-tools run "$@" ;;
    *) command sbx "$@" ;;
  esac
}
```

`command sbx ...` skips the function and calls `sbx` itself.

## sbx-tools init

```console
$ sbx-tools init [--agent AGENT] [--kit KIT]... [--no-kits] [--name NAME] [-y] [--force] [-o FILE] [DIR]
```

Use it to keep a project's sandbox setup in a file you can commit, so
`sbx env run` starts the same agent and kits for you and your team. With no
flags, in a terminal, it asks for the agent, the kits and the name.

```console
$ sbx-tools init                                          # asks
$ sbx-tools init --agent omp --yes                        # omp plus the mise kit, no questions
$ sbx-tools init --agent claude --name claude-api --yes   # fixed sandbox name
$ sbx-tools init --agent codex --no-kits --yes            # the agent alone
$ sbx-tools init --agent agy --yes -o sbxenv.agy.yaml     # a second file next to the first
$ sbx-tools init --agent omp --yes --force                # replace an existing sbxenv.yaml
$ sbx-tools init --agent omp --yes ../api                 # write into another folder
```

It prints `Wrote <path>/sbxenv.yaml. Start it with: sbx env run`. For `omp`
and `agy` it also creates `.sbx/host-config/`, which git ignores. It refuses
to write through a symlink at the file, `.sbx` or `.sbx/host-config`, even
with `--force`. Start the
sandbox with `sbx env run`, or `sbx env run sbxenv.agy.yaml` for a file
with another name. [sbxenv.yaml](/docs/reference/sbxenv/) shows what it
writes.

| Flag | Default | Use it when |
| --- | --- | --- |
| `--agent AGENT` | Asked; required without a terminal | Always with `--yes`. `omp` or `agy` bring your host config; a built-in sbx agent (`claude`, `codex`, `copilot`, `cursor`, `devin`, `docker-agent`, `droid`, `kiro`, `opencode`, `shell`) gets only the kits |
| `--kit KIT` | `mise` | You want other or more kits. `mise` becomes its full reference; any other value is written as given. Repeatable |
| `--no-kits` | Off | You want no kits at all. Can't be combined with `--kit` |
| `--name NAME` | Asked, suggesting `<agent>-<folder>`; left out of the file with `--yes` | You want a fixed sandbox name instead of sbx's default |
| `-y`, `--yes` | Off: asks in a terminal | Scripts, CI, or an agent running it for you |
| `--force` | Off: stops if the file exists | You want to replace the file. In a terminal it asks instead |
| `-o`, `--output FILE` | `sbxenv.yaml` | You keep more than one environment file in the project. A file name, not a path |
| `DIR` | `.` | The project is another folder |

## sbx-tools stage

```console
$ sbx-tools stage TEMPLATE DIR
```

Makes `DIR` hold exactly the allowlisted host config for `TEMPLATE` (`omp`,
`agy` or `claude`), plus a `.sbx-meta` file with your home path, which the
sandbox uses to rewrite paths, and a `.gitignore` (`*`) that keeps it out
of git. **Anything already in `DIR` is deleted.** It refuses a `DIR`, or a
parent of it, that is a symlink or belongs to another user, and it takes
secrets out of config files ([Config sync](/docs/guides/config-sync/#secrets-in-config-files)).
`run` does this for you; `init` writes it as the file's `initialize` step.
Call it yourself to see exactly what a sandbox would get:

```console
$ sbx-tools stage omp /tmp/omp-config
$ find /tmp/omp-config -type f       # for example, with only an omp MCP config on the host
/tmp/omp-config/.gitignore
/tmp/omp-config/.sbx-meta
/tmp/omp-config/.omp/agent/mcp.json
```

See [Config sync](/docs/guides/config-sync/#what-gets-copied) for the list.

## sbx-tools allow-mcp-hosts

```console
$ sbx-tools allow-mcp-hosts DIR SANDBOX [--dry-run]
```

Reads the MCP config files `stage` writes under `DIR` (omp's `mcp.json`,
agy's `mcp_config.json` files, Claude's `mcp-servers.json`), collects the
`url`, `serverUrl` and `httpUrl` hosts of their `mcpServers`, and allows
them for `SANDBOX` with `sbx policy allow network`. A host is allowed only
when your own MCP config on the host names it too, and only public host
names and public IPv4 addresses pass: `localhost`, private, loopback and
link-local addresses, IPv6 literals, wildcards and commas are skipped.
`run` does this for you, and `init` writes it as the file's `postCreate`
step. Call it yourself when you staged config by hand, or after adding a
remote MCP server to a sandbox that already exists.

| Flag | Default | Use it when |
| --- | --- | --- |
| `--dry-run` | Off | You want to see which hosts it would allow first |

```console
$ sbx-tools allow-mcp-hosts .sbx/host-config omp-my-project --dry-run
+ 'sbx' 'policy' 'allow' 'network' 'mcp.example.com:443' '--sandbox' 'omp-my-project'
```

It prints nothing when the config has no remote servers. If `sbx` refuses,
it prints the `sbx policy allow network` command to run yourself.

## sbx-tools mcp

```console
$ sbx mcp add sbx-tools --command sbx-tools --args mcp,--allow-root,$HOME/dev
```

The delegation MCP server (stdio). Use it when you want an agent in one
sandbox to hand a task to another coding agent (omp, agy, or any agent sbx
runs but `shell`). By default each task runs in a sandbox the server
creates, `dlg-<agent>-<folder>`; with `--allow-sandbox`, also in a sandbox
of yours that the caller names. You don't run
it yourself: you register it with `sbx` once, and `sbx` starts it. Then
give a sandbox the server, at creation or later:

```console
$ sbx run omp --static-mcp sbx-tools
$ sbx mcp load sbx-tools --sandbox omp-my-project
```

| Flag | Default | Use it when |
| --- | --- | --- |
| `--allow-root DIR` | None: every delegation gets an empty scratch folder | Delegated agents should work on your projects. They may use any folder inside `DIR`. Repeatable |
| `--allow-sandbox NAME` | None: `delegate` refuses a `sandbox` argument | Tasks may run in `NAME`, a sandbox you made, when the caller names it, with that sandbox's agent, config, sign-ins and MCP servers. Names starting with `dlg-` are refused. Repeatable |
| `--rex` | Off | You want to watch each delegated run in a Rex pane: a tab named for the sandbox in the Rex session `sbx-tools`, made on first use, opened without taking focus. Shows in Rex for Mac; on Linux, where Rex is only a server, only in a Rex app connected to that server. Needs `rex` on `PATH`; if no pane opens, the run's log has a `rex:` line saying why and runs still work |

`--args` takes the server's arguments as one comma-separated list:

```console
$ sbx mcp add sbx-tools --command sbx-tools --args mcp                                          # scratch folders only
$ sbx mcp add sbx-tools --command sbx-tools --args mcp,--allow-root,$HOME/dev,--allow-root,$HOME/work
$ sbx mcp add sbx-tools --command sbx-tools --args mcp,--allow-root,$HOME/dev,--rex
$ sbx mcp add sbx-tools --command sbx-tools --args mcp,--allow-root,$HOME/dev,--allow-sandbox,omp-sbx
```

To change the flags later, remove the server with `sbx mcp rm sbx-tools`
and add it again. Registered as `--command sbx-tools`, sbx finds the
upgraded binary on its own `PATH` each time it starts the server; a full
path into one version's folder is what
[`mcp refresh`](#sbx-tools-mcp-refresh) fixes. See [Delegation](/docs/guides/delegation/) and the
[tools it gives agents](/docs/reference/mcp-tools/#delegation-mcp).

## sbx-tools mcp refresh

```console
$ sbx-tools mcp refresh [--dry-run] [NAME...]
```

After an upgrade, registers again each sbx-tools server (`mcp` or
`op-mcp`) that `sbx` starts by a full path to another sbx-tools binary, or
to one that no longer exists, such as an old version's folder under mise.
The new registration runs the sbx-tools you run this with: a stable path
to it from your `PATH` when there is one (Homebrew's link, `~/.local/bin`,
mise's `latest` folder), else the path it runs from. Its arguments stay as
they were and are never printed. [`setup`](#sbx-tools-setup) runs it, so
you rarely need to.

It leaves alone every other server, a server registered as the name
`sbx-tools` (sbx looks that up on its `PATH` each time it starts the
server), a launcher such as a mise shim, and a server that already runs
this binary. With nothing stale, it changes nothing.

```console
$ sbx-tools mcp refresh
1password: registered again to run ~/.local/share/mise/installs/github-ricardodantas-sbx-tools/latest/sbx-tools (was ~/.local/share/mise/installs/github-ricardodantas-sbx-tools/1.12.0/sbx-tools)
sbx-tools: registered by name (sbx-tools), so sbx finds the upgraded one on its PATH; nothing to do
Sandboxes that had 1password loaded refuse its tools until you load it again (restarting the sandbox isn't enough): sbx mcp load 1password --sandbox SANDBOX
```

| Flag | Default | Use it when |
| --- | --- | --- |
| `NAME` | Every registered server | Only these servers. A name `sbx` doesn't have is an error |
| `--dry-run` | Off | To see what would change first |

A server already running in a sandbox keeps the old version after an
upgrade until you load it again with `sbx mcp load NAME --sandbox SANDBOX`;
restarting the sandbox doesn't restart it.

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
| `--vault NAME` | Vault agents may use, by name or ID, for reads and writes. Repeatable; default every vault the service account sees | Always, to name the vaults agents get |
| `--environment NAME` | Environment agents may use, for reads and writes. Repeatable; default every Environment it sees | To narrow Environments |
| `--op-bin PATH` | The `op` to run, such as the 1Password CLI beta for Environments | Any use of Environments |
| `--name NAME` | Label for this server in the audit log | Several servers write to one log |

```console
$ OP_SERVICE_ACCOUNT_TOKEN="$(op read "op://Private/sbx agents service account/credential")" sbx-tools op-mcp --vault Agents
```

Writes have no flag: agents can create and update items in any vault the
service account can write to (within `--vault`), create vaults if it may,
and create Environments and set variables where 1Password lets it. Nothing
can be deleted. For a read-only server, give the service account read-only
access in 1Password; see
[What agents can write](/docs/guides/1password/#what-agents-can-write).
Servers registered before 1.13.0 with the old write flags keep working:
the server ignores those flags and prints a note.

## sbx-tools op-mcp add

```console
$ sbx-tools op-mcp add --token-ref "op://Private/sbx agents service account/credential" --vault Agents
$ sbx-tools op-mcp add --token-file ~/.config/sbx-tools/op-token --vault Agents --vault Shared
$ sbx-tools op-mcp add --vault Agents     # token in OP_SERVICE_ACCOUNT_TOKEN
```

Checks the token and vaults, then registers the server with `sbx mcp add`.
The check shows each vault as read or read and write: agents can write
wherever the service account can. The token comes from `--token-ref`,
`--token-file` (not both) or, with neither, `OP_SERVICE_ACCOUNT_TOKEN`;
`add` stops if that is unset or empty. With the variable, the server is
registered with no token flag and reads it from the sbx daemon's
environment, so the daemon must have been started with it set; `add`
checks only your shell and ends with a note saying so. See
[Give it the token](/docs/guides/1password/#with-sbx).

| Flag | Effect | When to use it |
| --- | --- | --- |
| `--token-ref op://...` | Reference to the service account token | The default way to give the token |
| `--token-file PATH` | File holding the token (mode 0600), instead. Stored as an absolute path | The unlock prompt per sandbox is too often |
| neither | Use `OP_SERVICE_ACCOUNT_TOKEN`: checked from your shell, read by the server from the sbx daemon's environment | The daemon was started with the variable set |
| `--vault NAME` | Vault agents may use, for reads and writes. Repeatable; default every vault the service account sees | Always, to name the vaults agents get |
| `--environment NAME` | Environment agents may use, for reads and writes. Repeatable; default all | To narrow Environments |
| `--op-bin PATH` | The `op` to run, such as the 1Password CLI beta (needed for Environments) | Any use of Environments |
| `--name NAME` | Name to register under (default `1password`), used with `--static-mcp` and `sbx mcp load` | A second server with other access |
| `--replace` | Register again over an existing server of that name | After changing any flag. After an upgrade, [`mcp refresh`](#sbx-tools-mcp-refresh) (which `setup` runs) registers it again for you, keeping its flags |
| `--no-check` | Skip the check that the token and vaults work | You can't run the check now, for example offline |
| `--dry-run` | Print the `sbx` commands instead of running them. Checks nothing | To preview, or to register by hand |

Writes have no flag. Agents can create and update items in any vault the
service account can write to, create vaults when it was created with
`--can-create-vaults`, and create Environments and set variables where
1Password lets it. Nothing can be deleted. For a read-only server, give the
service account read-only access in 1Password.

See [1Password for agents](/docs/guides/1password/), with an example for
each flag in [Choose the flags](/docs/guides/1password/#choose-the-flags).
