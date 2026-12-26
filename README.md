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

- **Any sbx agent, your setup.** Claude Code, Codex, Copilot and every
  other agent sbx ships start with your skills, subagents and MCP servers
  from your host, with secrets left behind.
- **Your tools are there.** A mise kit gives any agent a ready toolchain
  that follows each project's `.mise.toml`.
- **Two more agents.** Oh My Pi and Google Antigravity, which sbx doesn't
  ship yet, as templates.
- **Agents work together.** An agent in one sandbox can hand a task to
  another agent in its own sandbox and get the answer back.
- **API keys the agent never sees.** With sbx's custom secrets, CLIs such
  as `hcloud` use your keys while the sandbox only holds a placeholder.
- **Projects remember their setup.** `sbx-tools init` writes an
  `sbxenv.yaml` with the agent and kits for the project.

More agents and kits are on the way. After a one-line install, it's the
`sbx` you know:

```console
$ cd my-project
$ sbx run claude     # Claude Code, with your skills, subagents and MCP servers
$ sbx run codex      # any sbx agent the same way: codex, cursor, opencode, ...
$ sbx run omp        # Oh My Pi, with your skills, agents and settings
$ sbx run agy        # Google Antigravity, signed in once for every project
$ sbx-tools init     # keep the project's sandbox setup in sbxenv.yaml
```

## Why sbx-tools

- **One command to install.** The install script downloads the binary,
  checks it and configures your shell and `sbx` for you. Homebrew, mise and
  Cargo work too.
- **`sbx run <agent>` from any folder.** The first run creates a sandbox for
  the project; every run after that re-attaches to it. Every agent but
  `shell` gets your host config; every other sbx command is unchanged.
- **Your config and MCP servers come with you.** Each agent's own skills,
  subagents and MCP servers are copied from your host into the sandbox (omp
  and agy bring their settings too), and the remote MCP hosts are allowed
  in its network policy.
- **Secrets stay on the host.** Tokens, sign-ins, sessions and agent
  databases never enter the sandbox unless you pass `--with-credentials`.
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
   $ sbx run claude     # or codex, copilot, omp, any sbx agent
   ```

That's it. Run the same command tomorrow and you're back in the same
sandbox. Other ways to install are [below](#install).

## What's included

| Name | Type | What it does |
| --- | --- | --- |
| [`mise`](docs/kits/mise.md) | kit (mixin) | Adds [mise](https://mise.jdx.dev) and a small baked toolchain (node, pnpm, bun, python, uv, go, gh, ripgrep, fd, fzf, just) to any sandbox. Writes a `.mise.toml` into projects that have none, and installs what the project asks for. Extra tools install on first use into a cache shared across sandboxes. |
| [`rex`](docs/kits/rex.md) | kit (mixin) | Makes a sandbox a host you can open in [Rex](https://www.superlogical.com/rex/docs), a commercial terminal app, with the agent in each new tab. Opt-in: read [what the sandbox can do to your Mac](https://sbxtools.dev/docs/guides/rex-kit/#what-the-sandbox-can-do-to-your-mac) first. |
| [`omp`](docs/templates/omp.md) | template (workload) | Runs [Oh My Pi](https://github.com/can1357/oh-my-pi) as the agent, with `agy` installed too. Brings in your host omp and agy config (MCP servers, skills, agents, settings), and uses the Claude subscription or Anthropic key stored in `sbx`. |
| [`agy`](docs/templates/agy.md) | template (workload) | Runs the Google Antigravity CLI as the agent, with your host agy config brought in the same way. |
| [`claude-acp`](docs/templates/claude-acp.md), [`codex-acp`](docs/templates/codex-acp.md) | templates (workload) | Claude Code and Codex with their ACP adapters, which delegation drives; kept on every upstream release by a watcher workflow. |
| `sbx-tools` | CLI | Starts any sbx agent, and this project's templates, with your host config ([supported agents](#supported-agents)), sets up your shell and `sbx` in one step, writes `sbxenv.yaml` files, and runs a host-side MCP server that lets agents hand tasks to each other. On a Mac with Apple silicon, also opens [macOS VMs](#macos-vms-sbx-run-macos) with Xcode for Apple-platform work. |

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
   `~/.bashrc`; `~/.bash_profile` on macOS). It makes `sbx run AGENT`
   go through sbx-tools for every agent but `shell`; every other `sbx`
   command passes through unchanged. `--no-modify-rc` skips this step.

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

3. **Keep MCP registrations current.** After an upgrade, the delegation
   server that `sbx` starts by a full path to an old version, such as
   mise's folder for that version, is registered again to run the new one,
   with the same arguments, and a sandbox's own delegation registration
   whose sandbox is gone is removed; nothing else is touched. `--no-mcp-refresh`
   skips this step. By
   hand: `sbx-tools mcp refresh` (`--dry-run` to preview).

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
# sbx's own agents, with your skills, subagents and MCP servers for each
$ sbx run claude
$ sbx run codex

# the omp and agy templates, with your host omp and agy config
$ sbx run omp
```

