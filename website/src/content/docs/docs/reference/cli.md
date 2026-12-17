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
| [`run macos`](#sbx-tools-run-macos) | Open a shell in a macOS VM (Apple silicon, Tart) |
| [`macos`](#sbx-tools-macos) | List, stop, remove and update the macOS VMs `run macos` made, and set their network policy |
| [`setup`](#sbx-tools-setup) | One-time setup of your shell and `sbx`; safe to re-run |
| [`shell-init`](#sbx-tools-shell-init) | Print the shell function behind `sbx run` |
| [`init`](#sbx-tools-init) | Write a project's `sbxenv.yaml` |
| [`stage`](#sbx-tools-stage) | Copy the allowlisted host config into a folder |
| [`allow-mcp-hosts`](#sbx-tools-allow-mcp-hosts) | Allow the remote MCP hosts in a staged config |
| [`mcp`](#sbx-tools-mcp) | The delegation MCP server |
| [`mcp refresh`](#sbx-tools-mcp-refresh) | After an upgrade, point `sbx`'s registrations of the delegation server at the new binary |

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
| `SBX_<AGENT>_KIT` for sbx's agents, such as `SBX_CLAUDE_KIT` (`-` becomes `_`: `SBX_DOCKER_AGENT_KIT`) | The agent's name: sbx's own agent | You start one of sbx's agents from another kit |
| `SBX_TOOLS_SYNC` | `skills,agents,mcp` | You want another default for `run --sync`, for example `skills,agents,mcp,rules`. `--sync` and `--no-sync` win over it |
| `SBX_TOOLS_DELEGATE` | Unset: every new sandbox can [delegate](/docs/guides/delegation/) | `0` turns delegation off for every `run`, like `--no-delegate` |
| `SBX_TOOLS_CHAT` | Unset: a chat of omp, agy, claude, codex or copilot can take questions from other agents ([how](/docs/guides/delegation/#follow-it-in-a-chat)) | `0` starts `sbx run` as before for every `run`, like `--no-chat` |
| `SBX_TOOLS_LIVE` | Unset | `1` does what `--live` does, for every `run` |
| `XDG_CACHE_HOME` | `$HOME/.cache` | You keep caches elsewhere. Staged config goes to `$XDG_CACHE_HOME/sbx-tools/<sandbox>/`, delegation state to `$XDG_CACHE_HOME/sbx-tools/delegations/`, the macOS VM list to `$XDG_CACHE_HOME/sbx-tools/macos/` |
| `TART_BIN` | `tart` | `run macos` and `macos` should call another Tart binary |
| `SBX_MACOS_IMAGE` | Cirrus Labs' `macos-tahoe-xcode:27.2`, pinned by digest | You build your own image (Cirrus Labs' Packer templates) or want another Xcode. A new value rebuilds the base VM |

A new image only reaches a new sandbox, so give a pinned run its own name:

```console
$ SBX_OMP_KIT=ghcr.io/ricardodantas/sbx-tools/omp:1.2.0 sbx-tools run omp --name omp-pinned
```

## sbx-tools run

```console
$ sbx-tools run AGENT [--name NAME] [--with-credentials] [--sync LIST] [--no-sync] [--no-mise] [--no-delegate] [--no-chat] [--ask NAME]... [--live] [--rex] [--dry-run] [SBX_CREATE_FLAGS...] [PATH[:TARGET][:ro]...] [-- AGENT_ARGS...]
```

Use it to work in a project with an agent in a sandbox that has your host
config for that agent and the mise kit. `AGENT` is
`omp` or `agy` (this repo's templates), or any agent sbx ships: `claude`,
`codex`, `copilot`, `cursor`, `devin`, `docker-agent`, `droid`, `kiro`,
`opencode` or `shell`. Every agent but `shell` gets its own skills,
subagents and MCP servers from your host ([Supported
agents](/docs/reference/agents/) lists where each one keeps them).
`--with-credentials` works for claude, claude-acp, omp and agy only. After
[`setup`](#sbx-tools-setup), `sbx run AGENT` calls it for you, for every
agent but `shell`; type `sbx-tools run` in a shell that hasn't loaded the
hook yet.

```console
$ cd my-project
$ sbx-tools run omp                         # creates omp-my-project, or re-attaches to it
$ sbx-tools run claude --name claude-api    # a name that isn't tied to the folder
$ sbx-tools run agy --no-sync --no-mise     # a clean agy: no host config, no mise kit
$ sbx-tools run codex --sync skills,mcp     # sbx's Codex with your skills and MCP servers only
```

Each run copies your host config again, creates the sandbox if it doesn't
exist, allows the remote MCP hosts in that config, then attaches. On
re-attach it also checks the sandbox against the current mise kit: if the
kit now allows hosts the sandbox was created without, it names them and
prints the `sbx policy allow network` command that adds them. For sbx's
own agents it then copies your config in with `sbx exec` (a skill you
removed on the host is removed there too) and merges your MCP servers into
the agent's MCP file, keeping sbx's own entries. A sandbox made without
sbx-tools can't get your config: sbx-tools says to `sbx rm` it once.

For `claude`, `codex`, `cursor` and `opencode`, a new sandbox is made with
`--skills off` when skills are synced: sbx would otherwise mount its
skills store read-only over the folder your skills go to. Pass your own
`--skills` to keep sbx's store; your skills for that folder are then
skipped.

| Flag | Default | Use it when |
| --- | --- | --- |
| `--name NAME` | `<template>-<folder>`, lowercased, letters, digits and dashes, at most 63 characters | You want two sandboxes for one folder, or another folder with the same name already has a sandbox. Up to 63 letters, digits, `.`, `_` and `-`, not starting with `.` or `-` |
| `--with-credentials` | Off: tokens, sign-ins, MCP `headers` and keys in config files stay on the host | You trust this sandbox with your host sign-ins and don't want to sign in again inside it |
| `--sync LIST` | `skills,agents,mcp`, or `SBX_TOOLS_SYNC` when set | You want only some of your config: a comma list of `skills`, `agents` (subagents), `mcp` and `rules`, or `none`. `rules` adds your rules file (`CLAUDE.md`, `AGENTS.md`), off by default because host rules often name host-only tools. omp and agy copy their whole list unless it is `none` |
| `--no-sync` | Off: your config is copied on every run | Same as `--sync none`: the agent without your MCP servers, skills and settings, for example to rule them out while debugging |
| `--no-mise` | Off: the mise kit is added | The project doesn't need the toolchain, or you add your own kit. Applies only when the sandbox is created |
| `--no-delegate` | Off: the sandbox gets its own delegation server, `sbx-tools-<sandbox>`, registered with sbx and loaded with `--static-mcp` ([how](/docs/guides/delegation/#how-its-set-up)) | The agent shouldn't hand tasks to other agents, or you load MCP servers in sbx's dynamic mode. Applies only when the sandbox is created; `SBX_TOOLS_DELEGATE=0` does the same for every run |
| `--no-chat` | Off: for omp, agy, claude, codex and copilot in a terminal, `sbx run` runs on a pseudo-terminal sbx-tools owns, so other agents' questions can be typed into this chat ([how](/docs/guides/delegation/#follow-it-in-a-chat)) | You want `sbx run` started exactly as before, or nothing typed into this chat. `SBX_TOOLS_CHAT=0` does the same for every run |
| `--ask NAME` | Off: this sandbox's agent may ask open chats on the same project only | This agent should also ask sandbox `NAME`, a chat on another project (repeat the flag for more). It becomes `--allow-sandbox NAME` in this sandbox's delegation server, so with no chat of `NAME` open, a task runs in that sandbox headless. On an existing sandbox it registers the server again and reloads it |
| `--live` | Off: other agents' questions are typed into this chat | For claude (and claude-acp), codex (and codex-acp) and opencode: a question reaches this chat through the agent's own way in instead of being typed ([what it changes](/docs/guides/delegation/#live-paths-with---live)). Other agents print one line and keep the typing. `SBX_TOOLS_LIVE=1` does the same for every run |
| `--rex` | Off | You want this sandbox's delegated runs in Rex panes, and, on a Mac with Rex for Mac, a `delegate` with `mode` `chat` to open a missing chat for you in a Rex tab ([how](/docs/guides/delegation/#follow-it-in-a-chat)). It becomes `--rex` in the sandbox's delegation server; on an existing sandbox it registers the server again and reloads it |
| `--dry-run` | Off | You want to see the `sbx` commands (name, kits, mounts) before anything is created. It still copies your config, and says how much (files, folders and MiB, against the 20,000 and 256 MiB a stage may copy), but runs no host program (`omp auth export`) |

`--no-op-token` is still accepted so old scripts keep working, and
ignored: it prints a note. From 1.17.0 to 1.20.0 it kept a 1Password
service account token out of a new sandbox; since 1.21.0 sbx-tools passes
no token in. Give agents API keys as
[sbx custom secrets](/docs/guides/secrets/).

`--dry-run` prints each command quoted, one per line. From `my-project`,
with your home folder in place of `$HOME` and the full path of the
`sbx-tools` you ran in place of `SBX_TOOLS`:

```console
$ sbx-tools run omp --dry-run
+ 'sbx' 'mcp' 'add' 'sbx-tools-omp-my-project' '--command' 'SBX_TOOLS' '--args' 'mcp,--caller,omp-my-project'
+ 'sbx' 'create' '--name' 'omp-my-project' '--static-mcp' 'sbx-tools-omp-my-project' '--kit' 'ghcr.io/ricardodantas/sbx-tools/mise:1' 'ghcr.io/ricardodantas/sbx-tools/omp:1' '.' '$HOME/.cache/sbx-tools/omp-my-project/config:/run/host-config:ro' '$HOME/.cache/sbx-tools/omp-my-project/auth:/run/host-auth:ro'
+ 'sbx' 'run' '--name' 'omp-my-project'
```

The `mcp add` line is the sandbox's [delegation
server](/docs/guides/delegation/#how-its-set-up); it is left out when that
registration already exists, and with `--no-delegate`.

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
$ sbx run claude --static-mcp none            # no MCP servers (and no delegation)
$ sbx run omp -- --model sonnet               # an omp flag for this session
```

An existing sandbox is only reused from the folder it was made for (its
main workspace). When a sandbox with the name exists for another folder,
such as `~/oss/app` and `~/dev/app`, `run` stops before copying anything
and says so: pass `--name`, or `sbx rm` the old sandbox. This keeps your
config and `--with-credentials` sign-ins out of another project's sandbox.

`--no-mise`, `sbx create` flags and extra workspaces only apply when the sandbox is created. On an existing sandbox they're
ignored with a warning; `sbx rm` it and run again to change them. See
[Running agents](/docs/guides/running-agents/).

## sbx-tools run macos

```console
$ sbx-tools run macos [--name NAME] [--sync LIST] [--no-sync] [--with-credentials] [--with-signing P12] [--dry-run] [PATH[:TARGET][:ro]...]
```

Opens a login zsh in a macOS VM, in your project, on a Mac with Apple
silicon and [Tart](https://tart.run). The first run pulls the pinned
Xcode image (about 70 GB, once) and sets up a base VM; each folder then
gets its own copy, `sbx-macos-<folder>`, which keeps running after you
leave the shell. Run it again in the same folder to attach. Agents and
`asc` install themselves the first time you type their names. After
[`setup`](#sbx-tools-setup), `sbx run macos` calls it for you. The
[macOS VMs](/docs/guides/macos-vms/) guide covers what you need and how it
differs from a sandbox.

```console
$ cd my-app
$ sbx-tools run macos                       # makes sbx-macos-my-app, or attaches to it
$ sbx-tools run macos --sync skills,mcp     # only your skills and MCP servers
$ sbx-tools run macos . ../shared:ro        # the project, plus a read-only folder
```

| Flag | Default | Use it when |
| --- | --- | --- |
| `--name NAME` | `sbx-macos-<folder>` | You want two VMs for one folder, or another folder of that name has one |
| `--sync LIST` | `skills,agents,mcp`, or `SBX_TOOLS_SYNC` | As for [`run`](#sbx-tools-run), for every agent the VM installs |
| `--no-sync` | Off | Same as `--sync none` |
| `--with-credentials` | Off | Your claude, omp and agy sign-ins and MCP secrets should go into the VM |
| `--with-signing P12` | Off | A signing identity of yours should go into the VM's login keychain: a `.p12` as an `op://` reference or a path; its password from `SBX_TOOLS_P12_PASSWORD` or a prompt. The VM then holds its private key |
| `--dry-run` | Off | To see the `tart` commands first; it still stages your config |

Plain arguments are workspaces, as for `run`: each is mounted at its host
path unless `TARGET` names another absolute path. A VM keeps the
workspaces it was made with. Any other flag is an error: `run macos` has
no `sbx create` to pass it to. With two macOS VMs running, it stops before
making anything; [`macos stop`](#sbx-tools-macos-stop) one first.

## sbx-tools macos

```console
$ sbx-tools macos ls
$ sbx-tools macos stop NAME
$ sbx-tools macos gui NAME
$ sbx-tools macos rm NAME...
$ sbx-tools macos update [--dry-run]
$ sbx-tools macos policy ls|allow|rm [HOST...]
$ sbx-tools macos secret set-asc|ls|rm
```

Each command touches only VMs sbx-tools made, listed in
`~/.cache/sbx-tools/macos/vms.json`; a Tart VM you made yourself is left
alone, whatever its name.

### sbx-tools macos ls

Lists the VMs with their status (`running`, `stopped`, or `missing` when
Tart no longer has it), main workspace and image. `(older base)` marks a
VM made from a base VM that has since been rebuilt.

### sbx-tools macos stop

Stops a VM after flushing its disk. `sbx run macos` in its folder starts
it again.

### sbx-tools macos gui

Shows a VM's screen in Screen Sharing, for what only a person can do
there, such as signing in to Xcode with an Apple ID. The VM restarts with
a screen served on this Mac only (shells open in it end), and keeps it
until it stops; the next `run macos` after a stop starts it headless.

### sbx-tools macos rm

Stops and deletes VMs, with their staged config in
`~/.cache/sbx-tools/<name>/`. The base VM and the pulled image stay.

### sbx-tools macos update

Rebuilds the base VM when the pinned image (or `SBX_MACOS_IMAGE`) or the
setup changed, as the next `run macos` would. Existing VMs keep their
base.

| Flag | Default | Use it when |
| --- | --- | --- |
| `--dry-run` | Off | To see the `tart` commands first |

### sbx-tools macos policy

```console
$ sbx-tools macos policy ls
$ sbx-tools macos policy allow api.example.com '*.example.org' ocsp.example.net:80
$ sbx-tools macos policy rm api.example.com
```

The hosts every macOS VM may reach, through its proxy. `ls` prints each
rule with `default` (sbx-tools' list: Apple's developer and download
hosts, mise and GitHub releases, package registries, the model providers
and the agents' own services) or `added` (yours). `allow` takes
`HOST[:PORT]` (port 443 when left out; `*.example.com` for every name
under `example.com`); `rm` takes one of yours out, or a default (listed as
`removed (a default)` until you `allow` it again). Your changes are in
`~/.config/sbx-tools/macos/policy.txt` and apply at once to every running
VM. A request to any other host gets a 403 that names the `allow` command.

### sbx-tools macos secret

```console
$ sbx-tools macos secret set-asc --key-id ID [--issuer-id ID] [--key-type team|individual] (--ref REF | --command PATH | --file PATH)
$ sbx-tools macos secret ls
$ sbx-tools macos secret rm asc
```

Where to read your App Store Connect API key (`.p8`). sbx-tools stores
the IDs and the source in `~/.config/sbx-tools/macos/secrets.toml` (mode
600), never the key; `set-asc` reads the key once to check it. Every VM
then gets a placeholder key and token of its own, and its proxy signs
App Store Connect tokens with the real key (see
[macOS VMs](/docs/guides/macos-vms/#app-store-connect)).

| Flag | Default | Use it when |
| --- | --- | --- |
| `--key-id` | Required | The key's ID |
| `--issuer-id` | None | A team key: its issuer ID (required for team keys) |
| `--key-type` | `team` | `individual` for an individual key |
| `--ref` | None | The key is in 1Password: an `op://` reference, read with your `op` |
| `--command` | None | A program prints the key |
| `--file` | None | The key is a file on your Mac |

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
  sbx run claude    (or codex, omp, any sbx agent)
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
# sbx-tools: `sbx run AGENT` with your host config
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
# sbx-tools: `sbx run AGENT` starts AGENT with your host config (skills,
# subagents, MCP servers); `command sbx run AGENT` is plain sbx. Every
# other sbx command is unchanged.
sbx() {
  case "${1-} ${2-}" in
    "run omp"|"run agy"|"run claude-acp"|"run codex-acp"|"run claude"|"run codex"|"run copilot"|"run cursor"|"run devin"|"run docker-agent"|"run droid"|"run kiro"|"run opencode"|"run macos") shift; command sbx-tools run "$@" ;;
    *) command sbx "$@" ;;
  esac
}
```

Every agent but `shell` goes through sbx-tools, and so does `run macos`.
`command sbx ...` skips the function and calls `sbx` itself, so `command
sbx run codex` is sbx's own command.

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
$ sbx-tools stage AGENT DIR
```

Makes `DIR` hold exactly the allowlisted host config for `AGENT`, plus a `.sbx-meta` file with your home path, which the
sandbox uses to rewrite paths, and a `.gitignore` (`*`) that keeps it out
of git. **Anything already in `DIR` is deleted.** It refuses a `DIR`, or a
parent of it, that is a symlink or belongs to another user, and it takes
secrets out of config files ([Config sync](/docs/guides/config-sync/#secrets-in-config-files)).
`run` does this for you; `init` writes it as the file's `initialize` step.
`AGENT` is any agent `run` takes. For `omp` and `agy` that is the
template's allowlist; for one of sbx's agents, its skills and subagent
folders and its MCP servers, as with the default `--sync` (for `shell`,
nothing). Call it yourself to see exactly what a sandbox would get:

```console
$ sbx-tools stage codex /tmp/codex-config
$ find /tmp/codex-config -type f     # for example, with one skill and Codex MCP servers on the host
/tmp/codex-config/.gitignore
/tmp/codex-config/.sbx-meta
/tmp/codex-config/.agents/skills/review/SKILL.md
/tmp/codex-config/.sbx-tools/mcp/codex.json
```

The MCP servers are staged in `.sbx-tools/mcp/AGENT.json` and merged into
the agent's own MCP file in the sandbox. See
[Supported agents](/docs/reference/agents/) for each agent's folders, and
[Config sync](/docs/guides/config-sync/#what-gets-copied) for the
templates' lists.

## sbx-tools allow-mcp-hosts

```console
$ sbx-tools allow-mcp-hosts DIR SANDBOX [--dry-run]
```

Reads the MCP config files `stage` writes under `DIR` (omp's `mcp.json`,
agy's `mcp_config.json` files, and `.sbx-tools/mcp/<agent>.json` for sbx's
own agents), collects the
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
of yours that the caller names. You don't run it yourself, and you rarely
register it: [`run`](#sbx-tools-run) registers one per sandbox it makes,
`sbx-tools-<sandbox>`, which works in that sandbox's own workspaces
([how](/docs/guides/delegation/#how-its-set-up)). Register it yourself, as
above, for a sandbox `run` didn't make, or for `--allow-root`,
`--allow-sandbox` and `--rex`; then give a sandbox the server, at
creation or later:

```console
$ sbx run omp --static-mcp sbx-tools
$ sbx mcp load sbx-tools --sandbox omp-my-project
```

| Flag | Default | Use it when |
| --- | --- | --- |
| `--caller SANDBOX` | None | Set by [`run`](#sbx-tools-run) in each sandbox's own registration, `sbx-tools-<SANDBOX>`; you rarely give it yourself. The server reads `SANDBOX`'s workspaces with `sbx inspect`: a task without `workspace` works in its primary one, and may use its writable ones |
| `--allow-root DIR` | None: every delegation gets an empty scratch folder (without `--caller`) | Delegated agents should work on your projects. They may use any folder inside `DIR`. Repeatable |
| `--allow-sandbox NAME` | None: `delegate` refuses a `sandbox` argument | Tasks may run in `NAME`, a sandbox you made, when the caller names it, with that sandbox's agent, config, sign-ins and MCP servers. Names starting with `dlg-` are refused. Repeatable |
| `--rex` | Off | You want to watch each delegated run in a Rex pane: a tab named for the sandbox in the Rex session `sbx-tools` (reserved for sbx-tools), made on first use, opened without taking focus. Shows in Rex for Mac; on Linux, where Rex is only a server, only in a Rex app connected to that server. Needs `rex` on `PATH`; if no pane opens, the run's log has a `rex:` line saying why and runs still work. With `--caller`, on a Mac, `mode: "chat"` with no open chat also opens one for the user in a Rex tab |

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

After an upgrade, registers again each delegation server (`sbx-tools mcp`)
that `sbx` starts by a full path to another sbx-tools binary, or
to one that no longer exists, such as an old version's folder under mise.
The new registration runs the sbx-tools you run this with: a stable path
to it from your `PATH` when there is one (Homebrew's link, `~/.local/bin`,
mise's `latest` folder), else the path it runs from. Its arguments stay as
they were and are never printed. A sandbox's own registration
(`sbx-tools-<sandbox>`) registered again is loaded into that sandbox again
right away (`loaded into SANDBOX again`). A sandbox's registration whose
sandbox is gone (after `sbx rm`) is removed
(`removed (its sandbox SANDBOX is gone)`). [`setup`](#sbx-tools-setup)
runs it, so you rarely need to.

It leaves alone every other server, a server registered as the name
`sbx-tools` (sbx looks that up on its `PATH` each time it starts the
server), a launcher such as a mise shim, and a server that already runs
this binary. With nothing stale, it changes nothing.

```console
$ sbx-tools mcp refresh
delegate: registered again to run ~/.local/share/mise/installs/github-ricardodantas-sbx-tools/latest/sbx-tools (was ~/.local/share/mise/installs/github-ricardodantas-sbx-tools/1.12.0/sbx-tools)
sbx-tools: registered by name (sbx-tools), so sbx finds the upgraded one on its PATH; nothing to do
Sandboxes that had delegate loaded refuse its tools until you load it again (restarting the sandbox isn't enough): sbx mcp load delegate --sandbox SANDBOX
```

| Flag | Default | Use it when |
| --- | --- | --- |
| `NAME` | Every registered server | Only these servers. A name `sbx` doesn't have is an error |
| `--dry-run` | Off | To see what would change first |

A server already running in a sandbox keeps the old version after an
upgrade until you load it again with `sbx mcp load NAME --sandbox SANDBOX`;
restarting the sandbox doesn't restart it.
