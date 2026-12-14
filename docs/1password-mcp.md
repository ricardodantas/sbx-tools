# 1Password for sandboxed agents

Let an agent in a sandbox find the secrets a project needs in 1Password,
store new ones and manage 1Password Environments, **without ever seeing a
secret value** and without a 1Password token.

`sbx-tools op-mcp` is a small MCP server that runs **on your host**, the
machine where `sbx` runs (macOS or Linux), signed in to 1Password as a
**service account** you create for agents. sbx's MCP gateway passes its
tools to the sandboxes. The agent works with names and `op://` references
only: **no tool returns a secret value**, and there is no option to turn
that on. To use a secret, the agent writes its reference into the
project's config, and you or CI resolve it outside the sandbox with
`op run` or `op inject`. The service account token stays on the host.

```text
 host (macOS / Linux)                         sandbox
 sbx-tools op-mcp  ◄──── sbx MCP gateway ────►  claude / omp / agy / ...
   └─ op (service account only)                   tools: op_describe_item, ...
        └─ 1Password: only the vaults and Environments you granted
```

Design and test results: [1password-mcp-plan.md](1password-mcp-plan.md).

## What the agent can do

| Tool | What it does | On |
| --- | --- | --- |
| `op_list_vaults` | Lists the vaults it may use, and which it may write to | always |
| `op_list_items` | Lists items in a vault: title, ID, category, tags. No values | always |
| `op_describe_item` | Shows an item's fields: label, type, section, `op://` reference. No values | always |
| `op_list_environments` | Lists the 1Password Environments it may use | always (needs the CLI beta) |
| `op_describe_environment` | Lists an Environment's variable names. No values | always (needs the CLI beta) |
| `op_create_item` | Creates an item; any field can be a random value the agent never sees | `--allow-write --write-vault` |
| `op_update_item` | Changes one field, or sets it to a new random value | `--allow-write --write-vault` |
| `op_create_environment` | Creates an Environment | `--allow-write --allow-create-environment` |
| `op_set_environment_variable` | Adds or changes a variable, or sets it to a random value | `--allow-write` with `--write-environment` (or an Environment it created) |

Write tools are only listed when they're turned on. Nothing can be
deleted, and 1Password never lets a service account into your Private
vault.

**No tool returns a value.** Not the lists, not the descriptions, not the
write tools (they return references and names), and not errors: when `op`
fails, the server cuts every value that call handled, and the token, out
of the message before the agent gets it. sbx-tools 1.6.0 had
`op_read_secret` and `op_read_environment`; 1.7.0 removed them.

## Before you start