`sbx run AGENT` (through the shell hook) and `sbx-tools run AGENT` create
the sandbox `<agent>-<folder>` (for example `claude-myproject`) the first
time and re-attach after that. Every run copies your host config in
again: skills, subagents and MCP servers by default (`--sync` picks
others), and every agent gets the mise kit.
`sbx run shell` stays plain sbx, and `command sbx run AGENT` is sbx's own
command for any agent.

### Supported agents

- **sbx's own agents:** `claude`, `codex`, `copilot`, `cursor`, `devin`,
  `docker-agent`, `droid`, `kiro`, `opencode`, and `shell` (no agent, so
  nothing to bring).
- **Templates from this repo:** `omp` (Oh My Pi, with agy installed too),
  `agy` (Google Antigravity), and `claude-acp` and `codex-acp` (Claude Code
  and Codex with their ACP adapters, for delegation).

Where each one keeps its skills, subagents, MCP servers and rules, and
which take `--with-credentials`:
[supported agents](https://sbxtools.dev/docs/reference/agents/).

| Option | Effect |
| --- | --- |
| `--name NAME` | Use this sandbox name instead of `<agent>-<folder>` |
| `--with-credentials` | Also hand over your host sign-ins (claude, claude-acp, omp and agy) |
| `--sync LIST` | Copy only these parts: `skills`, `agents`, `mcp`, `rules` (default `skills,agents,mcp`, or `SBX_TOOLS_SYNC`) |
| `--no-sync` | Don't copy your host config |
| `--no-mise` | Leave out the mise kit |
| `--dry-run` | Print the `sbx` commands instead of running them, and how much config was staged |

Other flags go to `sbx create`, plain arguments are folders to mount
(`PATH[:TARGET][:ro]`; the first is the workspace, `.` when you give none),
and arguments after `--` go to the agent:

```console
$ sbx run omp --cpus 4 . ../shared-lib:ro -- --model sonnet
```

### MCP servers

Each agent gets the MCP servers from its own host config (`~/.claude.json`
for Claude Code, `~/.codex/config.toml` for Codex, and so on), merged into
its MCP file in the sandbox before every attach. sbx's own entries, such
as its `mcp-gateway`, stay.

- **Remote servers come along.** Servers with a `url` are added, and their
  hosts are allowed in the sandbox's network policy.
- **Local servers that run `npx`, `uvx`, `bunx`, `node`, `python3`, `uv` or
  `bun` come along**, since the mise kit has them. Other local servers run
  host programs the Linux sandbox doesn't have: they stay on the host, and
  sbx-tools prints the `sbx mcp add` command that serves one to the
  sandbox through sbx's MCP gateway instead.
- **Tokens stay on the host.** Literal `headers` and `env` values (such as
  an `Authorization` token) and any user name, password or query string in
  its URL are left out unless you pass `--with-credentials`; a value that
  only names a variable (`${GITHUB_TOKEN}`) stays. A server whose
  URL path looks like a token is left out entirely.
- **OAuth sign-in hosts need one approval.** A server that signs in with
  OAuth finds its sign-in host at run time, so sbx asks first: approve it
  with `sbx policy approval ls` on the host.

A sandbox made with plain `sbx run AGENT`, or by sbx-tools 1.18 or 1.19
for an agent other than claude, omp and agy, has no staging mount and
can't pick this up. Remove it once, then start it again:

```console
$ sbx rm codex-myproject
$ sbx run codex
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

### Run omp or agy with `sbx exec`

Open another session in a running sandbox, or run one task headless. The
name is `<agent>-<folder>` (`sbx ls` lists them):

```console
$ sbx exec -it omp-myproject omp                         # another session (-it for the TUI)
$ sbx exec omp-myproject omp -p "fix the failing test"   # one task
$ sbx exec omp-myproject env SBX_LAUNCH_SYNC=always omp  # copy your config in again first
```

`omp` and `agy` get the same config, MCP servers and sign-ins as with
`sbx run`; the config is copied in once per sandbox start. This needs a
sandbox made from the omp or agy image 1.7.0 or later. In an older one,
run `sbx exec -it NAME sbx-launch omp`, or `sbx rm` it and
`sbx run omp --pull always`. More in
[Running agents](https://sbxtools.dev/docs/guides/running-agents/#run-omp-or-agy-with-sbx-exec).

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
MCP servers in it. For sbx's own agents (`claude`, `codex`, ...) it only
adds the kits: their config is copied in after the sandbox starts and
before the agent attaches, and `sbx env run` has no host step there. Use
`sbx run AGENT` for them when you want your config.

### Hand tasks between sandboxes

An agent in a sandbox can hand a task to another coding agent in a sandbox
of its own and get the answer back. Nothing to set up: every sandbox
`sbx-tools run` (and so `sbx run AGENT`) makes can do it. Ask "ask codex
to review the changes here" or "get a second opinion from claude"; the
other agent works in the same project folder.

```console
$ sbx run claude # then: ask codex to review the changes here
```

`sbx-tools run` registers the delegation server, `sbx-tools mcp`, for each
sandbox it makes (`sbx-tools-<sandbox>`, loaded with `--static-mcp`), and
`sbx-tools setup` removes the registration once the sandbox is gone. Turn
it off with `--no-delegate` or `SBX_TOOLS_DELEGATE=0`. For a sandbox made
with plain sbx, or to give delegated agents more folders, register one
shared server yourself:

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
  omp asking. sbx adds the gateway to the MCP file of claude, codex,
  copilot, devin, kiro and opencode (see Docker's
  [MCP gateway docs](https://docs.docker.com/ai/sandboxes/mcp-gateway/));
  tested end to end with claude asking; the others not tested as the
  asking agent yet. cursor, docker-agent
  and droid get none: load the server and check that the agent lists
  `delegate` among its tools.

The agent gets these tools (`answer_delegation` only on a sandbox's own
server, the one `sbx-tools run` registers):

| Tool | What it does |
| --- | --- |
| `delegate` | Start a task: agent, task, an optional `model`, and a workspace (by default the caller's project folder; `scratch` for an empty one). Waits up to 30 seconds for the answer. With `sandbox`, run it in one of your sandboxes allowed with `--allow-sandbox`; with `follow_up`, continue a finished run in the same agent session |
| `delegation_result` | Wait for the agent's final answer; while it is still working, return its latest output |
| `list_delegations` | List the delegated sandboxes for folders this server allows, with their agent and workspace, and your allowed sandboxes |
| `remove_delegation` | Remove a delegated sandbox this server created for a folder it allows; never one of yours |
| `answer_delegation` | Answer a question another agent typed into this chat |

**Follow it in a chat.** With `sbx run codex` open in a second terminal on
the same project, "ask codex to ..." in claude shows up in that codex chat
as a new message; codex answers there with `answer_delegation` and claude
gets the answer. `sbx-tools run` runs `sbx run` on a pseudo-terminal it
owns, so this works in any terminal on macOS and Linux, for omp, agy,
claude, codex and copilot. It types only while you and the agent are
quiet, only printable text, one question at a time; `--no-chat` (or
`SBX_TOOLS_CHAT=0`) turns it off, and `--ask NAME` lets an agent ask a chat
on another project. `--live` (claude, codex, opencode) hands the question
to the agent's own way in (`claude --resume`, `codex queue`,
`opencode run --session`) instead of typing it. With no chat open,
the task runs in a sandbox of its own, as below.

omp, agy, claude, codex and copilot run over
[ACP](https://agentclientprotocol.com) (claude and codex in this project's
`claude-acp` and `codex-acp` sandboxes): the server opens a session in the
sandbox, sends the task as a prompt, and returns the agent's last message;
the run's log is a readable transcript, and a `follow_up` continues the
session. The agent gets no access to your files through the server. The
other agents run their headless command.

By default, `delegate` creates a sandbox of its own for each agent and
workspace pair (`dlg-<agent>-<folder>`), even when you name a sandbox in
your prompt. It has no MCP servers, so it can't delegate further. A sandbox
is only reused for the folder it was made for. The tools never run a host
command and only touch sandboxes for folders the server allows. The host
runs at most 4 delegated tasks at once and keeps at most 12 delegated
sandboxes. To watch a run, follow its log:
`tail -f ~/.cache/sbx-tools/delegations/dlg-omp-myproject.log`.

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
MCP servers, the task can reach them, including `sbx-tools` itself (a
loop). The shared server can't tell which sandbox calls it, so don't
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
path into an old version's folder (mise keeps one per version) is
registered again by `sbx-tools setup`, which the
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

### API keys for agents

Store each API key on the host as an sbx **custom secret**. The sandbox
gets a placeholder in the variable you name; sbx's proxy puts the real key
into the request headers sent to that host, so the agent can use the key
but never read it. With `--ref`, your own `op` on the host reads the value
from 1Password.

```console
$ sbx secret set-custom --host api.hetzner.cloud --env HCLOUD_TOKEN --ref 'op://Agents/Hetzner/credential'
$ sbx policy allow network 'api.hetzner.cloud:443'
$ sbx-tools run claude
```

Create the secret before the sandbox (the variable is set when a sandbox
is created) and allow the host in sbx's network policy. Only keys sent in
HTTP headers work this way: database passwords, SSH keys and files stay
on the host. sbx-tools no longer passes a 1Password token into sandboxes
(1.17.0 to 1.20.0 did); `--no-op-token` is still accepted and ignored. The
[secrets guide](docs/secrets.md) covers the details, how to check it
works, and why `op` no longer runs in the sandbox.

### Open a sandbox in Rex

[Rex](https://www.superlogical.com/rex/docs) is a commercial terminal app by
Superlogical. The `rex` kit makes a sandbox a host in it: a new tab starts the
agent in your project, a split gives you a shell, and the sandbox keeps running
until `sbx stop`.

Before you connect: code in `claude` and `codex` sandboxes can list the keys in
your Mac's SSH agent, with or without the kit
(`sbx settings set ssh.agentForwardingEnabled false` blocks new connections to
it), and Remote Control in Rex should stay off. The
[guide](https://sbxtools.dev/docs/guides/rex-kit/) says why, and what wasn't
tested.

```console
$ sbx setup ssh      # once
$ sbx run claude --kit ghcr.io/ricardodantas/sbx-tools/rex:1
```

Then add `ssh://claude-my-project.sbx` as a remote host in Rex (`sbx ls` shows
the name). Come back with `sbx run claude`, without `--kit`. To remove the
sandbox, `sbx stop` it before `sbx rm`: the kit keeps it running. The kit is
adapted from [`dirien/rex-sandbox-kit`](https://github.com/dirien/rex-sandbox-kit)
(MIT).

### macOS VMs (`sbx run macos`)

sbx sandboxes are Linux. For Xcode work, on a Mac with Apple silicon,
`sbx run macos` opens a shell in a macOS VM run by
[Tart](https://tart.run): your project mounted at its host path, your host
config for every agent, and agents and `asc` that install themselves the
first time you type their names.

```console
$ cd ~/dev/my-app
$ sbx run macos
admin@sbx-macos-my-app my-app % claude
$ sbx-tools macos ls
$ sbx-tools macos rm sbx-macos-my-app
```

It needs Tart and Softnet (setuid root) installed, and about 78 GB of disk
for the Xcode image, pulled once; each project's VM is a copy-on-write
clone of a base VM. macOS allows two macOS VMs at once. The VM reaches
only the hosts in its network policy, through a proxy on your Mac
(`sbx-tools macos policy allow HOST` adds one). An App Store Connect key
stays on your Mac too: `sbx-tools macos secret set-asc` says where to read
it, and the proxy signs the VM's App Store Connect tokens with it.
`sbx-tools macos gui NAME` shows a VM's screen, for an Apple ID sign-in
in Xcode; `--with-signing P12` puts a signing identity in its keychain.
Details, and what differs from
a sandbox: [macOS VMs](https://sbxtools.dev/docs/guides/macos-vms/); the
design: [docs/macos-vm-plan.md](docs/macos-vm-plan.md).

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
kits/rex/           the rex mixin kit
templates/omp/      the omp workload kit
templates/agy/      the agy workload kit
shared/             base Dockerfile, network allow lists and in-sandbox
                    scripts, copied into each template by scripts/sync-shared
cli/                the sbx-tools CLI (Rust)
macos/              macOS VM provisioning and agent list, embedded in the CLI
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
- [mise kit](docs/kits/mise.md), [rex kit](docs/kits/rex.md),
  [omp template](docs/templates/omp.md), [agy template](docs/templates/agy.md)
- [Releases and CI](docs/release-workflow.md): automatic image and CLI
  releases (GHCR, GitHub, Homebrew tap, crates.io) and CI
- [API keys for agents](docs/secrets.md): sbx custom secrets
- [macOS VMs](docs/macos-vm-plan.md): `sbx run macos` with Tart, its
  probes, decisions and phases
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
