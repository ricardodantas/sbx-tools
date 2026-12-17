---
title: Running agents
description: Start any sbx agent, or the omp and agy templates, with your host config.
---

From a project folder:

```console
# sbx's own agents, with your skills, subagents and MCP servers for each
$ sbx run claude
$ sbx run codex

# the omp and agy templates, with your host omp and agy config
$ sbx run omp
$ sbx run agy
```

`sbx run AGENT` goes through `sbx-tools run` for every agent but `shell`
(the shell hook from [setup](/docs/install/#what-setup-does) routes it):
`omp`, `agy`, `claude`, `codex`, `copilot`, `cursor`, `devin`,
`docker-agent`, `droid`, `kiro` and `opencode`. It creates the sandbox
`<agent>-<folder>` the first time, for example `claude-myproject`, and
re-attaches to it after that. Every agent gets the
[mise kit](/docs/guides/mise-kit/) by default, and its own host
config: [Supported agents](/docs/reference/agents/) lists what each one
brings. `shell` has no config to bring, so `sbx run shell` stays plain
`sbx`; `sbx-tools run shell` adds the kit. API keys reach any agent as
[sbx custom secrets](/docs/guides/secrets/).

In a shell where the hook isn't loaded yet (right after install, or in a
script), call the command directly. It takes the same options:

```console
$ sbx-tools run omp
```

## Options

| Option | Use it when | Without it |
| --- | --- | --- |
| `--name NAME` | You want a second sandbox for the same folder, or a name of your own | The name is `<agent>-<folder>`, lowercased |
| `--with-credentials` (claude, claude-acp, omp, agy) | You trust this sandbox with your host sign-ins and don't want to sign in again | Sign in once inside the sandbox; host tokens stay on the host |
| `--sync LIST` | You want only some of your config (`skills`, `agents`, `mcp`, `rules`), or your rules file too | Skills, subagents and MCP servers are copied in on every run (`SBX_TOOLS_SYNC` changes the default) |
| `--no-sync` | You want the agent's own defaults, not your host config | Your allowlisted host config is copied in on every run |
| `--no-mise` | You bring your own toolchain, or want the smallest sandbox | The mise kit is added when the sandbox is created |
| `--dry-run` | You want to see the `sbx` commands before anything runs | The commands run |

The rest of the command line splits three ways:

- **Other flags** (`--cpus`, `--memory`, `-e`, `--kit`, `--kit-arg`,
  `--static-mcp` and the rest of `sbx create --help`) go to `sbx create`.
- **Plain arguments** are folders to mount, `PATH[:TARGET][:ro]`. The first
  one is the workspace, `.` when you give none.
- **Arguments after `--`** go to the agent.

```console
$ sbx run omp --cpus 4 . ../shared-lib:ro -- --model sonnet
```

Kits, create flags and folders only take effect when the sandbox is
created. Your host config is copied in again on every run, and agent
arguments apply to every run.

## Examples

### Come back to a sandbox later

Run the same command from the same folder. The sandbox keeps its files,
installed tools and sign-ins between runs.

```console
$ sbx run omp
$ sbx ls          # every sandbox, with its status
```

### Work on another folder without changing directory

The first plain argument is the workspace, and it names the sandbox.

```console
$ sbx run omp ~/dev/other-project     # sandbox omp-other-project
```

### Open a second folder in the same sandbox

List the workspace first, then the extra folders. Each one is mounted at
the same path as on the host, unless you give a `TARGET`. Add `:ro` when
the agent should only read it.

```console
$ sbx run omp . ../shared-lib:ro
$ sbx run omp . ../shared-lib:/work/shared-lib:ro
```

:::caution[Keep the `.`]
`sbx run omp ../shared-lib` makes `../shared-lib` the workspace and names
the sandbox `omp-shared-lib`; your project isn't mounted at all. Pass `.`
first whenever you add folders.
:::

### Keep two sandboxes for one project

Use `--name` to start a separate sandbox, for example to review a branch
while another agent keeps working. Pass the same `--name` to re-attach.

```console
$ sbx run omp --name omp-myproject-review
```

Without `--name`, every `sbx run omp` in this folder goes to
`omp-myproject`.

### Pass options to the agent

Everything after `--` reaches the agent on this run only, so you can
change it each time.

```console
$ sbx run omp -- --model sonnet
```

### Give the sandbox more CPU, memory or environment

These are `sbx create` flags, so they apply when the sandbox is created.
`sbx create --help` lists them all.

```console
$ sbx run omp --cpus 4 --memory 8g
$ sbx run omp -e NODE_ENV=development
```

For an existing sandbox, remove it first (next example).

### Change create-time options on an existing sandbox

sbx-tools warns when it ignores `--no-mise`, `sbx create` flags or extra
folders because the sandbox already exists. Remove the sandbox and run
again. Your project files are on the host and stay; sign-ins and
on-demand tools are kept in stores shared across sandboxes.

```console
$ sbx rm omp-myproject
$ sbx run omp --cpus 4
```

A sandbox is only reused from its own folder. If another folder with the
same name already has one (`sandbox omp-app already exists for another
folder`), pass `--name` for a second sandbox or `sbx rm` the old one.

### Start without your host config

`--no-sync` copies nothing from the host, so the agent starts with its own
defaults. Use it to rule out your config when the agent misbehaves.

```console
$ sbx run omp --name omp-clean --no-sync
```

For omp and agy, a later run with `--no-sync` removes what earlier runs
copied in. sbx's own agents keep it until a run with sync on, so use a new
`--name` for a clean one. `--no-sync` also skips adding your MCP servers.

### Bring only part of your config

`--sync` takes a comma list of `skills`, `agents` (subagents), `mcp` and
`rules`. Without it, a run brings `skills,agents,mcp`; set
`SBX_TOOLS_SYNC` to change that default.

```console
$ sbx run codex --sync skills,mcp       # no subagents
$ sbx run claude --sync skills,agents,mcp,rules   # your CLAUDE.md too
```

`rules` is off by default: host rules files often name tools and paths
that only exist on the host.

### Agents that need one more step

- **cursor** loads a new MCP server only once you approve it. sbx-tools
  prints a note when it adds one: run `cursor-agent mcp enable NAME` in
  the sandbox, or start it with `--approve-mcps`.
- **opencode** keeps its config in a background service once that runs.
  After a run that changed your MCP servers, restart it so it picks them
  up: `sbx exec NAME opencode service restart`. For a few seconds after
  the service starts, `opencode mcp list` can say "No MCP servers
  configured" while it connects them; ask again.

### Leave out the mise kit

```console
$ sbx run omp --no-mise
```

Use it when the project brings its own toolchain kit, or the agent needs
no tools beyond the template's. The sandbox still has `git`, `curl` and
`jq`, but no `node`, `python` or `go`.

### See what would run

`--dry-run` prints the `sbx` commands instead of running them:

```console
$ sbx run omp --dry-run
+ 'sbx' 'create' '--name' 'omp-myproject' '--kit' 'ghcr.io/ricardodantas/sbx-tools/mise:1' 'ghcr.io/ricardodantas/sbx-tools/omp:1' '.' '~/.cache/sbx-tools/omp-myproject/config:/run/host-config:ro' '~/.cache/sbx-tools/omp-myproject/auth:/run/host-auth:ro'
+ 'sbx' 'run' '--name' 'omp-myproject'
```

Your home folder shows in full. It prints the `create` line even when the
sandbox exists, and it still copies your host config into the staging
folder, so you can look there too.

### Use your host sign-ins

```console
$ sbx run agy --with-credentials
```

Use it when you'd rather not sign in again and you trust the sandbox with
those tokens. It works on an existing sandbox too, since sign-ins are
copied on every run. What it copies is in
[Config sync and secrets](/docs/guides/config-sync/#credentials).

It works for claude, claude-acp, omp and agy; other agents refuse it.

:::caution
omp and agy save sign-ins to the template's sign-in store, which every
sandbox of that template shares. Tokens copied in once stay there after
you stop passing the flag.
:::

## Run omp or agy with `sbx exec`

`sbx run` attaches you to the agent's session. To open another session
in the same sandbox, or to run one task and get the answer back, use
`sbx exec` with the sandbox's name: `<agent>-<folder>`, as `sbx run`
made it (`sbx ls` lists them).

```console
$ sbx exec -it omp-myproject omp                         # another omp session
$ sbx exec omp-myproject omp -p "fix the failing test"   # one task, headless
$ sbx exec -it agy-myproject agy                         # the same for agy
```

- **`-it` for the TUI.** An interactive session needs a terminal; a
  headless `-p` call doesn't. Add `-i` to pipe input in:
  `cat notes.md | sbx exec -i omp-myproject omp -p "summarize"`.
- **Same setup as `sbx run`.** `omp` and `agy` started this way get your
  synced config, MCP servers (and sbx's MCP gateway) and sign-ins, omp
  its Claude access too, and they work beside a session that is already
  open.
  `sbx exec` starts the sandbox first if it is stopped.
- **Config is copied in once per sandbox start.** A second `omp` skips the
  copy and starts in under a second. To copy in what a later `sbx run`
  staged, force it:
  `sbx exec omp-myproject env SBX_LAUNCH_SYNC=always omp`.
- **Other commands are plain.** `sbx exec -it omp-myproject bash` opens a
  shell; `omp` typed in it gets the same setup.

This needs a sandbox made from the omp or agy image 1.7.0 or later, and a
sandbox keeps the image it was made with. To check one, run
`sbx exec omp-myproject readlink /usr/local/bin/omp`: it prints
`sbx-agent` on 1.7.0 or later, and nothing on older images. In an older
sandbox, start the agent through the template's launcher, or remove the
sandbox and make it again. sbx reuses a kit image it already has unless
you pass `--pull always`:

```console
$ sbx exec -it omp-myproject sbx-launch omp

$ sbx rm omp-myproject
$ sbx run omp --pull always
```

How it works: [the omp template doc](https://github.com/ricardodantas/sbx-tools/blob/main/docs/templates/omp.md#sbx-exec)
in the repo.

## MCP servers

Every agent gets the MCP servers from its own host config
(`~/.claude.json` for Claude Code, `~/.codex/config.toml` for Codex; the
[supported agents](/docs/reference/agents/) page lists each file). Before
every attach, sbx-tools merges them into the agent's MCP file in the
sandbox: the servers the last run added are replaced, and sbx's own
entries, such as `mcp-gateway`, stay.

- **Remote servers come along.** Servers with a `url` are added, and their
  hosts are allowed in the sandbox's network policy.
- **Local servers that run `npx`, `uvx`, `bunx`, `node`, `python3`, `uv` or
  `bun` come along**, since the [mise kit](/docs/guides/mise-kit/) has
  them. Other local servers run host programs the Linux sandbox doesn't
  have: they stay on the host, and sbx-tools prints the `sbx mcp add`
  command that serves one to the sandbox through sbx's MCP gateway
  instead.
- **Tokens stay on the host.** Literal `headers` and `env` values (such as
  an `Authorization` token) and any user name, password or query string in
  its URL are left out unless you pass `--with-credentials`; a value that
  only names a variable (`${GITHUB_TOKEN}`) stays. A server whose
  URL path looks like a token is left out entirely.
- **OAuth sign-in hosts need one approval.** A server that signs in with
  OAuth finds its sign-in host at run time, so sbx asks first: approve it
  with `sbx policy approval ls` on the host.

A server you add on the host shows up the next time you run the agent. For
claude, claude-acp, omp and agy, `--with-credentials` passes a server's
`Authorization` header through as well:

```console
$ sbx run claude --with-credentials
```

:::note[A sandbox from before sbx-tools]
A sandbox made with plain `sbx run AGENT`, or by sbx-tools 1.18 or 1.19
for an agent other than claude, omp and agy, has no staging mount, so it
can't pick up your config. sbx-tools says so in one line. Remove it once,
then start it again:

```console
$ sbx rm codex-myproject
$ sbx run codex
```
:::

## Sign in once

Sign-ins are kept outside the sandbox, so you sign in once per agent,
not once per project. For omp and agy, sign-ins made inside a sandbox go
to a store every sandbox of that template shares, kept after `sbx rm`.

- **omp with a Claude subscription.** Store it in `sbx` once (`sbx setup` or
  `sbx secret set`), then approve the `anthropic` binding when the first
  interactive `sbx run omp` asks. The token stays outside the sandbox; sbx's
  proxy puts it into requests. You can also write the approval yourself in
  `~/.config/sbx/credentials.yaml`:

  ```yaml
  bindings:
    anthropic:
      oauth:
        domains: [api.anthropic.com, platform.claude.com]
  ```

  Or sign in inside omp with `/login anthropic`.
- **omp with other providers.** Sign in inside omp with `/login`.
- **agy.** Run `agy` once in the sandbox and finish the Google sign-in.
- **sbx's own agents.** Store the agent's key or sign-in in `sbx` once
  (`sbx secret set openai --oauth` for codex, for example), or sign in
  inside the sandbox; sbx's credential proxy serves it to every sandbox of
  that agent. [Delegation](/docs/guides/delegation/#agents-that-do-the-task)
  has the line for each agent.

To reuse your host sign-ins in omp, agy or claude instead, pass
`--with-credentials`. Use it only for sandboxes you trust with those
tokens; see
[Config sync and secrets](/docs/guides/config-sync/#credentials).

## Allow a blocked host

Each sandbox allows a fixed list of hosts: sbx's list for the agent, the
mise kit's, and the hosts of your remote MCP servers. When the agent
reports a blocked request, allow the host for that sandbox only:

```console
$ sbx policy allow network api.example.com --sandbox omp-myproject
```

Leave out `--sandbox` to allow it for every sandbox.

## Environment overrides

These variables change what `sbx-tools run` starts. Without them it uses
the published images at major version 1 and the `sbx` on your `PATH`.

| Variable | Replaces |
| --- | --- |
| `SBX_OMP_KIT` | The omp template reference |
| `SBX_AGY_KIT` | The agy template reference |
| `SBX_MISE_KIT` | The mise kit reference |
| `SBX_<AGENT>_KIT` | The kit used for one of sbx's agents, such as `SBX_CLAUDE_KIT` or `SBX_DOCKER_AGENT_KIT` (default: the agent's name, sbx's own) |
| `SBX_BIN` | The `sbx` binary |

**Pin an exact image version**, for example while a newer release is
being checked. The variable only matters when the sandbox is created:

```console
$ SBX_MISE_KIT=ghcr.io/ricardodantas/sbx-tools/mise:1.3.0 sbx run omp --name omp-pinned
```

**Try a local template build** from a checkout of the sbx-tools repo:

```console
$ SBX_OMP_KIT=./templates/omp sbx run omp --name omp-local
```

**Use another sbx build**:

```console
$ SBX_BIN=/path/to/sbx sbx run omp
```
