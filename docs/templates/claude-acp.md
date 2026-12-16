# Template: `claude-acp`

A workload kit that runs Claude Code with the
[claude-agent-acp](https://github.com/agentclientprotocol/claude-agent-acp)
adapter beside it, so the delegation server can drive Claude over ACP, the
Agent Client Protocol ([delegation plan](../delegation-plan.md), DL19).
Started by hand it is a normal Claude Code chat, with your host Claude
config brought in by [config sync](../config-sync.md) as for sbx's own
`claude`.

```console
$ sbx run claude-acp                          # after sbx-tools setup
$ sbx-tools run claude-acp ~/dev/my-app
$ sbx run ghcr.io/ricardodantas/sbx-tools/claude-acp:1   # plain sbx: no host config
```

Pick it over sbx's `claude` when delegation should talk to Claude over ACP
(streamed progress, sessions it can resume, a model set per task). For a
plain Claude chat, sbx's `claude` is the same agent.

## Files

```text
templates/claude-acp/
  claude-acp.yaml          descriptor: kind workload, the adapter pin in its args
  claude-acp.dockerfile    shared base + the adapter archive
  bin/                     sbx-launch, sbx-agent, sbx-config-sync (copies of shared/bin/)
  etc/sbx/auth-files       .claude/.credentials.json: a sign-in made in the sandbox
```

`scripts/sync-shared` fills `bin/` and the marked blocks, as for
[`omp`](omp.md#files).

## Image

The release archive `claude-agent-acp-linux-<x64|arm64>.tar.gz` holds two
Bun single-file builds: the adapter and the Claude Code CLI it runs. Both
go to `/usr/local/libexec/sbx-tools/`, in one folder so the adapter finds
its `claude`, not stripped ([image-size.md](../image-size.md) rule 8). One
copy of Claude Code. `/usr/local/bin/claude` and `claude-agent-acp` link to
`sbx-agent`, so `sbx exec NAME claude-agent-acp` runs through `sbx-launch`
like the entrypoint ([`sbx exec`](omp.md#sbx-exec)).

Upstream publishes no checksum file, so the descriptor pins the archive's
`sha256` for each architecture (from the release API's `digest`), next to
the version:

| Arg | Pin (December 2026) |
| --- | --- |
| `adapter_version` | 0.118.1 |
| `adapter_sha256_amd64`, `adapter_sha256_arm64` | the two archive digests |
| `agent_sdk_version` | 0.3.347, the Claude Agent SDK that release bundles (an image label only) |

The [acp-watch](../release-workflow.md#acp-watchyml) workflow bumps all four
in one PR per upstream release. The image's labels carry the adapter and
Agent SDK versions; the release notes add Claude Code's
(`claude --version`: 2.1.347 with adapter 0.118.1). `DISABLE_AUTOUPDATER=1`
and `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`: the version is the
image's. 225 / 225 MB compressed, budget 270 MB.

## Anthropic access

The same as sbx's `claude`. The `anthropic` `credential@1` keeps your
subscription (or API key) on the host; the proxy swaps the real token in.
`sbx-launch`, when `claude` is installed:

- with a subscription bound (or found by the probe omp uses) and no
  sign-in of the sandbox's own, writes `~/.claude/.credentials.json` with
  the proxy's sentinel tokens (`sk-ant-oat01-proxy-managed`); an API key
  binding comes in as `ANTHROPIC_API_KEY=proxy-managed` from `agent.env`;
- marks onboarding done and `/` and the start folder trusted in
  `~/.claude.json`, and writes a `settings.json` with
  `bypassPermissions` when there is none (the sandbox is the boundary);
- adds sbx's MCP gateway as `sbx-gateway` to `~/.claude.json`.

A sign-in made with `/login` in the sandbox is kept in the auth store, as
for omp; files holding the proxy's sentinels are never saved there.

## Config

`sbx-tools run claude-acp` treats it as sbx's `claude`
(`agents::AGENTS` row `claude-acp`): your skills, subagents and MCP servers
for Claude are copied in with `sbx exec` after the start, and MCP servers
merged into `~/.claude.json` on the host side, keeping `sbx-gateway`. The
sandbox is made with `--skills off` when skills sync.
`--with-credentials` works as for `claude`.

## Network

`shared/policy/anthropic.txt`: `api.anthropic.com`, `platform.claude.com`,
`console.anthropic.com`, `claude.ai`, `mcp-proxy.anthropic.com`.

## Checked

Delegation plan Phase 3: built for both platforms; `claude --version` and
`claude-agent-acp --version` print offline on both (also the CI smoke
test); `sbx exec -i NAME claude-agent-acp` answered ACP `initialize`,
`session/new` (mode `bypassPermissions`) and a prompt through the proxied
subscription.
