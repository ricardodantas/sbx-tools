---
title: Install
description: Install the CLI with the script, Homebrew, mise or Cargo.
---

You need the [`sbx` CLI](https://docs.docker.com/ai/sandboxes/) v0.56 or
later (the kits use the v3 kit format), on macOS with Apple silicon or Linux
with KVM. Check with:

```console
$ sbx version
```

Pick one route. Every route ends with `sbx-tools setup`; the install script
and mise run it for you.

| Route | Pick it when |
| --- | --- |
| [Install script](#install-script) | You want the shortest path. No package manager needed |
| [Homebrew](#homebrew) | You keep your command-line tools in Homebrew and update them with `brew upgrade` |
| [mise](#mise) | You manage tools with mise, and want the build attestation checked |
| [Cargo](#cargo) | You have a Rust toolchain, or want to build from source |
| [Prebuilt binaries](#prebuilt-binaries) | You want to download and check the file yourself |

## Install script

The recommended route:

```console
$ curl -fsSL https://raw.githubusercontent.com/ricardodantas/sbx-tools/main/install.sh | sh
```

The script downloads the binary for your machine into `~/.local/bin`, checks
its SHA-256 checksum, then runs `sbx-tools setup`. It prints the version
and folder it installs, one line per setup step (`shell:`, `sbx:`,
`skill:`), and ends with:

```console
Done. Open a new terminal, then from any project folder:
  sbx run claude    (or codex, omp, any sbx agent)
```

Options go after `sh -s --`:

| Option | Default | Use it when |
| --- | --- | --- |
| `--version X.Y.Z` | The newest CLI release | You need a known version, such as on several machines or in CI |
| `--dir DIR` | `~/.local/bin` | You keep binaries elsewhere. Setup adds `DIR` to `PATH` in your rc file if it isn't there. A relative `DIR` is taken from the current folder |
| `--no-modify-rc` | Off | You manage your shell rc yourself |
| `--no-sbx-settings` | Off | Someone else manages your `sbx` settings |
| `--no-skill` | Off | You don't want the agent skill, or have no Node.js |

The last three are passed to [`setup`](#what-setup-does). The script also
reads `SBX_TOOLS_VERSION` and `SBX_TOOLS_DIR` as defaults for `--version`
and `--dir`.

```console
$ curl -fsSL https://raw.githubusercontent.com/ricardodantas/sbx-tools/main/install.sh | sh -s -- --no-skill
$ curl -fsSL https://raw.githubusercontent.com/ricardodantas/sbx-tools/main/install.sh | sh -s -- --version 1.8.1 --dir "$HOME/bin"
```

To update, run the script again: it installs the newest release over the
old one.

## Homebrew

```console
$ brew install ricardodantas/tap/sbx-tools
$ sbx-tools setup
```

Homebrew formulas may not edit files in your home folder, so Homebrew
prints a reminder to run `setup` instead of running it. Update with
`brew upgrade sbx-tools`.

## mise

```console
$ mise use -g --postinstall 'sbx-tools setup' 'github:ricardodantas/sbx-tools[version_prefix=cli-v]'
```

mise installs from the GitHub release and runs `sbx-tools setup` after it.
`version_prefix` makes it read only the CLI's releases (`cli-v*`), not the
image releases in the same repo. mise checks the checksum and the build
attestation. Update with `mise up`; mise waits until a release is a day
old. To take one sooner, name its version and skip mise's version mirror,
which can lag a new release:

```console
$ MISE_USE_VERSIONS_HOST=0 mise install 'github:ricardodantas/sbx-tools[version_prefix=cli-v]@1.18.0'
```

## Cargo

```console
$ cargo binstall sbx-tools     # prebuilt binary, with cargo-binstall
$ cargo install --locked sbx-tools   # or build from source
$ sbx-tools setup
```

Use `cargo binstall` when you have
[cargo-binstall](https://github.com/cargo-bins/cargo-binstall): it
downloads the release binary instead of compiling. `cargo install`
compiles it, which takes a few minutes.

## Prebuilt binaries

Binaries are on the
[releases page](https://github.com/ricardodantas/sbx-tools/releases), with a
`SHA256SUMS.txt`. Each archive is named
`sbx-tools-<version>-<target>.tar.gz`, for the targets
`aarch64-apple-darwin`, `x86_64-apple-darwin`,
`aarch64-unknown-linux-musl` and `x86_64-unknown-linux-musl`. For example,
on a Mac with Apple silicon:

```console
$ curl -LO https://github.com/ricardodantas/sbx-tools/releases/download/cli-v1.8.1/sbx-tools-1.8.1-aarch64-apple-darwin.tar.gz
$ curl -LO https://github.com/ricardodantas/sbx-tools/releases/download/cli-v1.8.1/SHA256SUMS.txt
$ grep sbx-tools-1.8.1-aarch64-apple-darwin.tar.gz SHA256SUMS.txt | shasum -a 256 -c -
$ tar -xzf sbx-tools-1.8.1-aarch64-apple-darwin.tar.gz
$ mv sbx-tools ~/.local/bin/
$ sbx-tools setup
```

`shasum` should print `OK`. On Linux, `sha256sum -c -` does the same. The
archive also holds `LICENSE` and `README.md`.

## What setup does

`sbx-tools setup` runs four steps and is safe to run again; it keeps your
existing settings. Each step has a flag that skips it; the
[CLI reference](/docs/reference/cli/#sbx-tools-setup) has them all.

1. **Loads the shell hook.** It adds this line to your shell rc (`~/.zshrc`,
   or `~/.bashrc`; `~/.bash_profile` on macOS), so
   `sbx run AGENT` goes through sbx-tools for every agent but `shell`.
   Every other `sbx` command passes through unchanged. `--no-modify-rc` skips it.

   ```sh
   eval "$(sbx-tools shell-init)"
   ```

2. **Allows the images.** `sbx` installs remote kits from Docker Hub only by
   default. Setup adds `ghcr.io/ricardodantas/sbx-tools/` to
   `kit.allowedSources` and keeps your entries. An empty list (`[]`, no
   remote kits at all) is your choice, so setup leaves it alone and prints
   the command to allow the images. `--no-sbx-settings` skips it. By hand
   (the setting replaces the whole list, so keep the defaults):

   ```console
   $ sbx settings set kit.allowedSources '["docker.io/","dhi.io/","ghcr.io/ricardodantas/sbx-tools/"]'
   ```

3. **Keeps MCP registrations current.** After an upgrade, the delegation
   server that `sbx` starts by a full path to an old version, such as
   mise's folder for that version, is registered again to run the new
   one, with the same arguments. A registration of the 1Password server
   removed in 1.17.0 gets a line with the command that removes it. Nothing
   else is touched; sandboxes that had it loaded need `sbx mcp load NAME --sandbox
   SANDBOX` again. `--no-mcp-refresh` skips it. By hand:
   `sbx-tools mcp refresh`.

4. **Installs the agent skill** with the skills CLI, for the coding agents
   it finds on your machine. It needs `npx` (Node.js); without it, setup
   prints the command. Setup pins the skills CLI version, takes the skill
   from the release tag of your sbx-tools version, and runs `npx` from your
   home folder, so a project folder can't swap in its own `skills`.
   `--no-skill` skips it.

   ```console
   $ npx skills add ricardodantas/sbx-tools --skill sbx-tools -g
   ```

| Flag | Use it when |
| --- | --- |
| `--no-modify-rc` | You add the hook line to your dotfiles yourself |
| `--no-sbx-settings` | Your `sbx` settings are managed elsewhere, or you set the list by hand |
| `--no-mcp-refresh` | You manage your `sbx mcp` registrations yourself |
| `--no-skill` | You don't want the skill, or install skills another way |
| `--shell SHELL` | `$SHELL` isn't the shell you use; `zsh` or `bash` |
| `--path-dir DIR` | The binary is in a folder that isn't on `PATH` yet |

```console
$ sbx-tools setup --no-modify-rc --no-skill    # only the sbx steps
$ sbx-tools setup --shell bash                 # set up bash, whatever $SHELL says
```

Open a new terminal afterwards, so your shell loads the hook. In the
current one, load it with `eval "$(sbx-tools shell-init)"`, or call
`sbx-tools run claude` directly. To check that it loaded:

```console
$ type sbx
sbx is a shell function from $HOME/.zshrc
```

That's zsh, with your home folder in the path; bash prints
`sbx is a function` and its body.

:::tip[The agent skill]
The skill teaches a coding agent to use sbx-tools: setup, starting and
re-attaching to sandboxes, credentials, `sbxenv.yaml` and delegation. To
install it by hand, copy `skills/sbx-tools/` from the repo into your agent's
skills folder (for Claude Code, `~/.claude/skills/`).
:::
