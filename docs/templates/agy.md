# Template: `agy`

A workload kit that runs the Google Antigravity CLI (`agy`) as the sandbox
agent, with your host agy config brought in by
[config sync](../config-sync.md). It is the `omp` template with one agent
instead of three, built from the same pieces.

```console
$ sbx-agy
$ sbx-agy --kit ghcr.io/ricardodantas/sbx-mise:1
```

## Differences from `omp`

| | `omp` | `agy` |
| --- | --- | --- |
| Entrypoint | `sbx-launch omp` | `sbx-launch agy` |
| Binaries in the overlay | `omp`, `claude`, `agy` | `agy` |
| Config synced | omp, Claude, agy | agy |
| Credentials | `anthropic` + omp providers; agy sign-in in the auth folder | agy sign-in in the auth folder |
| Network policy | Claude + agy + omp provider lists | agy list only |
| Size budget | 450 MB | 250 MB |

Everything else (base image digest, `sbx-config-sync`, `sbx-launch`, the
`/home/agent/.sbx-auth` host mount, the wrapper flags) is shared, so a fix in
one template reaches the other.

Not carrying `claude` keeps this image small (decision D4 in the
[plan](../plan.md#decisions-to-confirm)). If agy ever needs to call Claude,
add it as a mixin rather than baking it in.

## Signing in

agy uses Google OAuth. Inside the sandbox, run `agy` once and finish the
sign-in. The token goes in the auth folder, so other `agy` sandboxes on the
machine reuse it, and it survives `sbx rm`. Phase 0, step 5 checks that agy
keeps writing its token through the symlink; [config-sync.md](../config-sync.md#credentials)
describes the fallback if it doesn't.

The OAuth flow opens a browser URL. Confirm in phase 3 whether agy prints the
URL for copy and paste, or needs the sbx `open-url@1` capability to open it
on the host.

## Done when

- `sbx-agy` opens agy with the host's MCP servers, skills, agents, hooks and
  settings.
- No host agy token is in the sandbox unless `--with-credentials` was passed.
- After `sbx rm` and a new `sbx-agy`, agy is still signed in.
- The image is under its budget.
