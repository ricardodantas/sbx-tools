<p align="center">
  <img src="https://raw.githubusercontent.com/ricardodantas/sbx-tools/main/docs/assets/logo.jpg" alt="sbx-tools: secure AI sandbox" width="260">
</p>

<p align="center">
  <b>A toolkit for running AI coding agents in Docker Sandboxes, with the setup you already have.</b>
</p>

<p align="center">
  <a href="https://crates.io/crates/sbx-tools"><img src="https://img.shields.io/crates/v/sbx-tools.svg" alt="crates.io"></a>
  <a href="https://github.com/ricardodantas/sbx-tools/releases"><img src="https://img.shields.io/github/v/release/ricardodantas/sbx-tools?filter=cli-v*&label=release" alt="Latest release"></a>
  <a href="https://github.com/ricardodantas/sbx-tools/blob/main/LICENSE"><img src="https://img.shields.io/crates/l/sbx-tools.svg" alt="License: Apache-2.0"></a>
</p>

[Docker Sandboxes](https://docs.docker.com/ai/sandboxes/) (`sbx`) runs
coding agents in isolated microVMs. sbx-tools makes a sandboxed agent work
like the one on your machine: your MCP servers, skills and settings come
along (your tokens stay behind), a mise kit brings a ready toolchain, extra
templates add agents sbx doesn't ship yet, and agents in different
sandboxes can hand tasks to each other. More agents and kits are on the way.

```console
$ cd my-project
$ sbx run claude     # Claude Code, with your MCP servers
$ sbx run omp        # Oh My Pi, with your skills, agents and settings
$ sbx run agy        # Google Antigravity, signed in once for every project
$ sbx run codex --kit ghcr.io/ricardodantas/sbx-tools/mise:1   # any sbx agent, plus a ready toolchain
$ sbx-tools init     # keep the project's sandbox setup in sbxenv.yaml
```

Each project gets its own sandbox. Run the same command tomorrow and you're
back in it.

## Install

You need the [`sbx` CLI](https://docs.docker.com/ai/sandboxes/) (v0.56 or later)
on macOS with Apple silicon or on Linux with KVM.

### Automatic

```console
$ curl -fsSL https://raw.githubusercontent.com/ricardodantas/sbx-tools/main/install.sh | sh
```

The script does the manual steps below for you:

1. downloads the right binary for your machine and checks its SHA-256
   checksum,
2. runs `sbx-tools setup`, which adds `eval "$(sbx-tools shell-init)"` to
   your `~/.zshrc` or `~/.bashrc` (`~/.bash_profile` on macOS), once, adds
   the sbx-tools images to `sbx`'s `kit.allowedSources`, keeping what's
   already there, and installs the sbx-tools skill for your coding agents
   through [skills.sh](https://skills.sh).

Open a new terminal and run `sbx run omp`. To leave your rc file or `sbx`
settings alone or skip the skill, pass `sh -s -- --no-modify-rc`,
`--no-sbx-settings` or `--no-skill`.

### Manual

**1. Install the binary**, whichever way you like:

```console
$ brew install ricardodantas/tap/sbx-tools
$ cargo binstall sbx-tools      # prebuilt binary
$ cargo install sbx-tools       # build from source
$ mise use -g --postinstall 'sbx-tools setup' 'github:ricardodantas/sbx-tools[version_prefix=cli-v]'
```

**The rest in one go:** `sbx-tools setup` does the steps below, plus
installing the sbx-tools agent skill, and is safe to re-run (mise already
ran it through `--postinstall`). Or do them by hand:

**2. Load the shell hook.** Add this to `~/.zshrc` or `~/.bashrc`, then open
a new terminal. It routes `sbx run omp`, `sbx run agy` and `sbx run claude` to sbx-tools; every
other `sbx` command passes through untouched.

```sh
eval "$(sbx-tools shell-init)"
```

**3. Allow the images.** `sbx` only pulls kits from sources you allow. The
setting replaces the whole list, so keep the defaults in it:

```console
$ sbx settings set kit.allowedSources '["docker.io/","dhi.io/","ghcr.io/ricardodantas/sbx-tools/"]'
```

## What you can do

| Command | What it does |
| --- | --- |
| `sbx run omp` | Oh My Pi, with the Antigravity CLI installed too |
| `sbx run agy` | Google's Antigravity CLI |
| `sbx run claude` | sbx's Claude Code, plus your remote MCP servers from `~/.claude.json` |
| `sbx run omp -- --model sonnet` | Anything after `--` goes to the agent |
| `sbx-tools setup` | One-time setup: shell hook, `kit.allowedSources` and the agent skill (safe to re-run) |
| `sbx-tools init` | Write an `sbxenv.yaml` for the project, by prompts or flags |
| `sbx-tools mcp` | Let an agent in one sandbox hand a task to another agent in its own sandbox |
| `sbx-tools op-mcp` | Let sandboxed agents find and store 1Password secrets through a service account, without ever seeing a value or the token ([guide](https://github.com/ricardodantas/sbx-tools/blob/main/docs/1password-mcp.md)) |

A Claude subscription works in omp through sbx's credential proxy, so the
token never enters the sandbox.

## Learn more

Templates, config sync, credentials and delegation are documented in the
repo: <https://github.com/ricardodantas/sbx-tools>.

Licensed under Apache-2.0.
