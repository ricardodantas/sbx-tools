# Template: `omp`

A workload kit that runs [Oh My Pi](https://github.com/can1357/oh-my-pi)
(`omp`) as the sandbox agent, with the Antigravity CLI (`agy`) installed
beside it. Your host omp and agy config comes in through
[config sync](../config-sync.md).

Claude Code is not in this template. omp calls Anthropic's API itself and
runs its own subagents, and dropping Claude Code saved about 150 MB (plan,
phase 2.5). A Claude subscription reaches omp through the credential sbx
stores (see [Anthropic access](#anthropic-access)).

```console
$ eval "$(sbx-tools shell-init)"             # once, in your shell rc
$ sbx run omp                               # stage config, create or re-attach, run
$ sbx run omp --no-mise -- --model sonnet   # no mise kit; args after -- go to omp
$ sbx run ghcr.io/ricardodantas/sbx-tools/omp:1   # plain sbx: works, but no host config
```

`sbx run omp` is `sbx-tools run omp`; its options are in
[config-sync.md](../config-sync.md#host-side-sbx-tools-run-ompagy). It adds
the [`mise` kit](../kits/mise.md) unless you pass `--no-mise`.

## Files

```text
templates/omp/
  omp.yaml              descriptor: kind workload
  omp.dockerfile        shared base + one layer per agent
  bin/                  sbx-launch, sbx-config-sync (copies of shared/bin/)
  etc/sbx/auth-files    sign-ins sbx-launch keeps in the auth store
```

`sbx kit validate` and a local `sbx run ./templates/omp` build from the kit
folder, so `scripts/sync-shared` copies the shared pieces in: `shared/bin/*`
into `bin/`, `shared/base.dockerfile` into the marked block of
`omp.dockerfile`, and `shared/policy/*.txt` into the marked block of
`omp.yaml`. Edit `shared/`, then run `scripts/sync-shared`;
`scripts/sync-shared --check` (part of `scripts/test`) fails when a copy
drifts.

## Image

- **Base:** `debian:trixie-slim`, pinned by digest, plus `bash`,
  `ca-certificates`, `curl`, `git`, `jq`, `less`, `libatomic1`, `procps` and
  `sudo`, and an `agent` user (uid 1000). Shared with the `agy` template.
- **omp 19.6.1:** the `omp-linux-<x64|arm64>` release asset from
  `can1357/oh-my-pi`, checked against a SHA-256 pinned per architecture.
- **agy 1.5.30:** `agy_cli_linux_<x64|arm64>.tar.gz` from
  `google-antigravity/antigravity-cli`, checked the same way; the
  `antigravity` binary is installed as `agy`.
- Downloads happen in a `fetch` stage that is thrown away. The final stage
  copies agy, then omp, each in its own layer, then `bin/` and `etc/`.
  Neither binary is stripped (omp is a Bun single-file build; stripping
  breaks it).
- `etc/` is copied without `--chmod`: buildkit applies that mode to the
  parent folders it creates too, which made `/etc/sbx` unreadable.

To bump an agent, change its `*_VERSION` and both `*_SHA256_*` args in
`omp.dockerfile`, and the matching entry in `provides:` in `omp.yaml`.

Size: 290 MB (amd64) and 278 MB (arm64) compressed, budget 320 MB. See
[image-size.md](../image-size.md#budgets).

## Descriptor

`omp.yaml` declares:

- `provides: ["omp@19.6.1", "agy@1.5.30"]`, and one arg, `version` (build
  arg `KIT_VERSION`), set by the release workflow.
- `sbx@1`.
- `network-policy@1`: the lists in [Network](#network).
- `credential@1` for service `anthropic`, optional (see below).
- `host-mount@1` at `/home/agent/.sbx-auth`, mode `0700`: the auth store
  that keeps sign-ins across sandboxes of this template and after `sbx rm`.
- `lifecycle@1` `install` hooks, as root: make `~/.sbx-auth` and
  `~/.omp/agent` owned by `agent` (the runtime creates the mount
  root-owned), and write `/etc/sbx/agent.env`.
- `agent-context@2` (optional): `SANDBOX.md` in `~/.omp/agent`, telling omp
  it is in a sandbox, how to ask for a blocked host, and that `agy` is
  installed.

The entrypoint is `sbx-launch omp`; what it does is in
[config-sync.md](../config-sync.md#sbx-launch).

## Anthropic access

The `credential@1` block lets sbx's proxy hold your Claude subscription
(OAuth) or Anthropic API key on the host and swap it in on requests to
Anthropic. The sandbox only sees a placeholder.

The install hook reads `SBX_CRED_ANTHROPIC_MODE` and writes
`/etc/sbx/agent.env`, which `sbx-launch` exports before omp starts. sbx 0.56
reports `none` to a third-party template even when the binding is approved,
so for `none` `sbx-launch` asks the proxy: one request to
`api.anthropic.com/v1/models` with the subscription placeholder. A 200 means
sbx swaps in the real token, and `sbx-launch` exports
`ANTHROPIC_OAUTH_TOKEN=sk-ant-oat01-proxy-managed`; anything else leaves omp
without a key. `SBX_ANTHROPIC_PROBE=off` skips the request.

| Binding on the host | `/etc/sbx/agent.env` |
| --- | --- |
| OAuth (subscription) | `ANTHROPIC_OAUTH_TOKEN=sk-ant-oat01-proxy-managed` |
| API key | `ANTHROPIC_API_KEY=proxy-managed` |
| none, proxy answers 200 | `sbx-launch` exports `ANTHROPIC_OAUTH_TOKEN=sk-ant-oat01-proxy-managed` |
| none, no binding | no key; sign in with `/login anthropic` inside omp |

Store the credential once with `sbx setup` or `sbx secret set`. sbx asks
you to approve the `anthropic` binding the first time you run
`sbx run omp` interactively (or write the binding into
`~/.config/sbx/credentials.yaml`, as the README shows); until then it prints "no binding authorizes
anthropic".

Sign-ins made inside omp (`/login`) are kept in the auth store through
`@omp` in `etc/sbx/auth-files`, which moves them with `omp auth export` and
`omp auth import`. agy's Google sign-in is kept the same way.

## Network

The allow list is the union of three files in `shared/policy/`, generated
into `omp.yaml` by `scripts/sync-shared`:

- **`omp.txt`**: `api.openai.com`, `auth.openai.com`, `chatgpt.com`,
  `openrouter.ai`, `generativelanguage.googleapis.com`, `api.deepseek.com`,
  `api.z.ai`, `api.githubcopilot.com`, `github.com`, `api.github.com`,
  `gateway.ai.cloudflare.com`, `omp.sh`, and GitHub release downloads
  (`objects.githubusercontent.com`, `release-assets.githubusercontent.com`)
  for the native add-ons omp fetches on first use.
- **`anthropic.txt`**: `api.anthropic.com`, `platform.claude.com`,
  `console.anthropic.com`, `claude.ai`, `mcp-proxy.anthropic.com`.
- **`agy.txt`**: `accounts.google.com`, `oauth2.googleapis.com`,
  `www.googleapis.com`, `cloudcode-pa.googleapis.com`,
  `aiplatform.googleapis.com`, `antigravity.google.com` (read from the agy
  binary).

All on port 443. `sbx-tools run` also allows the hosts of the remote MCP
servers in your synced config, for that sandbox only. Anything else:
`sbx policy allow network "<host>:443"`. A per-sandbox rule can narrow an
organization's policy but never widen it.

The host lists started from the retired `sandbox-dev` repo's kit.

## Checked

From the plan (phases 2.5 and 2.6), in a real sandbox:

- `sbx run omp` starts omp with the synced MCP servers, with host paths
  rewritten, and `agy --version` works inside.
- node comes from the mise kit, and `omp auth export` / `import` work.
- With no `--with-credentials`, remote MCP servers answer `401`: their
  tokens stayed on the host.
- The image is under its budget on both platforms.
