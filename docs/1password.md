# 1Password in the sandbox

Let an agent in a sandbox use 1Password secrets with real tools: run
`hcloud`, `terraform` or a deploy script with the keys they need. The agent
runs the 1Password CLI, `op`, **inside the sandbox**, signed in as a
**service account** you create for agents. `sbx-tools run` passes the
service account token in from your shell.

```text
 host (macOS / Linux)                      sandbox
 export OP_SERVICE_ACCOUNT_TOKEN=...       claude / omp / agy / ...
 sbx-tools run omp ──────────────────────► op run -- hcloud server list
   sbx create -e OP_SERVICE_ACCOUNT_TOKEN    └─ 1Password: only the vaults
   (the name only; sbx reads the value)         the service account reaches
```

**Read [the trade-off](#the-trade-off) before you set this up.** The agent
can read the token, and with it every secret the service account can reach,
until you revoke it. A dedicated service account limited to one vault keeps
that small.

Before 1.17.0, sbx-tools had a host-side MCP server, `sbx-tools op-mcp`,
that never handed a value to the agent. That also meant the agent couldn't
use a secret with a CLI. It is gone: see
[Migrating from op-mcp](#migrating-from-op-mcp-before-1160). The design
history is in [1password-mcp-plan.md](1password-mcp-plan.md) (D-OP14 says
why it changed).

## 1. Make a vault and a service account for agents

Put the secrets agents may use in a vault of their own, say `Agents`. Then
create a service account that can only read that vault, with your own `op`
on the host:

```console
$ op service-account create sbx-agents --vault Agents:read_items --expires-in 30d
```

- `--vault NAME:read_items` gives read-only access. Add `write_items`
  (`--vault Agents:read_items,write_items`) only if agents should create or
  update items. Repeat `--vault` for more vaults; keep it to the ones agents
  need.
- `--expires-in` takes `s`, `m`, `h`, `d` or `w`. A short life limits what
  a leaked token can do; create a new account when it runs out.
- `--can-create-vaults` lets the account create vaults. Leave it off unless
  agents need it.
- A service account can't reach your Personal, Private or Employee vault,
  and can't be changed after it's made: to change its access, revoke it and
  create another.

`op` prints the token **once**. Save it in 1Password straight away (in your
own vault, not the agents' one).

## 2. Pass the token in

Export the token in the shell you start sandboxes from:

```console
$ export OP_SERVICE_ACCOUNT_TOKEN="$(op read 'op://Private/sbx-agents/credential')"
$ sbx-tools run omp
sbx-tools: passing OP_SERVICE_ACCOUNT_TOKEN into the sandbox (--no-op-token to skip)
```

When `OP_SERVICE_ACCOUNT_TOKEN` is set and not empty, `sbx-tools run` adds
`-e OP_SERVICE_ACCOUNT_TOKEN` to `sbx create`, by name only: `sbx` reads
the value from the environment it inherits, so the token is never on a
command line or in any output.

- `--no-op-token` leaves it out: `sbx-tools run omp --no-op-token`.
- A `-e OP_SERVICE_ACCOUNT_TOKEN` or `-e OP_SERVICE_ACCOUNT_TOKEN=...` of
  your own wins; sbx-tools doesn't add a second one.
- The variable is set **when the sandbox is created**. An existing sandbox
  keeps the token it was made with (or none), and `sbx-tools run` says so.
  To change it, remove the sandbox (`sbx rm NAME`) and run again.
- The [delegation server](../README.md#hand-tasks-between-sandboxes) does the same for the
  sandboxes it creates, with the token in **its** environment: the one
  sbx's daemon started it with.

Plain sbx works too:

```console
$ sbx run -e OP_SERVICE_ACCOUNT_TOKEN claude .
```

## 3. Get `op` in the sandbox

The [mise kit](kits/mise.md), which `sbx-tools run` adds by default,
installs `op` (mise's `1password-cli` tool) the first time a command runs
it, and its network policy allows the 1Password hosts `op` needs: the CLI
downloads (`app-updates.agilebits.com`, `cache.agilebits.com`) and the
hosts on [1Password's list](https://support.1password.com/ports-domains/)
(`*.1password.com`, `*.1password.eu`, `*.1password.ca`,
`*.1passwordservices.com`, `*.1passwordusercontent.com`, `.eu` and `.ca`).

Without the mise kit, install `op` yourself and allow those hosts:
`sbx policy allow network '*.1password.com:443' --sandbox NAME`.

## How the agent uses it

Resolve secrets at the moment a command runs, so values stay out of
files, notes and the conversation:

```console
$ HCLOUD_TOKEN=op://Agents/Hetzner/credential op run -- hcloud server list
$ op run --env-file .env.op -- terraform plan
$ op read op://Agents/Hetzner/credential | some-tool --token-stdin
```

- `op run` resolves `op://` references in its environment (or in an
  `--env-file`) and hides those values in the command's output.
- `op read` prints a value; pipe it into the tool, never into a file or the
  chat.
- `op item list --vault Agents` and `op item get NAME --format json` list
  items and fields; the JSON holds values, so read field names from it, not
  the whole thing.

The [sbx-tools skill](../skills/sbx-tools/SKILL.md) tells agents the same.

## The trade-off

`op` in the sandbox needs the real token: `op` decrypts on the machine it
runs on, so sbx's credential proxy can't stand in for it. So **the agent
can read the token** (`echo $OP_SERVICE_ACCOUNT_TOKEN`) and every secret
the service account can reach, and so can anything else that runs in the
sandbox: a dependency's install script, a prompt-injected instruction. It
keeps working outside the sandbox until it expires or you revoke it.

Keep that small:

- **A dedicated service account** for agents, never one CI or a server
  uses.
- **One vault** with only what agents need.
- **Read-only** unless agents must write.
- **An expiry** (`--expires-in`).
- **sbx's network allowlist**: a sandbox can only reach the hosts its
  policy allows, so a stolen token is harder to send anywhere.
- **Revoke on suspicion**: on 1Password.com, Developer, then Service
  accounts, pick the account and select Revoke Token. Then create a new
  one.

### When the agent should never see a key

For an API key the agent should use but never see, sbx's experimental
custom secrets keep it on the host:

```console
$ sbx secret set-custom --host api.hetzner.cloud --env HCLOUD_TOKEN --ref op://Agents/Hetzner/credential
```

The sandbox gets a placeholder in `HCLOUD_TOKEN`; sbx's proxy puts the
real value (read with your own `op` on the host) into request headers sent
to that host. It only works for keys sent in HTTP headers, and the command
may change between sbx releases. See `sbx secret set-custom --help`. In an
earlier test on sbx v0.56.0 the proxy didn't swap the value in, so check
that it works for your host before relying on it.

## Rate limits

1Password limits what service accounts can do
([source](https://www.1password.dev/service-accounts/rate-limits)):

| Limit | 1Password Business | 1Password Teams | 1Password, Families |
| --- | --- | --- | --- |
| Reads per hour, per token | 10,000 | 1,000 | 1,000 |
| Writes per hour, per token | 1,000 | 100 | 100 |
| Requests per day, per account (all service accounts) | 50,000 | 5,000 | 1,000 |

Over a limit, `op` fails with `(429) Too Many Requests` and says when to
retry. `op service-account ratelimit` shows what's left. Some `op`
commands make several requests.

For long sessions, resolve secrets once instead of on every command: wrap a
long-running process (a dev server, a watch loop, a shell) in
`op run --env-file ...` so its children inherit the values.

## Migrating from op-mcp (before 1.17.0)

1. Remove the server from sbx (`1password` unless you registered it under
   another name; `sbx mcp ls` lists them):

   ```console
   $ sbx mcp rm 1password
   ```

   `sbx-tools mcp refresh` and `sbx-tools setup` name every registration
   that still runs `sbx-tools op-mcp`; they never remove one themselves. A
   registration left in place fails to start, with a note.
2. Use the service account token directly, as above. The one you made for
   op-mcp works; think again about its vaults and write access now that the
   agent can read the token, or create a read-only one.
3. References agents wrote into project config (`op://...`) keep working
   with `op run` and `op inject`, on the host or in the sandbox.
