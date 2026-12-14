<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/logo-lockup-dark.svg">
    <img src="docs/assets/logo-lockup-light.svg" alt="sbx-tools" width="420">
  </picture>
</p>

# sbx-tools

<p align="center">
  <b>A toolkit for running AI coding agents in Docker Sandboxes, with the setup you already have.</b>
</p>

<p align="center">
  <a href="https://sbxtools.dev">sbxtools.dev</a>
</p>

<p align="center">
  <a href="https://crates.io/crates/sbx-tools"><img src="https://img.shields.io/crates/v/sbx-tools.svg" alt="crates.io"></a>
  <a href="https://github.com/ricardodantas/sbx-tools/releases"><img src="https://img.shields.io/github/v/release/ricardodantas/sbx-tools?filter=cli-v*&label=release" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue.svg" alt="License: Apache-2.0"></a>
</p>

[Docker Sandboxes](https://docs.docker.com/ai/sandboxes/) (`sbx`) runs
coding agents in isolated microVMs. sbx-tools fills the gaps around it, so a
sandboxed agent works like the one on your machine:

- **Your config comes along.** MCP servers, skills, agents and settings from
  your host, with secrets left behind.
- **Your tools are there.** A mise kit gives any agent a ready toolchain
  that follows each project's `.mise.toml`.
- **More agents.** Templates for agents sbx doesn't ship yet (Oh My Pi,
  Google Antigravity), plus sbx's own Claude Code with your MCP servers.
- **Agents work together.** An agent in one sandbox can hand a task to
  another agent in its own sandbox and get the answer back.
- **1Password without revealing secrets.** Agents find secrets by name
  and store new ones through a service account; no secret value and no
  token ever reaches them.
- **Projects remember their setup.** `sbx-tools init` writes an
  `sbxenv.yaml` with the agent and kits for the project.

More agents and kits are on the way. After a one-line install, it's the
`sbx` you know:

```console
$ cd my-project
$ sbx run claude     # Claude Code, with your MCP servers
$ sbx run omp        # Oh My Pi, with your skills, agents and settings
$ sbx run agy        # Google Antigravity, signed in once for every project
$ sbx run codex --kit ghcr.io/ricardodantas/sbx-tools/mise:1   # any sbx agent, plus a ready toolchain
$ sbx-tools init     # keep the project's sandbox setup in sbxenv.yaml
```

## Why sbx-tools

- **One command to install.** The install script downloads the binary,
  checks it and configures your shell and `sbx` for you. Homebrew, mise and
  Cargo work too.
- **`sbx run <agent>` from any folder.** The first run creates a sandbox for
  the project; every run after that re-attaches to it. `claude`, `omp` and
  `agy` get your host config; every other sbx command is unchanged.
- **Your config and MCP servers come with you.** MCP servers, skills, agents
  and settings are copied from your host into the sandbox, and the remote MCP
  hosts are allowed in its network policy.
- **Secrets stay on the host.** Tokens, sign-ins, sessions and agent
  databases never enter the sandbox unless you pass `--with-credentials`. A
  Claude subscription works in omp through the `sbx` credential proxy, so the
  token stays outside.
- **Safe to re-run.** `sbx-tools setup` and `sbx run` can be run any number
  of times; they keep your existing settings and reuse existing sandboxes.

## Quick start

You need the [`sbx` CLI](https://docs.docker.com/ai/sandboxes/) (v0.56 or
later) on macOS with Apple silicon or Linux with KVM.

1. Install sbx-tools:

   ```console
   $ curl -fsSL https://raw.githubusercontent.com/ricardodantas/sbx-tools/main/install.sh | sh
   ```

2. Open a new terminal, so your shell loads the `sbx run` hook.

3. Start an agent from a project folder:

   ```console
   $ cd my-project
   $ sbx run claude     # or omp, agy
   ```

