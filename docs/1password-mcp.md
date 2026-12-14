# 1Password for sandboxed agents

> **Planned, not released yet.** This guide describes `sbx-tools op-mcp`
> as designed in [1password-mcp-plan.md](1password-mcp-plan.md). Commands
> and tool names may still change before it ships.

Let an agent in a sandbox read secrets from 1Password, and store new ones,
without ever giving it a 1Password token.

`sbx-tools op-mcp` is a small MCP server that runs **on your Mac**, signed
in to 1Password as a **service account** you create for agents. sbx's MCP
gateway passes its tools to the sandboxes you choose. The agent asks for a
secret by reference; the server checks it's allowed, asks 1Password, and
returns the value. The service account token stays on the host.

```text
 your Mac                                     sandbox
 sbx-tools op-mcp  ◄──── sbx MCP gateway ────►  claude / omp / agy
   └─ op (service account only)                   tools: op_read_secret, ...
        └─ 1Password: only the vaults you granted
```

## What the agent can do

| Tool | What it does | On by default |
| --- | --- | --- |
| `op_list_vaults` | Lists the vaults it may use | yes |
| `op_list_items` | Lists items in a vault: titles, categories, tags, field labels. Never values | yes |
| `op_read_secret` | Reads up to 20 secrets by `op://vault/item/field` reference | yes |
| `op_read_environment` | Reads the variables of a 1Password Environment the service account can see | yes (needs the 1Password CLI beta) |
| `op_create_item` | Creates an item, optionally with a password 1Password generates and the agent never sees | no: `--allow-write` |
| `op_update_item` | Changes one field, or regenerates a password | no: `--allow-write` |

It can't delete anything, can't create 1Password Environments (1Password
only allows that from the desktop app), and can't reach your Private
vault: 1Password never lets a service account in there.

## Before you start

