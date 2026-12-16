# Template: `agy`

A workload kit that runs the Google Antigravity CLI (`agy`) as the sandbox
agent, with your host agy config brought in by
[config sync](../config-sync.md). It is the [`omp` template](omp.md) with
one agent instead of two, built from the same shared pieces.

```console
$ eval "$(sbx-tools shell-init)"             # once, in your shell rc
$ sbx run agy                               # stage config, create or re-attach, run
$ sbx run agy --no-mise
$ sbx run ghcr.io/ricardodantas/sbx-tools/agy:1   # plain sbx: works, but no host config
```

`sbx run agy` is `sbx-tools run agy`; its options are in
[config-sync.md](../config-sync.md#host-side-sbx-tools-run-ompagy).

## Files

```text
templates/agy/
  agy.yaml              descriptor: kind workload
  agy.dockerfile        shared base + the agy layer
  bin/                  sbx-launch, sbx-agent, sbx-config-sync (copies of shared/bin/)
  etc/sbx/auth-files    sign-ins sbx-launch keeps in the auth store
```

`scripts/sync-shared` fills `bin/` and the marked blocks in both files, as
for [`omp`](omp.md#files).

## Differences from `omp`

| | `omp` | `agy` |
| --- | --- | --- |
| Entrypoint | `sbx-launch omp` | `sbx-launch agy` |
| Binaries | `omp` 19.6.1, `agy` 1.5.30 | `agy` 1.5.30 |
| Config synced | omp, agy | agy |
| Credentials | `anthropic` `credential@1`; omp and agy sign-ins in the auth store | agy sign-in in the auth store |
| Auth files | `@omp` + agy's two token files | agy's two token files |
| Network policy | `omp.txt` + `anthropic.txt` + `agy.txt` | `agy.txt` only |
| Agent context | `SANDBOX.md` in `~/.omp/agent` | `SANDBOX.md` in `~/.gemini` |
| Size (amd64 / arm64), budget | 290 / 278 MB, 320 MB | 154 / 145 MB, 250 MB |

Everything else is shared: the base image digest, `sbx-config-sync`,
`sbx-launch`, `sbx-agent`, the `/home/agent/.sbx-auth` host mount and the
`sbx-tools` flags. A fix in `shared/` reaches both templates.

The binary is in `/usr/local/libexec/sbx-tools/agy`, and
`/usr/local/bin/agy` links to `sbx-agent`, so `sbx exec NAME agy ...` goes
through `sbx-launch` like the entrypoint (config sync once per boot); see
[`sbx exec` in the omp doc](omp.md#sbx-exec). Only sandboxes made from
agy 1.7.0 or later (released after 1.6.0) have it; in an older one, run
`sbx exec -it NAME sbx-launch agy`, or `sbx rm` it and run
`sbx run agy --pull always`.

The descriptor's install hook, run as root, makes `~/.sbx-auth` and
`~/.gemini` owned by `agent`. agy is installed from
`agy_cli_linux_<x64|arm64>.tar.gz` (`google-antigravity/antigravity-cli`),
checked against a SHA-256 pinned per architecture. To bump it, change
`AGY_VERSION` and both `AGY_SHA256_*` args in `agy.dockerfile` and the
entry in `provides:` in `agy.yaml`, in both templates.

Not carrying `claude` keeps this image small (decision D4 in the
[plan](../plan.md#decisions-to-confirm)).

## Network

`shared/policy/agy.txt`, on port 443: `accounts.google.com`,
`oauth2.googleapis.com`, `www.googleapis.com`,
`cloudcode-pa.googleapis.com`, `aiplatform.googleapis.com`,
`antigravity.google.com`. `sbx-tools run` adds the hosts of remote MCP
servers in your synced config, for that sandbox only.

## Signing in

agy uses Google OAuth. Inside the sandbox, run `agy` once and finish the
sign-in. `sbx-launch` copies the token files listed in
`etc/sbx/auth-files` (`.gemini/antigravity-cli/antigravity-oauth-token`,
`antigravity-oauth-token-unified` and its `-session` file, which agy 1.5
uses on Linux, and `mcp_oauth_tokens.json`) to the auth store, so other `agy` sandboxes on
the machine reuse the sign-in, and it survives `sbx rm`. To reuse your host
sign-in instead, pass `--with-credentials`; see
[config-sync.md](../config-sync.md#credentials).

## Checked

From the plan (phase 3), in a real sandbox: `sbx run agy` starts agy with
the synced config and host paths rewritten, and a sign-in saved in one
sandbox was restored in a second one. Phase 17: `sbx exec NAME agy
--version` goes through `sbx-launch` and registers `sbx-gateway`.