That's it. Run the same command tomorrow and you're back in the same
sandbox. Other ways to install are [below](#install).

## What's included

| Name | Type | What it does |
| --- | --- | --- |
| [`mise`](docs/kits/mise.md) | kit (mixin) | Adds [mise](https://mise.jdx.dev) and a small baked toolchain (node, pnpm, bun, python, uv, go, gh, ripgrep, fd, fzf, just) to any sandbox. Writes a `.mise.toml` into projects that have none, and installs what the project asks for. Extra tools install on first use into a cache shared across sandboxes. |
| [`omp`](docs/templates/omp.md) | template (workload) | Runs [Oh My Pi](https://github.com/can1357/oh-my-pi) as the agent, with `agy` installed too. Brings in your host omp and agy config (MCP servers, skills, agents, settings), and uses the Claude subscription or Anthropic key stored in `sbx`. |
| [`agy`](docs/templates/agy.md) | template (workload) | Runs the Google Antigravity CLI as the agent, with your host agy config brought in the same way. |
| `sbx-tools` | CLI | Starts `claude`, `omp` and `agy` with your host config, sets up your shell and `sbx` in one step, writes `sbxenv.yaml` files, and runs two host-side MCP servers: one lets agents hand tasks to each other, one gives them 1Password through a service account. |

Here a *template* is a **workload kit** (it decides which agent starts) and a
*kit* is a **mixin** (an overlay you add with `--kit`). Neither is
`sbx template`.

How it stays small and safe:

- **Small images.** Overlays built `FROM scratch`, single-binary agents, one
  shared base, size budgets enforced in CI. See [image size](docs/image-size.md).
- **Your config, safely.** Host config is copied from an allowlist into a
  private folder the sandbox mounts read-only. Tokens, sessions and agent
  databases stay on the host unless you pass `--with-credentials`. See
  [config sync](docs/config-sync.md).
- **Sign in once.** Sign-ins made inside a sandbox are kept by `sbx` and
  restored in the next sandbox of the same template.

## Install

Requirements: the `sbx` CLI v0.56 or later (the kits use the v3 kit format),
on macOS with Apple silicon or Linux with KVM.

Pick one of the routes below. Every route ends with
[`sbx-tools setup`](#what-sbx-tools-setup-does); the install script and mise
run it for you.

### Install script (recommended)

```console
$ curl -fsSL https://raw.githubusercontent.com/ricardodantas/sbx-tools/main/install.sh | sh
```

[`install.sh`](install.sh) downloads the binary for your machine into
`~/.local/bin`, checks its SHA-256 checksum, then runs `sbx-tools setup`.
Your shell (from `$SHELL`) loads the `sbx run` hook, with `~/.local/bin` on
`PATH` if it isn't there, `sbx` is allowed to pull the images, and your
coding agents get the sbx-tools skill.

Options go after `sh -s --`:

| Option | Effect |
| --- | --- |
| `--version X.Y.Z` | Install that version instead of the latest |
| `--dir DIR` | Install the binary into `DIR` instead of `~/.local/bin`; a relative `DIR` is taken from the current folder |
| `--no-modify-rc` | Leave your shell rc file alone |
| `--no-sbx-settings` | Leave `sbx`'s `kit.allowedSources` alone |
| `--no-skill` | Skip the agent skill |

```console
$ curl -fsSL https://raw.githubusercontent.com/ricardodantas/sbx-tools/main/install.sh | sh -s -- --no-skill
$ curl -fsSL https://raw.githubusercontent.com/ricardodantas/sbx-tools/main/install.sh | sh -s -- --version 1.8.1 --dir "$HOME/bin"
```

### Homebrew

```console
$ brew install ricardodantas/tap/sbx-tools
$ sbx-tools setup
```

Homebrew can't run `setup` for you (formulas may not edit files in your home
folder), so it prints a reminder after the install.

### mise

```console
$ mise use -g --postinstall 'sbx-tools setup' 'github:ricardodantas/sbx-tools[version_prefix=cli-v]'
```

mise installs from the GitHub release and runs `sbx-tools setup` after the
install. `version_prefix` makes it read only the CLI's releases (`cli-v*`),
not the image releases in the same repo; mise checks the checksum and the
build attestation.

### Cargo

```console
$ cargo binstall sbx-tools     # prebuilt binary, with cargo-binstall
$ cargo install --locked sbx-tools   # or build from source
$ sbx-tools setup
```

### Prebuilt binaries

Binaries are also on the
[releases page](https://github.com/ricardodantas/sbx-tools/releases), with a
`SHA256SUMS.txt`. Put the binary on your `PATH` and run `sbx-tools setup`.

### What `sbx-tools setup` does

It runs the four steps below and is safe to run again. To do them by hand
instead:

1. **Load the shell hook.** Add this to your shell rc (`~/.zshrc`, or
   `~/.bashrc`; `~/.bash_profile` on macOS). It makes `sbx run omp`,
   `sbx run agy` and `sbx run claude` go through sbx-tools; every other
   `sbx` command passes through unchanged. `--no-modify-rc` skips this step.

   ```sh
   eval "$(sbx-tools shell-init)"
   ```

2. **Allow the images.** `sbx` installs remote kits from Docker Hub only by
   default. `setup` adds `ghcr.io/ricardodantas/sbx-tools/` to
   `kit.allowedSources` and keeps your entries. An empty list (`[]`, no
   remote kits at all) is left alone with a note. `--no-sbx-settings` skips
   this step. By hand (the setting replaces the whole list, so keep the
   defaults in it):

   ```console
   $ sbx settings set kit.allowedSources '["docker.io/","dhi.io/","ghcr.io/ricardodantas/sbx-tools/"]'
   ```

3. **Keep MCP registrations current.** After an upgrade, an sbx-tools MCP
   server (delegation or 1Password) that `sbx` starts by a full path to an
   old version, such as mise's folder for that version, is registered again
   to run the new one, with the same arguments; nothing else is touched.
   `--no-mcp-refresh` skips this step. By hand: `sbx-tools mcp refresh`
   (`--dry-run` to preview).

4. **Install the agent skill** ([below](#agent-skill)) with the skills CLI,
   for the coding agents it finds on your machine. It needs `npx` (Node.js);
   without it, setup prints the command. Setup pins the skills CLI version,
   takes the skill from the release tag of your sbx-tools version, and runs
   `npx` from your home folder, so a project folder can't swap in its own
   `skills`. `--no-skill` skips this step.

   ```console
   $ npx skills add ricardodantas/sbx-tools --skill sbx-tools -g
   ```

## Usage

### Start an agent

From a project folder:

```console
# omp, with your host omp and agy config and the mise kit
$ sbx run omp

# agy, the same way
$ sbx run agy

# sbx's built-in Claude agent, plus your remote MCP servers
$ sbx run claude

# any other agent, plus the mise toolchain
$ sbx run codex --kit ghcr.io/ricardodantas/sbx-tools/mise:1
```

`sbx run omp|agy|claude` creates the sandbox `<agent>-<folder>` (for example
`omp-myproject`) the first time and re-attaches after that.

| Option | Effect |
| --- | --- |
| `--name NAME` | Use this sandbox name instead of `<agent>-<folder>` |
| `--with-credentials` | Also hand over your host sign-ins |
| `--no-sync` | Don't copy your host config |
| `--no-mise` | Leave out the mise kit |
| `--dry-run` | Print the `sbx` commands instead of running them |

Other flags go to `sbx create`, plain arguments are folders to mount
(`PATH[:TARGET][:ro]`; the first is the workspace, `.` when you give none),
and arguments after `--` go to the agent:

```console
$ sbx run omp --cpus 4 . ../shared-lib:ro -- --model sonnet
```

### Claude Code with your MCP servers

`sbx run claude` keeps sbx's built-in Claude agent and adds your user-level
MCP servers from `~/.claude.json`:

- **Remote servers come along.** Servers with a `url` are added to Claude in
  the sandbox, and their hosts are allowed in the sandbox's network policy.
- **Local servers are skipped.** stdio servers run host commands, which don't
  exist in the Linux sandbox.
- **Tokens stay on the host.** A server's `headers` (such as an
  `Authorization` token) and any user name, password or query string in
  its URL are left out unless you pass `--with-credentials`. A server whose
  URL path looks like a token is left out entirely.
- **OAuth sign-in hosts need one approval.** A server that signs in with
  OAuth finds its sign-in host at run time, so sbx asks first: approve it
  with `sbx policy approval ls` on the host.

A claude sandbox made earlier with plain `sbx run claude` can't pick this
up. Remove it once, then start it again:

```console
$ sbx rm claude-myproject
$ sbx run claude
```

### Use a Claude subscription in omp

Store the subscription in `sbx` once (`sbx setup` or `sbx secret set`), then
approve the `anthropic` binding when the first interactive `sbx run omp`
asks. The approval lands in `~/.config/sbx/credentials.yaml`; you can also
write it there yourself:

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
MCP servers in it. For built-in agents (`claude`, `codex`, ...) it
only adds the kits.

### Hand tasks between sandboxes

`sbx-tools mcp` is an MCP server that runs on the host. Register it with
`sbx` once, and an agent in one sandbox can hand a task to another coding
agent in another sandbox and get the answer back:

```console
$ sbx mcp add sbx-tools --command sbx-tools --args mcp,--allow-root,$HOME/dev
$ sbx run omp --static-mcp sbx-tools      # or load it into a running sandbox:
$ sbx mcp load sbx-tools --sandbox omp-myproject
```

Which agents:

- **Doing the task:** `omp`, `agy`, or any agent sbx runs: `claude`,
  `codex`, `copilot`, `cursor`, `devin`, `docker-agent`, `droid`, `kiro`,
  `opencode`. Each runs headless with tool use approved (the sandbox is the
  boundary). `delegate` refuses `shell`, which has no agent. Tested end to
  end: omp, agy, claude and copilot answered. codex runs with its sbx
  sign-in and takes `model`, but a full answer is unconfirmed (the test
  account hit its Codex usage limit). For the others the command was
  checked in a sandbox, without a sign-in.
- **Asking:** any agent in an sbx sandbox that loads MCP servers from sbx's
  MCP gateway. omp and agy do (the templates add it); tested end to end with
  omp asking. Docker's [MCP gateway docs](https://docs.docker.com/ai/sandboxes/mcp-gateway/)
  say claude, codex, devin, kiro and opencode load it too; not tested with
  sbx-tools yet. For other sbx agents, load the server and check that the
  agent lists `delegate` among its tools.

The agent gets four tools:

| Tool | What it does |
| --- | --- |
| `delegate` | Start a task: agent, task, an optional `model`, and a workspace inside an `--allow-root` folder or an empty scratch folder. With `sandbox`, run it in one of your sandboxes allowed with `--allow-sandbox` |
| `delegation_result` | Wait for the agent's final answer; while it is still working, return its latest output |
| `list_delegations` | List the delegated sandboxes for folders this server allows, with their agent and workspace, and your allowed sandboxes |
| `remove_delegation` | Remove a delegated sandbox this server created for a folder it allows; never one of yours |

By default, `delegate` creates a sandbox of its own for each agent and
workspace pair (`dlg-<agent>-<folder>`), even when you name a sandbox in
your prompt. It has no MCP servers, so it can't delegate further. A sandbox
is only reused for the folder it was made for. The tools never run a host
command and only touch sandboxes for folders the server allows. One server
runs at most 4 tasks at once and keeps at most 12 sandboxes. Add `--rex` to
watch each run in a Rex pane: a tab named for the sandbox in a Rex session
of its own, `sbx-tools`, opened without taking focus. That works with Rex
for Mac. On Linux, Rex is only a server, so the pane shows only in a Rex app
on another computer connected to it. If no pane opens (`rex` missing or
failing), the run's log says why in a `rex:` line and the run goes on as
usual.

**Use a sandbox you already have.** Register the server with
`--allow-sandbox NAME` (repeatable), then ask, for example, "ask omp-sbx to
review the changes in this repository":

```console
$ sbx mcp add sbx-tools --command sbx-tools --args mcp,--allow-root,$HOME/dev,--allow-sandbox,omp-sbx
```

Name a sandbox when you create it, with `sbx run copilot --name reviewer`
(without `--name` it's `<agent>-<folder>`); to rename one, `sbx rm` it and
create it again. Names starting with `dlg-` can't be allowed.

The task runs with that sandbox's agent (from `sbx ls`), workspace, config,
sign-ins and MCP servers; `sbx exec` starts it if it is stopped. The
server never creates, stops or removes it. Because the sandbox keeps its
MCP servers, the task can reach them, including 1Password or `sbx-tools`
itself (a loop). The server can't tell which sandbox calls it, so don't
allow the sandbox you delegate from.

**Check the registration.** `sbx mcp ls` lists `sbx-tools` as `ready`, and
`sbx mcp inspect sbx-tools` shows its command and arguments. In the sandbox,
`/mcp` in Claude (or "list your MCP tools") should show `delegate`,
`delegation_result`, `list_delegations` and `remove_delegation`; if not, run
`sbx mcp load sbx-tools --sandbox NAME`, or create the sandbox with
`--static-mcp sbx-tools`.

**After upgrading sbx-tools**, nothing to redo by hand. Registered as
`--command sbx-tools`, sbx looks the name up on its own `PATH` each time it
starts the server, so it finds the new binary (the `Resolved:` path in
`sbx mcp inspect` is only what it meant at `add`). A registration by a full
path into an old version's folder (mise keeps one per version), such as the
one `op-mcp add` made, is registered again by `sbx-tools setup`, which the
installers run after an upgrade; `sbx-tools mcp refresh` does it by hand.
Sandboxes that have the server running keep the old version, and refuse a
server registered again, until you run
`sbx mcp load sbx-tools --sandbox NAME` (restarting the sandbox isn't
enough).

The delegated agent needs its own sign-in, set up once on the host:

| Agent | Sign in once |
| --- | --- |
| omp | Approve the `anthropic` binding with `sbx run omp` |
| agy | Sign in to Google with `sbx run agy` |
| claude | `/login` in `sbx run claude`, or `sbx secret set anthropic` (API key) |
| codex | `sbx secret set openai --oauth`, or `sbx secret set openai` (API key) |
| copilot | `sbx secret set github --command 'gh auth token'` |
| cursor, droid | `sbx secret set cursor` / `sbx secret set droid`, or sign in with `sbx run <agent>` |
| devin | Sign in with `sbx run devin` |
| docker-agent, opencode | An API key per model provider, such as `sbx secret set anthropic` |
| kiro | Per delegated sandbox: `sbx exec -it dlg-kiro-<folder> kiro-cli login --use-device-flow` |

A failed run returns the agent's error and the line for that agent. When
one model's quota runs out, pass another in `model` (for agy, a name from
`agy models`; for opencode and docker-agent, `provider/model`). Details:
[Delegation](https://sbxtools.dev/docs/guides/delegation/).

### 1Password for agents

`sbx-tools op-mcp` is an MCP server that runs on the host (macOS or Linux), signed in to
1Password as a **service account** you create for agents. Agents in
sandboxes find secrets and 1Password Environments by name and get `op://`
references, which they write into the project's config for `op run` or
`op inject` to resolve outside the sandbox. **No tool returns a secret
value**, and errors are scrubbed of them. Agents can create and update
items, vaults and Environments wherever the service account can write,
including random values they never see; for a read-only server, give the
service account read-only access in 1Password. The token never enters a sandbox, `op` never uses your own
sessions, nothing can be deleted, and every call goes to an audit log
without values.

```console
$ sbx-tools op-mcp add --token-ref "op://Private/sbx agents service account/credential" --vault Agents
$ sbx run claude --static-mcp 1password
```

`add` checks the token and vaults, then registers the server with sbx. The
server takes the service account token from one of three places:

- **A 1Password item** (recommended): `--token-ref "op://..."`, read with
  your own `op` when sbx starts the server, as above.
- **A file** only you can read (mode 0600): `--token-file
  ~/.config/sbx-tools/op-token`, for when the unlock prompt per sandbox is
  too often.
- **`OP_SERVICE_ACCOUNT_TOKEN`**, when you pass neither flag (`sbx-tools
  op-mcp add --vault Agents`). `add` checks it from your shell and registers
  no token flag; the server then reads it from the sbx daemon's environment,
  not your shell's, so the daemon must have been started with it set.

In the sandbox, ask in plain words: "find the Stripe test key in 1Password and
put its reference in `.env.op`", then run `op run --env-file .env.op -- npm
test` on the host.

A sandbox created without `--static-mcp` can add any registered server on
its own, this one included, so read
[who can use it](docs/1password-mcp.md#4-who-can-use-it) first. The
[1Password guide](docs/1password-mcp.md) covers the service account,
each token option, when to use each flag, writes, Environments (which need the 1Password CLI beta), prompts to try,
examples and troubleshooting.

## Agent skill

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

User docs: https://sbxtools.dev/docs/ (install, guides, CLI and MCP
reference). The files below are the design and contributor docs.

- [Plan](docs/plan.md): goals, decisions, phases and what each one found
- [Image size](docs/image-size.md): size rules and budgets
- [Config sync](docs/config-sync.md): how host agent config reaches the sandbox
- [mise kit](docs/kits/mise.md), [omp template](docs/templates/omp.md),
  [agy template](docs/templates/agy.md)
- [Releases and CI](docs/release-workflow.md): automatic image and CLI
  releases (GHCR, GitHub, Homebrew tap, crates.io) and CI
- [1Password for sandboxed agents](docs/1password-mcp.md) (`sbx-tools
  op-mcp`) and its [design and test results](docs/1password-mcp-plan.md)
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
