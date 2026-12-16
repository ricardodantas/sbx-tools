# Template: `codex-acp`

A workload kit that runs OpenAI's Codex CLI with the
[codex-acp](https://github.com/agentclientprotocol/codex-acp) adapter, so
the delegation server can drive Codex over ACP
([delegation plan](../delegation-plan.md), DL19). Started by hand it is a
normal Codex chat, with your host Codex config brought in as for sbx's own
`codex`.

```console
$ sbx run codex-acp                           # after sbx-tools setup
$ sbx-tools run codex-acp ~/dev/my-app
$ sbx run ghcr.io/ricardodantas/sbx-tools/codex-acp:1    # plain sbx: no host config
```

## Files

```text
templates/codex-acp/
  codex-acp.yaml           descriptor: kind workload, the codex and adapter pins in its args
  codex-acp.dockerfile     shared base + codex + the adapter built from source
  bin/                     sbx-launch, sbx-agent, sbx-config-sync (copies of shared/bin/)
  etc/sbx/auth-files       .codex/auth.json: a sign-in made in the sandbox
```

## Image

- **codex**: the release's `codex-package-<x86_64|aarch64>-unknown-linux-musl.tar.gz`,
  checked against the digest pinned per architecture (from the release's
  `codex-package_SHA256SUMS`), unpacked to
  `/usr/local/libexec/sbx-tools/codex-package/`. The package, not the bare
  binary: codex 0.178 refuses to start without its `codex-package.json`,
  exec server and `rg`.
- **codex-acp**: built here. Upstream ships it on npm with `@openai/codex`
  as an optional dependency, a second codex. The build checks out the
  pinned tag at its pinned commit (and fails if the tag moved), installs
  only the runtime dependencies from the lockfile without scripts or
  optional packages, and compiles one file with `bun build --compile` for
  the target (oven/bun pinned by digest, on the build platform: no
  emulation for arm64). Not stripped.
- `CODEX_PATH=/usr/local/libexec/sbx-tools/codex` (image `ENV`): the
  adapter runs the image's codex. `/usr/local/bin/codex` and `codex-acp`
  link to `sbx-agent`.

| Arg | Pin (December 2026) |
| --- | --- |
| `codex_version` | 0.178.0 (tag `rust-v0.178.0`) |
| `codex_sha256_amd64`, `codex_sha256_arm64` | the two package digests |
| `adapter_version` | 2.16.1 |
| `adapter_commit` | the commit tag `v2.16.1` points at |

[acp-watch](../release-workflow.md#acp-watchyml) bumps codex and the
adapter as two sources, each in its own PR. 249 / 249 MB compressed,
budget 300 MB.

## OpenAI access

The same as sbx's `codex`. The `openai` `credential@1` keeps a ChatGPT
sign-in (or API key) on the host. `sbx-launch`, when `codex` is installed
and the sandbox has no `~/.codex/auth.json` of its own:

- with a ChatGPT binding (or one found by a probe to chatgpt.com), puts a
  `sandboxd` model provider in `~/.codex/config.toml` that sends the
  proxy's sentinel token to `chatgpt.com/backend-api/codex`;
- with an API key binding, exports `OPENAI_API_KEY=proxy-managed`;
- sets `approval_policy = "never"` and `sandbox_mode = "danger-full-access"`
  unless the file says otherwise, trusts the start folder, and adds sbx's
  MCP gateway as `[mcp_servers.sbx-gateway]`. Keys go before tables, so
  the file stays valid TOML.

sbx asks once to approve the `openai` binding for this image.

## Config

`sbx-tools run codex-acp` treats it as sbx's `codex` (`agents::AGENTS` row
`codex-acp`): skills, subagents and MCP servers copied in with `sbx exec`
and merged into `config.toml`, `--skills off` when skills sync.

## Network

`shared/policy/openai.txt`: `api.openai.com`, `auth.openai.com`,
`chatgpt.com`.

## Checked

Delegation plan Phase 3: built for both platforms; `codex --version` and
`codex-acp --version` print offline on both (the CI smoke test);
`sbx exec -i NAME codex-acp` answered ACP `initialize` and `session/new`,
and a prompt reached ChatGPT through the proxy (the test account's usage
limit answered, so the sign-in works).