- sbx-tools installed and set up ([README](../README.md#install)).
- The [1Password CLI](https://developer.1password.com/docs/cli/get-started/)
  (`op`) 2.18 or later on your Mac, signed in to your own account (used
  once, to read the service account token). For Environments, the CLI
  beta, 2.33.0-beta.02 or later.
- A 1Password account where you can create service accounts.

## 1. Make a vault for agents

Keep agent secrets apart from yours. A vault called **Agents** is used
below; any name works.

```console
$ op vault create Agents
```

Move or copy in the items your agents need (API keys for test services,
staging database URLs, and so on). Leave production secrets out unless an
agent really needs them.

## 2. Create a service account

Give it the smallest access that does the job, and an expiry.

Read-only:

```console
$ op service-account create "sbx agents" --vault Agents:read_items --expires-in 90d
```

Read and write (to let agents store new keys):

```console
$ op service-account create "sbx agents" --vault Agents:read_items,write_items --expires-in 90d
```

To include **Environments**, use the
[service account wizard on 1Password.com](https://start.1password.com/developer-tools/infrastructure-secrets/serviceaccount/)
instead, and grant it read access to the Environments you want.

1Password shows the token **once**. Save it right away in your own Private
vault, as an **API Credential** item, for example titled
`sbx agents service account`, with the token in the `credential` field.
Its reference is then:

```text
op://Private/sbx agents service account/credential
```

A service account can't be changed after it's created. To change its
vaults, create a new one and revoke the old one.

## 3. Register the server with sbx

Once, on your Mac:

```console
$ sbx mcp add 1password --command sbx-tools \
    --args "op-mcp,--token-ref,op://Private/sbx agents service account/credential,--vault,Agents"
```

When sbx starts the server, it reads the token with your own `op` (you may
be asked for Touch ID), keeps it in memory, and from then on talks to
1Password only as the service account.

To let agents create and update items in the Agents vault:

```console
$ sbx mcp add 1password --command sbx-tools \
    --args "op-mcp,--token-ref,op://Private/sbx agents service account/credential,--vault,Agents,--allow-write,--write-vault,Agents"
```

## 4. Turn it on for a sandbox

A registered server reaches only the sandboxes you attach it to.

New sandbox:

```console
$ cd my-project
$ sbx run claude --static-mcp 1password
```

A sandbox that already runs:

```console
$ sbx mcp load 1password --sandbox claude-my-project
```

The same works for `omp`, `agy` and every other sbx agent.

## Examples

### Read a key the project needs

You ask:

> Run the integration tests. The Stripe test key is in 1Password, Agents
> vault, item "Stripe test", field "secret key".

The agent calls:

```json
{"name": "op_read_secret",
 "arguments": {"references": ["op://Agents/Stripe test/secret key"]}}
```

and gets:

```text
op://Agents/Stripe test/secret key = sk_test_...
```

### Find what's available

```json
{"name": "op_list_items", "arguments": {"vault": "Agents"}}
```

```text
Stripe test            API Credential   fields: secret key (concealed), publishable key (text)
Staging Postgres       Database         fields: username, password (concealed), host, port, database
Resend staging         API Credential   fields: credential (concealed)
```

No values, so listing is safe to allow everywhere.

### Load an Environment

```json
{"name": "op_read_environment", "arguments": {"environment_id": "ENV_ID"}}
```

```text
DATABASE_URL=postgres://...
REDIS_URL=redis://...
```

### Store a new key without the agent seeing it

With `--allow-write`:

> Create a webhook signing secret for the staging app and put it in
> 1Password, then wire the app's config to it.

```json
{"name": "op_create_item",
 "arguments": {"vault": "Agents", "title": "Staging webhook secret",
               "category": "password", "generate_password": true,
               "tags": ["staging"]}}
```

```text
created: Staging webhook secret (ID abc123)
op://Agents/Staging webhook secret/password
```

The value was generated by 1Password and never returned. The agent puts
the reference in the project, for example in `.env.op`:

```dotenv
WEBHOOK_SECRET="op://Agents/Staging webhook secret/password"
```

and you (or CI, with its own service account) run the app with
`op run --env-file .env.op -- npm start`.

### Rotate a value

```json
{"name": "op_update_item",
 "arguments": {"reference": "op://Agents/Staging webhook secret/password",
               "generate_password": true}}
```

## Several servers, different access

One registration sees every vault you give it with `--vault`. To give a
web project and an infrastructure project different access, register two
servers, each with its own service account, and attach each to its own
sandboxes:

```console
$ sbx mcp add 1password-web --command sbx-tools \
    --args "op-mcp,--token-ref,op://Private/sbx web agents/credential,--vault,Web,--name,web"
$ sbx mcp add 1password-infra --command sbx-tools \
    --args "op-mcp,--token-ref,op://Private/sbx infra agents/credential,--vault,Infra,--name,infra"

$ sbx run claude --static-mcp 1password-web          # in the web project
$ sbx run omp --static-mcp 1password-infra           # in the infra project
```

## Options

| Option | What it does |
| --- | --- |
| `--token-ref op://...` | Read the service account token with your `op` on the host when the server starts |
| `--token-file PATH` | Read it from a file only you can read (mode 0600) |
| (neither) | Use `OP_SERVICE_ACCOUNT_TOKEN` from the server's environment |
| `--vault NAME` | Allow this vault (name or ID); repeat for more. Without it, every vault the service account sees |
| `--allow-write` | Turn on `op_create_item` and `op_update_item` |
| `--write-vault NAME` | Vaults writes may touch; repeat for more. Must also be allowed by `--vault` |
| `--op-bin PATH` | The `op` to run, for example the CLI beta for Environments |
| `--name NAME` | A label for this server in the audit log |

## How your secrets are protected

- **The token never enters a sandbox.** It lives in the server's memory on
  your Mac. It isn't passed on the command line, written to disk by
  sbx-tools, or logged.
- **Only the service account.** The server's `op` runs with your sessions
  and the desktop app integration switched off, in its own config folder.
  If the token turns out not to be a service account, the server stops.
- **Two limits on what it reaches:** the vaults the service account was
  granted, and the `--vault` list.
- **Writes are opt-in**, per vault, and nothing can be deleted.
- **An audit log** at `~/.cache/sbx-tools/op-mcp/audit.log` records every
  call (tool, vault, item, field, result) and never a value.

What it can't protect: a secret the agent reads is in its context, and so
with the model provider. Grant only what the job needs, and prefer
references (`op run`, `generate_password`) to reading values.

## Turn it off

For one sandbox: `sbx mcp unload 1password --sandbox NAME`.
Everywhere: `sbx mcp rm 1password`.
For good: revoke the service account in 1Password (Developer > Service
accounts), which stops its token at once.

## Troubleshooting

| Symptom | Fix |
| --- | --- |
| "not a service account" at start | The reference points at a personal token or another secret. Check the item holds the service account token. |
| "vault not allowed" | Add it with `--vault`, or the service account lacks access to it (create a new one with that vault). |
| "writes are off" | Register with `--allow-write --write-vault VAULT`, and give the service account `write_items` there. |
| "needs the 1Password CLI beta" | Install the beta and pass `--op-bin` with its path. |
| Touch ID every time a sandbox starts | sbx starts the server per connection; use `--token-file` with a 0600 file, or keep 1Password unlocked. |
| The tools don't show up in the agent | Attach the server: `sbx mcp load 1password --sandbox NAME`, or create the sandbox with `--static-mcp 1password`. |

## Why not `op` inside the sandbox?

The 1Password CLI decrypts vault data itself, so it needs the real token.
sbx's credential proxy only swaps placeholders in outgoing requests and
can't stand in for it. Running `op` in the sandbox would put the token
where the agent can read it. That may come later as an opt-in kit for jobs
that need `op run` inside the sandbox; see D-OP5 in the
[plan](1password-mcp-plan.md#decisions).
