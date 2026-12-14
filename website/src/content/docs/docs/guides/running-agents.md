---
title: Running agents
description: Start claude, omp, agy or any sbx agent with your host config.
---

From a project folder:

```console
# omp, with your host omp and agy config and the mise kit
$ sbx run omp

# agy, the same way
$ sbx run agy

# the built-in Claude agent from sbx, plus your remote MCP servers
$ sbx run claude

# any other sbx agent, plus the mise kit and your 1Password token
$ sbx-tools run codex
```

`sbx run omp`, `sbx run agy` and `sbx run claude` go through
`sbx-tools run` (the shell hook from [setup](/docs/install/#what-setup-does)
routes them). They create the sandbox `<agent>-<folder>` the first time, for
example `omp-myproject`, and re-attach to it after that. All three add the
[mise kit](/docs/guides/mise-kit/) by default and copy in your host config.

`sbx-tools run` also starts every other agent sbx ships: `codex`, `copilot`,
`cursor`, `devin`, `docker-agent`, `droid`, `kiro`, `opencode` and `shell`.
Those get the mise kit and your
[1Password token](/docs/guides/1password/), but no host config, so
`--with-credentials` is refused for them. The hook leaves them alone:
`sbx run codex` stays plain `sbx`, so call `sbx-tools run codex`.

In a shell where the hook isn't loaded yet (right after install, or in a
script), call the command directly. It takes the same options:

```console
$ sbx-tools run omp
```

## Options

| Option | Use it when | Without it |
| --- | --- | --- |
| `--name NAME` | You want a second sandbox for the same folder, or a name of your own | The name is `<agent>-<folder>`, lowercased |
| `--with-credentials` (omp, agy, claude) | You trust this sandbox with your host sign-ins and don't want to sign in again | Sign in once inside the sandbox; host tokens stay on the host |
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

Use a new `--name` for this: a sandbox keeps config an earlier run copied
in, and `--no-sync` doesn't remove it. With `sbx run claude`, `--no-sync`
also skips adding your MCP servers.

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

:::caution
The sandbox saves sign-ins to the template's sign-in store, which every
sandbox of that template shares. Tokens copied in once stay there after
you stop passing the flag.
:::

## Claude and MCP servers

`sbx run claude` keeps sbx's built-in Claude agent and adds your user-level
MCP servers from `~/.claude.json`:

- **Remote servers come along.** Servers with a `url` are added to Claude in
  the sandbox, and their hosts are allowed in its network policy.
- **Local servers are skipped.** stdio servers run host commands, which
  don't exist in the Linux sandbox.
- **Tokens stay on the host.** A server's `headers` (such as an
  `Authorization` token) and any user name, password or query string in
  its URL are left out unless you pass `--with-credentials`. A server whose
  URL path looks like a token is left out entirely.
- **OAuth sign-in hosts need one approval.** A server that signs in with
  OAuth finds its sign-in host at run time, so sbx asks first: approve it
  with `sbx policy approval ls` on the host.

Your servers are merged in again before every attach, so a server you add
on the host shows up the next time you run `sbx run claude`. To pass a
server's `Authorization` header through as well:

```console
$ sbx run claude --with-credentials
```

:::note[A claude sandbox from before sbx-tools]
A sandbox made with plain `sbx run claude` has no staging mount, so it can't
pick up your servers. Remove it once, then start it again:

```console
$ sbx rm claude-myproject
$ sbx run claude
```
:::

## Sign in once

Sign-ins made inside a sandbox are kept by `sbx` in a store shared by every
sandbox of the same template, and kept after `sbx rm`. So you sign in once
per template, not once per project.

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

To reuse your host sign-ins instead, pass `--with-credentials`. Use it only
for sandboxes you trust with those tokens; see
[Config sync and secrets](/docs/guides/config-sync/#credentials).

## Allow a blocked host

Each template allows a fixed list of hosts. When the agent reports a
blocked request, allow the host for that sandbox only:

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
| `SBX_CLAUDE_KIT` | The agent used for `sbx run claude` (default `claude`) |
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