- sbx-tools 1.7.0 or later, installed and set up
  ([README](../README.md#install)).
- The [1Password CLI](https://developer.1password.com/docs/cli/get-started/)
  (`op`) 2.18 or later on the host, signed in to your own account (used to
  read the service account token).
- For Environments, the **1Password CLI beta** (2.45.0-beta.02 was tested;
  the stable CLI has no `op environment`). Get it from the
  [CLI release page](https://app-updates.agilebits.com/product_history/CLI2#beta)
  and keep it beside the stable one, for example as `~/bin/op-beta`.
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
instead, and grant it access to the Environments you want.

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

Once, on the host. Read-only, one vault:

```console
$ sbx mcp add 1password --command sbx-tools \
    --args "op-mcp,--token-ref,op://Private/sbx agents service account/credential,--vault,Agents"
```

When sbx starts the server, it reads the token with your own `op` (1Password
may ask you to unlock it, as it does for any `op read`), keeps it in memory,
and from then on talks to 1Password only as the service account. sbx starts one server process per
sandbox, the first time that sandbox uses it, so the token is read once per
sandbox.

Let agents create and update items in the Agents vault:

```console
$ sbx mcp add 1password --command sbx-tools \
    --args "op-mcp,--token-ref,op://Private/sbx agents service account/credential,--vault,Agents,--allow-write,--write-vault,Agents"
```

The server checks at start that the service account can write items there
(`write_items`) and stops with the fix if it can't.

Add Environments (with the CLI beta):

```console
$ sbx mcp add 1password --command sbx-tools \
    --args "op-mcp,--token-ref,op://Private/sbx agents service account/credential,--vault,Agents,--op-bin,$HOME/bin/op-beta,--allow-write,--allow-create-environment,--write-environment,staging"
```

`--command` takes `sbx-tools` from your `PATH`; if sbx can't find it, give
the full path (`command -v sbx-tools`).

To change a registration, `sbx mcp rm 1password` and add it again.
Sandboxes that already had it lose it ("backend registration changed or was
revoked") until you load it again: `sbx mcp unload 1password --sandbox
NAME`, then `sbx mcp load 1password --sandbox NAME`.

## 4. Who can use it

Read this before registering: **sbx decides which sandboxes reach the
server, and the server can't tell sandboxes apart** (sbx tells a stdio
server nothing about the sandbox it serves).

- **A sandbox created with `--static-mcp`** has a fixed set: the servers
  named there, plus any you `sbx mcp load` later. It can't add others.
  `--static-mcp none` means no servers.
- **A sandbox created without `--static-mcp`** (sbx's default, and what
  `sbx run` does unless you pass it) gets sbx's dynamic tools, `mcp-find`
  and `mcp-add`, and **its agent can add any server you registered,
  this one included**.

So once `1password` is registered, assume every sandbox without a fixed
set can use it. To keep it to some sandboxes, create the others with a
fixed set, for example `--static-mcp none`, or only the servers they need.
And grant the service account only what you're happy for those sandboxes
to read.

Turn it on for a sandbox:

```console
$ cd my-project
$ sbx run claude --static-mcp 1password          # new sandbox, fixed set
$ sbx mcp load 1password --sandbox claude-my-project   # one that already runs
```

The same works for `omp`, `agy` and every other sbx agent. A sandbox's
fixed set is chosen when it's created; `sbx-tools run` warns when an
existing sandbox ignores new create flags.

## Examples

### Use a key the project needs

You ask:

> Wire the integration tests to the Stripe test key. It's in 1Password, in
> the Agents vault.

The agent finds it, by name:

```json
{"name": "op_list_items", "arguments": {"vault": "Agents"}}
```

```text
Stripe test (k3xq...) API_CREDENTIAL tags: staging
Staging Postgres (p7rw...) DATABASE
```

```json
{"name": "op_describe_item", "arguments": {"vault": "Agents", "item": "Stripe test"}}
```

```text
Stripe test (k3xq...) API_CREDENTIAL in Agents
  credential (CONCEALED) op://Agents/Stripe test/credential
  publishable key (STRING) op://Agents/Stripe test/publishable key
```

and writes the reference, not the key, into the project, for example in
`.env.op`:

```dotenv
STRIPE_SECRET_KEY="op://Agents/Stripe test/credential"
```

You (or CI, with its own service account) run the tests outside the
sandbox, where `op` puts the real value into the process:

```console
$ op run --env-file .env.op -- npm test
```

or write a config file from a template with `op inject -i config.tpl -o
config.yml`. The agent never had the key, so it can't print, log or commit
it.

### Store a new key without the agent seeing it

With `--allow-write --write-vault Agents`:

> Create a webhook signing secret for the staging app and put it in
> 1Password, then wire the app's config to it.

```json
{"name": "op_create_item",
 "arguments": {"vault": "Agents", "title": "Staging webhook secret",
               "category": "password", "tags": ["staging"],
               "fields": [{"label": "password", "generate": true}]}}
```

```text
Created Staging webhook secret (w2dn...) in Agents. References:
op://Agents/Staging webhook secret/password
```

The server generated a 32-character value and never returned it. The
agent puts the reference in the project, as above:

```dotenv
WEBHOOK_SECRET="op://Agents/Staging webhook secret/password"
```

Prefer `generate` to `value`: a value the agent passes in is in its
context because it wrote it; a generated one never is.

Categories: `api_credential`, `password`, `login`, `secure_note`,
`database`. A field whose label matches one of the category's own fields
(`credential`, `password`, `username`, `hostname`, ...) fills it; any
other label becomes a custom field, hidden unless `"concealed": false`.

### Rotate a value

```json
{"name": "op_update_item",
 "arguments": {"reference": "op://Agents/Staging webhook secret/password",
               "generate": true}}
```

```text
Updated op://Agents/Staging webhook secret/password.
```

### Work with an Environment

```json
{"name": "op_describe_environment", "arguments": {"environment": "staging"}}
```

```text
staging (e1ab...):
  DATABASE_URL
  REDIS_URL
```

Names only. The values reach your app through 1Password's own Environment
tools outside the sandbox.

With `--allow-create-environment`, an agent can set up a new one; the
server may write to any Environment it created:

```json
{"name": "op_create_environment", "arguments": {"name": "preview"}}
{"name": "op_set_environment_variable",
 "arguments": {"environment": "preview", "name": "SESSION_SECRET", "generate": true}}
{"name": "op_set_environment_variable",
 "arguments": {"environment": "preview", "name": "LOG_LEVEL", "value": "debug", "concealed": false}}
```

```text
Created Environment preview (svvw...).
Added SESSION_SECRET in Environment preview to a generated value.
Added LOG_LEVEL in Environment preview.
```

## Several servers, different access

One registration sees every vault and Environment you give it. To give a
web project and an infrastructure project different access, register two
servers, each with its own service account, and give each project's
sandboxes a fixed set with only its own:

```console
$ sbx mcp add 1password-web --command sbx-tools \
    --args "op-mcp,--token-ref,op://Private/sbx web agents/credential,--vault,Web,--name,web"
$ sbx mcp add 1password-infra --command sbx-tools \
    --args "op-mcp,--token-ref,op://Private/sbx infra agents/credential,--vault,Infra,--name,infra"

$ sbx run claude --static-mcp 1password-web          # in the web project
$ sbx run omp --static-mcp 1password-infra           # in the infra project
```

A sandbox without a fixed set could still add either (see
[Who can use it](#4-who-can-use-it)).

## Options

| Option | What it does |
| --- | --- |
| `--token-ref op://...` | Read the service account token with your own `op` when the server starts |
| `--token-file PATH` | Read it from a file only you can read (mode 0600) |
| (neither) | `OP_SERVICE_ACCOUNT_TOKEN` from the server's environment, which is the sbx daemon's environment from when it started, not your current shell's |
| `--vault NAME` | Allow this vault (name or ID); repeat for more. Without it, every vault the service account sees |
| `--environment NAME` | Allow this Environment (name or ID); repeat for more. Without it, every Environment the service account sees |
| `--allow-write` | Turn on write tools; needs at least one of the next three |
| `--write-vault NAME` | Vault where items may be created and updated; repeat for more. Must be allowed by `--vault`, and the service account needs `write_items` there |
| `--write-environment NAME` | Environment whose variables may be set; repeat for more |
| `--allow-create-environment` | Let agents create Environments (and set their variables) |
| `--op-bin PATH` | The `op` to run, such as the CLI beta for Environments |
| `--name NAME` | A label for this server in the audit log |

## How your secrets are protected

- **The token never enters a sandbox.** It lives in the server's memory on
  the host. It isn't put on a command line, written to disk by sbx-tools,
  or logged. Tested: no service account token in a sandbox's environment,
  its processes' environments, or its files.
- **Only the service account.** Every `op` the server runs gets a cleaned
  environment: the token, a private config folder
  (`~/.cache/sbx-tools/op-mcp/run-<pid>`, removed when the server stops)
  as `OP_CONFIG_DIR` and `HOME`, and nothing of your sessions or the
  desktop app integration. If the token isn't a service account, the
  server stops.
- **No value comes back.** No tool returns one, and error text is
  scrubbed of every value the call handled (given, generated, the item's
  own) and of the token, then cut to 500 characters. The tests make a fake
  `op` echo values in its errors to prove it.
- **Two limits on what it reaches:** what the service account was
  granted, and the `--vault` / `--environment` lists. Lookups use the
  vault's ID, so a vault name can't resolve elsewhere.
- **Values stay off command lines.** New items go to `op` on stdin,
  edited items through a named pipe, Environment variables on stdin.
- **Writes are opt-in**, per vault or Environment, and nothing can be
  deleted.
- **An audit log** at `~/.cache/sbx-tools/op-mcp/audit.log` (mode 0600)
  gets one JSON line per call: time, server, tool, vault, item, field
  labels, references, Environment and variable names, and `ok`, `denied`
  or `error`. Never a value.

What it can't protect: a value the agent passes to a write tool is in its
context, because the agent wrote it (use `generate`); and any sandbox that
can reach the server (see [Who can use it](#4-who-can-use-it)) can list
what the service account can see and, with writes on, change it. Grant
only what the job needs.

## Turn it off

- For one sandbox: `sbx mcp unload 1password --sandbox NAME`.
- Everywhere: `sbx mcp rm 1password`.
- For good: revoke the service account in 1Password (Developer > Service
  accounts), which stops its token at once.

## Troubleshooting

| Symptom | Fix |
| --- | --- |
| "the token is not a 1Password service account" | The reference or file holds a personal token or another secret. Point it at the service account token. |
| "--vault X: the service account can't see a vault by that name or ID" | Check the name, or create a service account with that vault. |
| "--write-vault X: the service account can't write items in X" | Create a service account with `--vault X:read_items,write_items`. |
| "vault X is not allowed here" | Add it with `--vault`. |
| "writes to vault X are off" / "writes to Environment X are off" | Register with `--allow-write --write-vault X` / `--write-environment X`. |
| "need the 1Password CLI beta" | Install the beta and pass `--op-bin` with its path. |
| "policy denied ...: backend registration changed or was revoked" | You registered the server again. `sbx mcp unload` and `sbx mcp load` it in that sandbox. |
| The tools don't show up in the agent | Load it (`sbx mcp load 1password --sandbox NAME`), or create the sandbox with `--static-mcp 1password`. |
| An unlock prompt for every new sandbox | sbx starts one server per sandbox and `--token-ref` reads the token in each. Use `--token-file` with a 0600 file if that's too often. |

## Why can't the agent use the secret inside the sandbox?

Anything a process in the sandbox holds, the agent can print: it controls
the sandbox. So a value that reaches the sandbox breaks the rule this
server keeps, and `op run` in the sandbox would also need the token there
(the 1Password CLI decrypts vault data itself). That's why secrets are
resolved outside it.

sbx has a feature meant for this: `sbx secret set-custom --sandbox NAME
--host api.example.com --env API_KEY --ref op://...` gives the sandbox a
placeholder, and sbx's proxy on the host would put the real value into
request headers sent to that host. In our test on sbx v0.56.0 the
placeholder reached the server unchanged, so this guide doesn't rely on it
yet. See D-OP11 and phase 6.3 in the
[plan](1password-mcp-plan.md#phase-6-never-return-a-value-cli-170).
