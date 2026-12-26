---
title: Templates (omp, agy, claude-acp, codex-acp)
description: "The omp, agy, claude-acp and codex-acp templates and the kits: contents and differences."
---

sbx-tools ships two agents sbx doesn't have yet, Oh My Pi and Google
Antigravity, as templates: workload kits published to GHCR. Two more,
`claude-acp` and `codex-acp`, are Claude Code and Codex with their
[ACP](https://agentclientprotocol.com) adapters, which
[delegation](/docs/guides/delegation/) drives. For every other agent,
`sbx run AGENT` uses sbx's own; see
[Supported agents](/docs/reference/agents/).

`sbx run omp` and `sbx run agy` use the templates with your host config;
plain `sbx` can run them too, without it:

```console
$ sbx run omp                                      # with your host config (through sbx-tools)
$ sbx run agy
$ sbx run ghcr.io/ricardodantas/sbx-tools/omp:1           # plain sbx: works, but no host config
```

## Which one to use

- **`omp`** when you want Oh My Pi with your Claude subscription or
  Anthropic key (kept in `sbx`, outside the sandbox). `agy` is installed
  in it too.
- **`agy`** when you only want the Google Antigravity CLI, in a smaller
  image.
- **`claude-acp`** or **`codex-acp`** when delegation should drive Claude
  Code or Codex over ACP. Started by hand, each is the same chat as sbx's
  `claude` or `codex`, with the same config and sign-in.
- **Any other agent** (Claude Code, Codex, Copilot, ...): sbx's own, with
  your skills, subagents and MCP servers: `sbx run claude`,
  `sbx run codex`.

| Template | `omp` | `agy` |
| --- | --- | --- |
| Image | `ghcr.io/ricardodantas/sbx-tools/omp:1` | `ghcr.io/ricardodantas/sbx-tools/agy:1` |
| Agent | Oh My Pi (`omp`), with `agy` installed too | Google Antigravity CLI (`agy`) |
| Config synced | omp and agy | agy |
| Signs in with | The Claude subscription or API key stored in `sbx`, or `/login` in omp; agy's Google sign-in | agy's Google sign-in |
| Network policy | omp, Anthropic and Google hosts | Google hosts |

| Template | `claude-acp` | `codex-acp` |
| --- | --- | --- |
| Image | `ghcr.io/ricardodantas/sbx-tools/claude-acp:1` | `ghcr.io/ricardodantas/sbx-tools/codex-acp:1` |
| Agent | Claude Code with claude-agent-acp | Codex CLI with codex-acp |
| Config synced | Claude Code's, as for `sbx run claude` | Codex's, as for `sbx run codex` |
| Signs in with | The Claude subscription or API key stored in `sbx`, or `/login` | The ChatGPT sign-in or API key stored in `sbx` (`sbx secret set openai`) |
| Network policy | Anthropic hosts | OpenAI hosts |
| Kept current | One pull request per claude-agent-acp release, merged when CI passes | One per Codex release and one per codex-acp release |

All four are built on one shared base (`debian:trixie-slim`, pinned by digest,
with `bash`, `git`, `jq`, `curl` and `sudo`), with each agent downloaded and
checked against a pinned SHA-256 (codex-acp is compiled from a pinned
commit). Claude Code isn't in the
`omp` template: omp calls Anthropic's API itself, and leaving Claude Code out
keeps the image small. For Claude Code, use `sbx run claude`.

Arguments after `--` go to the agent, such as a model for this session:

```console
$ sbx run omp -- --model sonnet
```

## On every start

The templates' entrypoint, `sbx-launch`:

1. copies your staged host config into the sandbox
   ([Config sync](/docs/guides/config-sync/)); for claude-acp and
   codex-acp, `sbx-tools run` copies it in after the start instead, as for
   sbx's `claude` and `codex`;
2. adds sbx's MCP gateway to the agent's config, so servers you registered
   with `sbx mcp add` reach it;
3. restores sign-ins from the template's auth store;
4. runs the agent, saving sign-ins back every 30 seconds and on exit.

So you sign in once per template, not once per sandbox.

`omp` and `agy` inside the sandbox go through the same steps, so
`sbx exec` works like the entrypoint: a second session beside the first,
or a one-off task. The config copy runs once per sandbox start; a second
`omp` skips it and starts in under a second. How to use it:
[Running agents](/docs/guides/running-agents/#run-omp-or-agy-with-sbx-exec).

```console
$ sbx exec -it omp-myproject omp
$ sbx exec omp-myproject omp -p "fix the failing test"
$ sbx exec omp-myproject env SBX_LAUNCH_SYNC=always omp   # copy the config in again first
```

This needs a sandbox made from the omp or agy image 1.7.0 or later
(released after 1.6.0). A sandbox keeps the image it was made with; in an
older one, start the agent through the entrypoint script, or `sbx rm` the
sandbox and run it again with `--pull always`, so sbx fetches the current
image instead of reusing one it already has:

```console
$ sbx exec -it omp-myproject sbx-launch omp

$ sbx rm omp-myproject
$ sbx run omp --pull always
```

## The mise kit

`ghcr.io/ricardodantas/sbx-tools/mise:1` is a mixin: a file overlay built
`FROM scratch`, added to any sandbox with `--kit`. `sbx-tools run AGENT`
(and `sbx run AGENT` after setup) adds it for you.

| Option | Default | Use it when |
| --- | --- | --- |
| `--no-mise` (on `sbx-tools run`) | The kit is added | The project doesn't need a toolchain |
| `--kit ghcr.io/ricardodantas/sbx-tools/mise:1` (on plain `sbx`) | Not added | You start an agent with plain sbx (`command sbx run AGENT`) and want the toolchain |
| `--kit-arg mise.writeProjectConfig=false` | `true`: writes a `.mise.toml` into a project that has none | You don't want the kit to add a file to your project |

```console
$ sbx run omp --no-mise
$ command sbx run codex --kit ghcr.io/ricardodantas/sbx-tools/mise:1
$ sbx run claude --kit-arg mise.writeProjectConfig=false
```

Like every create flag, these only apply when the sandbox is created. See
[the mise kit](/docs/guides/mise-kit/).

## The Rex kit

`ghcr.io/ricardodantas/sbx-tools/rex:1` is a mixin too. It makes the sandbox a
host you can open in [Rex](https://www.superlogical.com/rex/docs), a
commercial terminal app that each new sandbox downloads for itself. Nothing
adds it by default. Read [what the sandbox can do to your
Mac](/docs/guides/rex-kit/#what-the-sandbox-can-do-to-your-mac) before you
connect.

| Option | Default | Use it when |
| --- | --- | --- |
| `--kit ghcr.io/ricardodantas/sbx-tools/rex:1` | Not added | You want to work in the sandbox from Rex |
| `--kit-arg rex.autostart=false` | `true`: the first terminal of each tab starts the agent | You want shells only |

```console
$ sbx run claude --kit ghcr.io/ricardodantas/sbx-tools/rex:1
```

It keeps the sandbox running until `sbx stop`. See
[the Rex kit](/docs/guides/rex-kit/).

## Versions

The `:1` tags follow each image's latest `1.x` release. Each release is also
tagged with its full version and minor (`omp:1.2.0`, `omp:1.2`) and as `latest`, and in git as
`<image>-v<version>`. See [How releases work](/docs/project/releases/).

Use a full version when you need a sandbox to stay on one release, such as
while you track down a change in behaviour. A new image only reaches a new
sandbox, so give it its own name:

```console
$ SBX_OMP_KIT=ghcr.io/ricardodantas/sbx-tools/omp:1.2.0 sbx-tools run omp --name omp-1-2
```

Build details (Dockerfile stages, descriptors, size budgets) are in the
repo's
[template docs](https://github.com/ricardodantas/sbx-tools/tree/main/docs/templates).
