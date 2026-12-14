---
title: Install
description: Install the CLI with the script, Homebrew, mise or Cargo.
---

You need the [`sbx` CLI](https://docs.docker.com/ai/sandboxes/) v0.56 or
later (the kits use the v3 kit format), on macOS with Apple silicon or Linux
with KVM.

Pick one route. Every route ends with `sbx-tools setup`; the install script
and mise run it for you.

## Install script

The recommended route:

```console
$ curl -fsSL https://raw.githubusercontent.com/ricardodantas/sbx-tools/main/install.sh | sh
```

The script downloads the binary for your machine into `~/.local/bin`, checks
its SHA-256 checksum, then runs `sbx-tools setup`. Options go after
`sh -s --`:

| Option | Effect |
| --- | --- |
| `--version X.Y.Z` | Install that version instead of the latest |
| `--dir DIR` | Install the binary into `DIR` instead of `~/.local/bin` |
| `--no-modify-rc` | Leave your shell rc file alone |
| `--no-sbx-settings` | Leave `sbx`'s `kit.allowedSources` alone |
| `--no-skill` | Skip the agent skill |

```console
$ curl -fsSL https://raw.githubusercontent.com/ricardodantas/sbx-tools/main/install.sh | sh -s -- --no-skill
```

## Homebrew

```console
$ brew install ricardodantas/tap/sbx-tools
$ sbx-tools setup
```

Homebrew formulas may not edit files in your home folder, so Homebrew
prints a reminder to run `setup` instead of running it.

## mise

```console
$ mise use -g --postinstall 'sbx-tools setup' 'github:ricardodantas/sbx-tools[version_prefix=cli-v]'
```

mise installs from the GitHub release and runs `sbx-tools setup` after it.
`version_prefix` makes it read only the CLI's releases (`cli-v*`), not the
image releases in the same repo. mise checks the checksum and the build
attestation.

## Cargo

```console
$ cargo binstall sbx-tools     # prebuilt binary, with cargo-binstall
$ cargo install sbx-tools      # or build from source
$ sbx-tools setup
```

## Prebuilt binaries

Binaries are on the
[releases page](https://github.com/ricardodantas/sbx-tools/releases), with a
`SHA256SUMS.txt`. Put the binary on your `PATH` and run `sbx-tools setup`.

## What setup does

`sbx-tools setup` runs three steps and is safe to run again; it keeps your
existing settings.

1. **Loads the shell hook.** It adds this line to your shell rc (`~/.zshrc`,
   or `~/.bashrc`; `~/.bash_profile` on macOS), so `sbx run omp`,
   `sbx run agy` and `sbx run claude` go through sbx-tools. Every other
   `sbx` command passes through unchanged. `--no-modify-rc` skips it.

   ```sh
   eval "$(sbx-tools shell-init)"
   ```

2. **Allows the images.** `sbx` installs remote kits from Docker Hub only by
   default. Setup adds `ghcr.io/ricardodantas/sbx-tools/` to
   `kit.allowedSources` and keeps your entries. `--no-sbx-settings` skips
   it. By hand (the setting replaces the whole list, so keep the defaults):

   ```console
   $ sbx settings set kit.allowedSources '["docker.io/","dhi.io/","ghcr.io/ricardodantas/sbx-tools/"]'
   ```

3. **Installs the agent skill** with the skills CLI, for the coding agents
   it finds on your machine. It needs `npx` (Node.js); without it, setup
   prints the command. `--no-skill` skips it.

   ```console
   $ npx skills add ricardodantas/sbx-tools --skill sbx-tools -g
   ```

Open a new terminal afterwards, so your shell loads the hook. In the
current one, call `sbx-tools run omp` directly.

:::tip[The agent skill]
The skill teaches a coding agent to use sbx-tools: setup, starting and
re-attaching to sandboxes, credentials, `sbxenv.yaml` and delegation. To
install it by hand, copy `skills/sbx-tools/` from the repo into your agent's
skills folder (for Claude Code, `~/.claude/skills/`).
:::
