<p align="center">
  <img src="https://raw.githubusercontent.com/ricardodantas/sbx-tools/main/docs/assets/logo.jpg" alt="sbx-tools: secure AI sandbox" width="260">
</p>

<p align="center">
  <b>Run AI coding agents in a sandbox, with the setup you already have.</b>
</p>

<p align="center">
  <a href="https://crates.io/crates/sbx-tools"><img src="https://img.shields.io/crates/v/sbx-tools.svg" alt="crates.io"></a>
  <a href="https://github.com/ricardodantas/sbx-tools/releases"><img src="https://img.shields.io/github/v/release/ricardodantas/sbx-tools?filter=cli-v*&label=release" alt="Latest release"></a>
  <a href="https://github.com/ricardodantas/sbx-tools/blob/main/LICENSE"><img src="https://img.shields.io/crates/l/sbx-tools.svg" alt="License: Apache-2.0"></a>
</p>

```console
$ cd my-project
$ sbx run omp
```

That's the whole workflow. `sbx run omp` starts [Oh My Pi](https://github.com/can1357/oh-my-pi)
in an isolated [Docker Sandboxes](https://docs.docker.com/ai/sandboxes/) microVM
with your project mounted and your MCP servers, skills and settings copied in.
Your tokens stay on your machine. Run it again and you're back in the same
sandbox.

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
   your `~/.zshrc` or `~/.bashrc` (`~/.bash_profile` on macOS), once, and
   adds the sbx-tools images to `sbx`'s `kit.allowedSources`, keeping
   what's already there.

Open a new terminal and run `sbx run omp`. To leave your rc file or `sbx`
settings alone, pass `sh -s -- --no-modify-rc` or `--no-sbx-settings`.

### Manual

**1. Install the binary**, whichever way you like:

```console
$ brew install ricardodantas/tap/sbx-tools
$ cargo binstall sbx-tools      # prebuilt binary
$ cargo install sbx-tools       # build from source
$ mise use -g --postinstall 'sbx-tools setup' 'github:ricardodantas/sbx-tools[version_prefix=cli-v]'
```

**2 and 3 in one go:** `sbx-tools setup` does both steps below and is safe
to re-run (mise already ran it through `--postinstall`). Or do them by hand:

**2. Load the shell hook.** Add this to `~/.zshrc` or `~/.bashrc`, then open
a new terminal. It routes `sbx run omp` and `sbx run agy` to sbx-tools; every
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
| `sbx run omp -- --model sonnet` | Anything after `--` goes to the agent |
| `sbx-tools setup` | One-time setup: shell hook and `kit.allowedSources` (safe to re-run) |
| `sbx-tools init` | Write an `sbxenv.yaml` for the project, by prompts or flags |
| `sbx-tools mcp` | Let an agent in one sandbox hand a task to another agent in its own sandbox |

A Claude subscription works in omp through sbx's credential proxy, so the
token never enters the sandbox.

## Learn more

Templates, config sync, credentials and delegation are documented in the
repo: <https://github.com/ricardodantas/sbx-tools>.

Licensed under Apache-2.0.
