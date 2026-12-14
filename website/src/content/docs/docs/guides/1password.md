---
title: 1Password in the sandbox
description: Agents run op in the sandbox with a service account token.
---

An agent in a sandbox can use 1Password secrets with real tools: run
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

**Read [the trade-off](#the-trade-off) first.** The agent can read the
token, and with it every secret the service account can reach, until you
revoke it. A dedicated service account limited to one vault keeps that
small.

Upgrading from the `sbx-tools op-mcp` server? See
[Migrating from op-mcp](#migrating-from-op-mcp).

## Make a service account for agents

Put the secrets agents may use in a vault of their own, say `Agents`. Then
create a service account that can only read that vault, with your own `op`
on the host:

```console
$ op service-account create sbx-agents --vault Agents:read_items --expires-in 30d
```

| Flag | What it does | Use it when |
| --- | --- | --- |
| `--vault NAME:read_items` | Read-only access to one vault. Repeatable | Always: name only the vaults agents need |
| `--vault NAME:read_items,write_items` | Read and write access | Agents should create or update items |
| `--expires-in 30d` | The account stops working after `s`, `m`, `h`, `d` or `w` | Always: a short life limits a leaked token |
| `--can-create-vaults` | Lets the account create vaults | Agents must make vaults; otherwise leave it off |

A service account can't reach your Personal, Private or Employee vault,
and can't be changed after it's made: to change its access, revoke it and
create another. `op` prints the token **once**; save it in 1Password
straight away, in your own vault, not the agents' one.

## Pass the token in

Export the token in the shell you start sandboxes from:

```console
$ export OP_SERVICE_ACCOUNT_TOKEN="$(op read 'op://Private/sbx-agents/credential')"
$ sbx-tools run omp
sbx-tools: passing OP_SERVICE_ACCOUNT_TOKEN into the sandbox (--no-op-token to skip)
```

When `OP_SERVICE_ACCOUNT_TOKEN` is set and not empty, `sbx-tools run`
(and `sbx run omp|agy|claude` after [setup](/docs/install/)) adds
`-e OP_SERVICE_ACCOUNT_TOKEN` to `sbx create`, by name only: `sbx` reads
the value from the environment it inherits, so the token is never on a
command line, in `--dry-run` output or in a log.

- **Skip it** for one sandbox: `sbx-tools run omp --no-op-token`.
- **Your own `-e` wins.** With `-e OP_SERVICE_ACCOUNT_TOKEN` or
  `-e OP_SERVICE_ACCOUNT_TOKEN=...` on the line, sbx-tools adds no second
  one.
- **Only at creation.** An existing sandbox keeps the token it was made
  with (or none), and `run` says so. To change it, `sbx rm NAME` and run
  again.
- **Delegation.** The [delegation server](/docs/guides/delegation/) does
  the same for the sandboxes it creates, with the token in its own
  environment: the one sbx's daemon started it with, not your shell's.

Plain sbx works too:

```console
$ sbx run -e OP_SERVICE_ACCOUNT_TOKEN claude .
```

## Get op in the sandbox

The [mise kit](/docs/guides/mise-kit/), which `sbx-tools run` adds by
default, installs `op` the first time a command runs it, and allows the
hosts `op` needs: its downloads (`app-updates.agilebits.com`,
`cache.agilebits.com`) and the hosts on
[1Password's list](https://support.1password.com/ports-domains/), such as
`*.1password.com`. Without the mise kit, install `op` yourself and allow
those hosts:

```console
$ sbx policy allow network '*.1password.com:443' --sandbox omp-my-project
```

## How agents use it

Agents resolve secrets at the moment a command runs, so values stay out of
files, notes and the conversation:

```console
$ HCLOUD_TOKEN=op://Agents/Hetzner/credential op run -- hcloud server list
$ op run --env-file .env.op -- terraform plan
$ op read op://Agents/Hetzner/credential | some-tool --token-stdin
```

- `op run` resolves `op://` references in its environment, or in an
  `--env-file`, and hides those values in the command's output.
- `op read` prints one value; pipe it into the tool, never into a file.
- `op item list --vault Agents` lists items, and
  `op item get NAME --format json` shows fields. That JSON holds values, so
  agents read field names from it, not the whole thing.

Ask in plain words: "list the Hetzner servers; the token is in 1Password,
item Hetzner in the Agents vault". The
[agent skill](https://github.com/ricardodantas/sbx-tools/blob/main/skills/sbx-tools/SKILL.md)
tells agents to use `op run` and never print
a value.

## The trade-off

`op` in the sandbox needs the real token: `op` decrypts on the machine it
runs on, so sbx's credential proxy can't stand in for it. So **the agent
can read the token** (`echo $OP_SERVICE_ACCOUNT_TOKEN`) and every secret
the service account can reach, and so can anything else that runs in the
sandbox: a dependency's install script, or an instruction planted in a
file the agent reads. The token keeps working outside the sandbox until it
expires or you revoke it.

Keep that small:

- **A dedicated service account** for agents, never one CI or a server
  uses.
- **One vault** with only what agents need.
- **Read-only** unless agents must write.
- **An expiry**, with `--expires-in`.
- **sbx's network allowlist**: a sandbox only reaches the hosts its policy
  allows, so a stolen token is harder to send anywhere.
- **Revoke on suspicion**: on 1Password.com, Developer, then Service
  accounts, pick the account and select Revoke Token. Then create a new
  one.

### Keys the agent should never see

For an API key the agent should use but never see, sbx's experimental
custom secrets keep it on the host:

```console
$ sbx secret set-custom --host api.hetzner.cloud --env HCLOUD_TOKEN --ref op://Agents/Hetzner/credential
```

The sandbox gets a placeholder in `HCLOUD_TOKEN`; sbx's proxy puts the
real value, read with your own `op` on the host, into request headers sent
to that host. It only works for keys sent in HTTP headers, and the command
may change between sbx releases (`sbx secret set-custom --help`). In an
earlier test on sbx v0.56.0 the proxy didn't swap the value in, so check
that it works for your host before relying on it.

## Rate limits

1Password limits what service accounts can do
([source](https://www.1password.dev/service-accounts/rate-limits)):

| Limit | Business | Teams | 1Password, Families |
| --- | --- | --- | --- |
| Reads per hour, per token | 10,000 | 1,000 | 1,000 |
| Writes per hour, per token | 1,000 | 100 | 100 |
| Requests per day, per account | 50,000 | 5,000 | 1,000 |

The daily limit counts every service account in the 1Password account.
Over a limit, `op` fails with `(429) Too Many Requests` and says when to
retry; `op service-account ratelimit` shows what's left. Some `op`
commands make several requests.

For long sessions, resolve secrets once instead of on every command: wrap
a long-running process (a dev server, a watch loop, a shell) in
`op run --env-file ...` so everything it starts inherits the values.

## Migrating from op-mcp

Before 1.17.0, sbx-tools had a host-side MCP server, `sbx-tools op-mcp`,
that never handed a value to the agent, so the agent couldn't use a secret
with a CLI. 1.17.0 removed it.

1. Remove its registration (`1password` unless you named it otherwise;
   `sbx mcp ls` lists them):

   ```console
   $ sbx mcp rm 1password
   ```

   [`sbx-tools mcp refresh`](/docs/reference/cli/#sbx-tools-mcp-refresh),
   which `sbx-tools setup` runs, names every registration that still runs
   `sbx-tools op-mcp`, but never removes one. Left in place, it fails to
   start, with a note.
2. Use the service account token directly, as above. The one you made for
   op-mcp works; check its vaults and write access now that the agent can
   read the token, or create a read-only one.
3. `op://` references agents wrote into project config keep working with
   `op run` and `op inject`, on the host or in the sandbox.

The design history is in
[docs/1password-mcp-plan.md](https://github.com/ricardodantas/sbx-tools/blob/main/docs/1password-mcp-plan.md)
on GitHub.
