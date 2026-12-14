<p align="center">
  <img src="docs/assets/logo.jpg" alt="sbx-tools: secure AI sandbox" width="320">
</p>

# sbx-tools

Run an AI coding agent in an isolated [Docker Sandboxes](https://docs.docker.com/ai/sandboxes/)
(`sbx`) microVM with the config you already set up on your machine. Install
it, then start the agent from any project folder:

```console
$ curl -fsSL https://raw.githubusercontent.com/ricardodantas/sbx-tools/main/install.sh | sh
$ sbx run omp
```

Your MCP servers, skills and settings come along. Host tokens and sign-ins
stay on the host unless you pass `--with-credentials`. A Claude subscription
works in `omp` through the credential proxy in `sbx`, so the token never
enters the sandbox. Install steps are [below](#install).

This repo has ready-made `sbx` kits and the `sbx-tools` CLI that starts them:

| Name | Type | What it does |
| --- | --- | --- |
| [`mise`](docs/kits/mise.md) | kit (mixin) | Adds [mise](https://mise.jdx.dev) and a small baked toolchain (node, pnpm, bun, python, uv, go, gh, ripgrep, fd, fzf, just) to any sandbox. Writes a `.mise.toml` into projects that have none, and installs what the project asks for. Extra tools install on first use into a cache shared across sandboxes. |
| [`omp`](docs/templates/omp.md) | template (workload) | Runs [Oh My Pi](https://github.com/can1357/oh-my-pi) as the agent, with `agy` installed too. Brings in your host omp and agy config (MCP servers, skills, agents, settings), and uses the Claude subscription or Anthropic key stored in `sbx`. |
| [`agy`](docs/templates/agy.md) | template (workload) | Runs the Google Antigravity CLI as the agent, with your host agy config brought in the same way. |
| `sbx-tools` | CLI | Starts the templates with your host config (`sbx run omp`), and writes `sbxenv.yaml` files for projects. |

Here a *template* is a **workload kit** (it decides which agent starts) and a
*kit* is a **mixin** (an overlay you add with `--kit`). Neither is
`sbx template`.

- **Small images.** Overlays built `FROM scratch`, single-binary agents, one
  shared base, size budgets enforced in CI. See [image size](docs/image-size.md).
- **Your config, safely.** Host config is copied from an allowlist into a
  private folder the sandbox mounts read-only. Tokens, sessions and agent
  databases stay on the host unless you pass `--with-credentials`. See
  [config sync](docs/config-sync.md).
- **Sign in once.** Sign-ins made inside a sandbox are kept by `sbx` and
  restored in the next sandbox of the same template.

## Install

You need the `sbx` CLI (v0.56 or later; the kits use the v3 kit format) on
macOS with Apple silicon or Linux with KVM.

### Automatic

```console
$ curl -fsSL https://raw.githubusercontent.com/ricardodantas/sbx-tools/main/install.sh | sh
```

[`install.sh`](install.sh) downloads the binary for your machine into
`~/.local/bin` and checks its SHA-256 checksum. Then it runs
[`sbx-tools setup`](#what-sbx-tools-setup-does): your shell (from `$SHELL`)
loads the `sbx run omp` hook, with `~/.local/bin` on `PATH` if it isn't
there, `sbx` is allowed to pull the images, and your coding agents get the
sbx-tools skill. Options go after `sh -s --`: `--version X.Y.Z`, `--dir DIR`,
`--no-modify-rc`, `--no-sbx-settings`, `--no-skill`.

### Homebrew, mise or Cargo

Install the binary, then run `sbx-tools setup` once. mise runs it for you
through `--postinstall`:

```console
# Homebrew (macOS, Linux)
$ brew install ricardodantas/tap/sbx-tools
$ sbx-tools setup

# mise, from the GitHub release; setup runs after the install
$ mise use -g \
    --postinstall 'if sbx-tools setup --help >/dev/null 2>&1; then sbx-tools setup; else echo "sbx-tools $MISE_TOOL_VERSION has no setup; upgrade it, then run sbx-tools setup"; fi' \
    'github:ricardodantas/sbx-tools[version_prefix=cli-v]'

# Cargo: a prebuilt binary with cargo-binstall, or build from source
$ cargo binstall sbx-tools     # or: cargo install sbx-tools
$ sbx-tools setup
```

With mise, `version_prefix` makes it read only the CLI's releases (`cli-v*`),
not the image releases in the same repo; it checks the checksum and the build
attestation. mise holds back releases younger than 24 hours by default
(`minimum_release_age`), and its version mirror can lag behind a new
release, so it may install an older version. The `if` skips setup with a
note when that version predates 1.3.0, which added `setup`. Binaries are also on the
[releases page](https://github.com/ricardodantas/sbx-tools/releases), with a
`SHA256SUMS.txt`. Homebrew can't run `setup` for you (formulas may not edit
files in your home folder), so it prints the reminder after the install.

### What `sbx-tools setup` does

It runs the three steps below and is safe to run again. To do them by hand
instead:

1. **Load the shell hook.** Add this to your shell rc (`~/.zshrc`, or
   `~/.bashrc`; `~/.bash_profile` on macOS). It makes `sbx run omp` and
   `sbx run agy` go through sbx-tools; every other `sbx` command passes
   through unchanged. `--no-modify-rc` skips this step.

   ```sh
   eval "$(sbx-tools shell-init)"
   ```

2. **Allow the images.** `sbx` installs remote kits from Docker Hub only by
   default. `setup` adds `ghcr.io/ricardodantas/sbx-tools/` to
   `kit.allowedSources` and keeps your entries. By hand (the setting
   replaces the whole list, so keep the defaults in it):

   ```console
   $ sbx settings set kit.allowedSources '["docker.io/","dhi.io/","ghcr.io/ricardodantas/sbx-tools/"]'
   ```

   `--no-sbx-settings` skips this step.

3. **Install the agent skill** ([below](#agent-skill)) with the skills CLI,
   for the coding agents it finds on your machine. It needs `npx` (Node.js);
   without it, setup prints the command. `--no-skill` skips this step.

   ```console
   $ npx skills add ricardodantas/sbx-tools --skill sbx-tools -g
   ```

## Use

From a project folder:

```console
# omp, with your host omp and agy config and the mise kit
$ sbx run omp

# agy, the same way
$ sbx run agy

# any agent, plus the mise toolchain
$ sbx run claude --kit ghcr.io/ricardodantas/sbx-tools/mise:1
```

`sbx run omp|agy` creates the sandbox `omp-<folder>` the first time and
re-attaches after that. Options: `--name NAME`, `--with-credentials` (also
hand over your host sign-ins), `--no-sync`, `--no-mise`, `--dry-run`. Other
flags go to `sbx create`, plain arguments are extra workspaces, and arguments
after `--` go to the agent:

```console
$ sbx run omp --cpus 4 ../shared-lib:ro -- --model sonnet
```

For a Claude subscription in omp, store it in `sbx` once (`sbx setup` or
`sbx secret set`), then approve the `anthropic` binding when the first
interactive `sbx run omp` asks. The approval lands in
`~/.config/sbx/credentials.yaml`; you can also write it there yourself:

```yaml
bindings:
  anthropic:
    oauth:
      domains: [api.anthropic.com, platform.claude.com]
```

Or sign in inside omp with `/login anthropic`.

### Project environments (`sbxenv.yaml`)

`sbx-tools init` writes an
[environment file](https://docs.docker.com/ai/sandboxes/configuration/environment-files/)
for the project. Run it with no flags to pick the agent and kits, or pass
them:

```console
$ sbx-tools init --agent omp --kit mise --yes
$ sbx env run
```

For `omp` and `agy`, the file copies your host config into `.sbx/host-config`
before each start (the folder ignores itself in git) and allows the remote
MCP servers in it. For a built-in agent (`claude`, `codex`, ...) it only adds
the kits.

### Hand tasks between sandboxes

`sbx-tools mcp` is an MCP server that runs on the host. Register it with
`sbx` once, and an agent in one sandbox can hand a task to omp or agy in
another sandbox and get the answer back:

```console
$ sbx mcp add sbx-tools --command sbx-tools --args mcp,--allow-root,$HOME/dev
$ sbx run omp --static-mcp sbx-tools      # or load it into a running sandbox:
$ sbx mcp load sbx-tools --sandbox omp-myproject
```

The agent gets four tools: `delegate` (agent, task, an optional model, and a
workspace inside an `--allow-root` folder or an empty scratch folder),
`delegation_result`,
`list_delegations` and `remove_delegation`. Each agent and workspace pair
gets its own sandbox (`dlg-<agent>-<folder>`), which has no MCP servers, so
it can't delegate further. The tools never run a host command and only
touch sandboxes the server started. Add `--rex` to watch each run in a Rex
pane. The delegated agent needs its own sign-in: approve the `anthropic`
binding once with `sbx run omp`, or sign in to agy once with `sbx run agy`.
When one model's quota runs out, pass another in `model` (for agy, a name
from `agy models`).

### Agent skill

[`skills/sbx-tools/SKILL.md`](skills/sbx-tools/SKILL.md) teaches a coding
agent to use sbx-tools: setup, starting and re-attaching to sandboxes,
credentials, `sbxenv.yaml` and delegation. `sbx-tools setup` installs it;
to install it on its own, use the [skills CLI](https://skills.sh):

```console
$ npx skills add ricardodantas/sbx-tools --skill sbx-tools -g
```

Or copy the folder into your agent's skills folder (for Claude Code,
`~/.claude/skills/`).

## Repo layout

```text
kits/mise/          the mise mixin kit
templates/omp/      the omp workload kit
templates/agy/      the agy workload kit
shared/             base Dockerfile, network allow lists and in-sandbox
                    scripts, copied into each template by scripts/sync-shared
cli/                the sbx-tools CLI (Rust)
install.sh          the curl installer (download, checksum, sbx-tools setup)
skills/sbx-tools/   agent skill for using sbx-tools
scripts/            test, image-size, sync-shared, brew-formula
tests/              shell test suites
docs/               the plan and design docs
```

`scripts/test` runs every check. It needs `shellcheck`, `actionlint`,
`cargo`, `jq` and a logged-in `sbx`; `--no-sbx` skips `sbx kit validate`.

## Docs

- [Plan](docs/plan.md): goals, decisions, phases and what each one found
- [Image size](docs/image-size.md): size rules and budgets
- [Config sync](docs/config-sync.md): how host agent config reaches the sandbox
- [mise kit](docs/kits/mise.md), [omp template](docs/templates/omp.md),
  [agy template](docs/templates/agy.md)
- [Releases and CI](docs/release-workflow.md): automatic image and CLI
  releases (GHCR, GitHub, Homebrew tap, crates.io) and CI
- [References](docs/references.md): the sbx docs and spec these rely on

## Releases

Releases are automatic; see [releases and CI](docs/release-workflow.md).

- **Images.** A push to `main` that changes a kit or template releases that
  image with the next minor version (`1.0.0`, `1.1.0`, ...) to
  `ghcr.io/ricardodantas/sbx-tools/<image>:<version>`, git tag `<image>-v<version>`.
- **CLI.** A push to `main` that changes `cli/` tests it, and releases the
  version in `cli/Cargo.toml` when it has no `cli-v<version>` tag yet: GitHub
  release with binaries, Homebrew tap and crates.io.
- **CI** runs on pull requests that change a kit or template.

## License

[Apache-2.0](LICENSE). The images also contain third-party software (Debian,
mise and its tools, omp, agy) under their own licenses.
