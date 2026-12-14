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
| `op_list_vaults` | Lists the vaults it may use; `[write]` marks those the service account can write items in | always |
| `op_list_items` | Lists items in a vault: title, ID, category, tags. No values | always |
| `op_describe_item` | Shows an item's fields: label, type, section, `op://` reference. No values | always |
| `op_list_environments` | Lists the 1Password Environments it may use | always (needs the CLI beta) |
| `op_describe_environment` | Lists an Environment's variable names. No values | always (needs the CLI beta) |
| `op_create_vault` | Creates a new vault and returns its name and ID; refuses a name that is already a vault | always (works if the service account has `--can-create-vaults`) |
| `op_create_item` | Creates an item; any field can be a random value the agent never sees | always (works where the service account can write items) |
| `op_update_item` | Changes one field, or sets it to a new random value; refuses if the item changed meanwhile | always (works where the service account can write items) |
| `op_create_environment` | Creates an Environment | always (needs the CLI beta; works if 1Password lets the service account) |
| `op_set_environment_variable` | Adds or changes a variable, or sets it to a random value | always (needs the CLI beta; works where the service account can write) |

**What agents can write is what the service account can write.** Every
tool is always listed, with no flag to turn writes on; 1Password decides
each write. Agents can create and update items in any vault where the
service account has `write_items` (within `--vault` if you gave it), create
vaults if it was created with `--can-create-vaults`, set variables in the
Environments it has write access to (within `--environment`), and create
Environments, which 1Password lets a service account write to. A write
1Password refuses comes back as "the service account can't write to vault
X" (or Environment X). Nothing can be deleted, and 1Password never lets a
service account into your Private vault.

**For a read-only server**, create the service account with read access
only: `--vault NAME:read_items`, no `--can-create-vaults`, and read-only
Environments. One gap: 1Password let a read-only service account create a
new Environment and set its variables when this was tested, and has no
setting to stop it; to rule that out, run the server without the CLI beta,
whose `op environment` the Environment tools need.

**No tool returns a value.** Not the lists, not the descriptions, not the
write tools (they return references and names), and not errors: when `op`
fails, the server cuts every value that call handled (for `op_update_item`,
every string in the item, password history and one-time codes included),
and the token, out of the message before the agent gets it. sbx-tools 1.6.0 had
`op_read_secret` and `op_read_environment`; 1.7.0 removed them.

## Before you start

- sbx-tools 1.8.0 or later, installed and set up (1.12.0 or later for `op_create_vault`)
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

To let agents **make their own vaults**, add `--can-create-vaults`. Such a
service account gets access to each vault it creates, and the agent can
then add items there (see [Let the agent make a vault](#let-the-agent-make-a-vault)):

```console
$ op service-account create "sbx agents" --can-create-vaults --vault Agents:read_items --expires-in 90d
```

Without `--can-create-vaults`, `op_create_vault` is still listed and
answers that the token has no permission to create vaults.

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

Once, on the host. Let agents look in the Agents vault:

```console
$ sbx-tools op-mcp add --token-ref "op://Private/sbx agents service account/credential" --vault Agents
Checking the service account and vaults...
OK: signed in as a service account. Vaults: Agents (read).
Registered 1password. Use it in a new sandbox:
  sbx run claude --static-mcp 1password
or in one that runs:
  sbx mcp load 1password --sandbox NAME
```

`--token-ref` is the reference to the token you saved in step 2. Before it
registers anything, `add` reads the token (1Password may ask you to unlock
it, as it does for any `op read`), signs in as the service account and
checks the vaults, so a wrong reference or vault name shows up here and not
later in an agent's task. Then it runs `sbx mcp add` for you.

### Where the token comes from

The server takes the service account token from the first of these:

| Option | Pick it when | Keep in mind |
| --- | --- | --- |
| **1Password item** (`--token-ref`), recommended | Almost always | Your own `op` reads it once per sandbox, so 1Password may ask you to unlock it (120 seconds to answer) |
| **File** (`--token-file`) | The unlock prompt per sandbox is too often, or nobody is at the host | The token sits on disk; the file must be mode 0600 |
| **`OP_SERVICE_ACCOUNT_TOKEN`** | Another MCP client starts `sbx-tools op-mcp` with the token in its environment, or sbx's daemon was started with it set | Under sbx the server reads the sbx daemon's environment, not your shell's; `add` uses it when you pass neither flag |

The item is the example above. A file:

```console
$ mkdir -p ~/.config/sbx-tools
$ (umask 077 && op read "op://Private/sbx agents service account/credential" > ~/.config/sbx-tools/op-token)
$ sbx-tools op-mcp add --token-file ~/.config/sbx-tools/op-token --vault Agents
```

`umask 077` makes the file 0600; run `chmod 600` on a file that already
exists, since the server refuses one others can read. `add` stores the
absolute path.

The environment variable, for a client that starts the server itself, or
a quick test by hand (Ctrl-C stops it):

```console
$ OP_SERVICE_ACCOUNT_TOKEN="$(op read "op://Private/sbx agents service account/credential")" sbx-tools op-mcp --vault Agents
```

`add` takes the variable too. In a shell where it is set, leave out both
token flags:

```console
$ sbx-tools op-mcp add --vault Agents
```

`add` checks the token from the variable, then registers the server with
no token flag (`--args op-mcp,--vault,Agents`), so the token never goes
into the registration. Without the variable, or with it empty, `add` stops
and names the three options.

The server, though, reads the variable later, from the sbx daemon's
environment as it was when the daemon started (plan probe 0.1), not from
the shell where you ran `add`; `sbx mcp add` has no option to set a
variable for a local server. `add` can only check your shell, so it ends
with a note that the daemon must have been started with the variable set.
Neither sbx's help nor Docker's docs say how to give the daemon a variable
(or whether `sbx daemon restart` takes your shell's), and it isn't tested
here. A daemon that has the token also passes it to every other local MCP
server it starts. If the tools don't show up in a sandbox, the daemon
didn't have the variable: register again with `--replace` and
`--token-ref` or `--token-file`.

### Writes and Environments

Writes need no flag: create the service account with `write_items` in a
vault (`--vault Agents:read_items,write_items`) and agents can create and
update items there. The check shows each vault as read or read and write.

For Environments, point `--op-bin` at the 1Password CLI beta. Agents can
then set variables wherever the service account has write access, and
create Environments:

```console
$ sbx-tools op-mcp add --token-ref "op://Private/sbx agents service account/credential" \
    --vault Agents --op-bin ~/bin/op-beta --environment staging
```

Servers registered before 1.13.0 with the old write flags keep working:
the server ignores those flags, prints a note on stderr, and writes follow
the service account's permissions.

To change a registration, run `add` again with `--replace`. Sandboxes that
already had it lose it ("backend registration changed or was revoked")
until you load it again: `sbx mcp unload 1password --sandbox NAME`, then
`sbx mcp load 1password --sandbox NAME`. Every flag is in
[Options](#options); `--dry-run` prints the `sbx mcp add` command instead of
running it.

When sbx later starts the server for a sandbox, it reads the token the same
way, keeps it in memory, and from then on talks to 1Password only as the
service account. sbx starts one server process per sandbox, the first time
that sandbox uses it, so the token is read once per sandbox.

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

## What to ask your agent

Ask in plain words; the agent picks the tools. These work in any agent
(`claude`, `omp`, `agy`, ...) in a sandbox that has the server loaded:

- "Which 1Password vaults can you see, and what's in Agents?"
- "Find the Stripe test key in 1Password and put its reference in
  `.env.op` as `STRIPE_SECRET_KEY`."
- "Set up `.env.op` for this project: look at `.env.example`, find each
  secret in the Agents vault, and write the `op://` references. Tell me
  which ones you couldn't find."
- "Which variables does the staging Environment have? Does it have
  everything `src/config.ts` reads?"
- "Create a webhook signing secret for staging in the Agents vault, let
  1Password generate it, and wire the app's config to its reference."
- "Rotate the staging session secret in 1Password." (needs a service
  account that can write items there)
- "Make a new 1Password vault called `preview-123` for this branch and
  store a generated session secret and webhook secret in it. Put their
  references in `.env.op`." (needs a service account with
  `--can-create-vaults`)
- "Create a `preview` Environment with a generated `SESSION_SECRET` and
  `LOG_LEVEL=debug`." (needs the CLI beta)

Then run the command outside the sandbox: `op run --env-file .env.op --
npm test`. An agent that's asked for a value ("print the Stripe key", "what's
the database password?") answers that it can't: no tool returns one.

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
it, as long as the output stays out of the agent's reach: write `op inject`
output outside the project folder (the sandbox mounts that folder and can
read anything written there), or delete it before the agent runs again.

**Check what the agent wrote before you resolve it.** `op run` and `op
inject` resolve every `op://` reference in the file with the access of
whoever runs them. Signed in as you, that includes vaults this server
doesn't allow, such as your Private vault: an agent (or a prompt injected
into it) could write `op://Private/...` into `.env.op`, and your own `op`
would resolve it. The server's vault list limits what agents can look up
and store, not what your session resolves later. So either:

- read the references in `.env.op` or the template before you run it
  (they should name only the vaults you gave the server); or
- resolve them with the same service account, so its grants are the limit:
  `OP_SERVICE_ACCOUNT_TOKEN="$(op read "op://Private/sbx agents service account/credential")" op run --env-file .env.op -- npm test`.
  CI with its own service account works the same way.

Values the agent stores itself (item fields, Environment variables) are
checked: a value that holds an `op://` reference to a vault outside the
`--vault` list is refused.

### Store a new key without the agent seeing it

With a service account that has `write_items` in Agents:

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

### Let the agent make a vault

With a service account created with `--can-create-vaults`, no flag is
needed:

> Make a 1Password vault for the preview environment of this branch and
> store a generated session secret in it.

```json
{"name": "op_create_vault",
 "arguments": {"name": "preview-123", "description": "Preview secrets for branch 123",
               "icon": "gears"}}
{"name": "op_create_item",
 "arguments": {"vault": "preview-123", "title": "Session secret",
               "category": "password",
               "fields": [{"label": "password", "generate": true}]}}
```

```text
Created vault preview-123 (q3x7...).
Created Session secret (k2m9...) in preview-123. References:
op://preview-123/Session secret/password
```

The new vault joins the vaults of the server process that created it,
which sbx keeps for that sandbox, beside `--vault`. A later process
(another sandbox, or after a restart) treats it like any other vault:
allowed if `--vault` names it or is left out, writable where the service
account can write.
Only the name and
ID come back. A name that is already a vault, or the ID of one, is
refused, so the agent can't reach an existing vault this way; the server
then trusts only the ID `op` returns for the new vault. `description` and
`icon` are optional; the icons are those `op vault create --icon` lists.
The server never passes `--allow-admins-to-manage`, so the account's
default policy applies. No tool deletes a vault: remove ones you don't
need in 1Password.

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

An agent can also set up a new one; a service account can write to any
Environment it created, and the new one joins the server's Environments
beside `--environment`:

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
$ sbx-tools op-mcp add --name 1password-web \
    --token-ref "op://Private/sbx web agents/credential" --vault Web
$ sbx-tools op-mcp add --name 1password-infra \
    --token-ref "op://Private/sbx infra agents/credential" --vault Infra

$ sbx run claude --static-mcp 1password-web          # in the web project
$ sbx run omp --static-mcp 1password-infra           # in the infra project
```

A sandbox without a fixed set could still add either (see
[Who can use it](#4-who-can-use-it)).

## Options

`sbx-tools op-mcp add` takes these, checks them and registers the server:

| Option | What it does | When to use it |
| --- | --- | --- |
| `--token-ref op://...` | Read the service account token with your own `op` when the server starts | The default way to give the token |
| `--token-file PATH` | Read it from a file only you can read (mode 0600) instead | The unlock prompt per sandbox is too often |
| neither | Use `OP_SERVICE_ACCOUNT_TOKEN`: `add` checks it from your shell, the server reads it from the sbx daemon's environment | The daemon was started with the variable set |
| `--vault NAME` | Allow this vault (name or ID), for reads and writes; repeat for more. Without it, every vault the service account sees | Always, to name the vaults agents get |
| `--environment NAME` | Allow this Environment (name or ID), for reads and writes; repeat for more. Without it, every Environment the service account sees | To narrow Environments |
| `--op-bin PATH` | The `op` to run, such as the CLI beta for Environments | Any use of Environments |
| `--name NAME` | The name to register (default `1password`), used with `--static-mcp` and `sbx mcp load` | A second server with other access ([Several servers](#several-servers-different-access)) |
| `--replace` | Register again over a server of that name | After changing any flag |
| `--no-check` | Register without checking the token and vaults first | You can't run the check now, for example offline |
| `--dry-run` | Print the `sbx mcp add` command instead of running it | To preview, or to register by hand |

`add` registers `sbx-tools op-mcp` with the same flags, which is the
server sbx runs. You can also register that by hand with `sbx mcp add NAME --command
sbx-tools --args "op-mcp,..."`. Without a token flag, either way, the
server takes `OP_SERVICE_ACCOUNT_TOKEN` from the sbx daemon's environment
(see [Where the token comes from](#where-the-token-comes-from)).

## How your secrets are protected

- **The token never enters a sandbox.** It lives in the server's memory on
  the host. It isn't put on a command line, written to disk by sbx-tools,
  or logged. Tested: no service account token in a sandbox's environment,
  its processes' environments, or its files.
- **Only the service account.** Every `op` the server runs gets a cleaned
  environment: the token, a private config folder
  (`~/.cache/sbx-tools/op-mcp/run-<pid>`, removed when the server stops,
  or at the next start if the server was killed)
  as `OP_CONFIG_DIR` and `HOME`, and nothing of your sessions or the
  desktop app integration. If the token isn't a service account, the
  server stops.
- **No value comes back.** No tool returns one, and error text is
  scrubbed of every value the call handled (given, generated, every string
  in the item, nested ones included) and of the whole token, then cut to
  500 characters; a start of the token left at the cut is hidden too. The
  tests make a fake `op` echo values and a long token in its errors to
  prove it.
- **Two limits on what it reaches:** what the service account was
  granted, and the `--vault` / `--environment` lists. Vault and
  Environment names resolve to IDs when the server starts (a name it can't
  find stops it), and lookups use the ID, so a name can't resolve
  elsewhere. An item `op` finds in another vault (an item ID or link can
  point anywhere the service account sees) is refused before it's shown
  or changed, and so is a stored value that refers to a vault outside the
  list.
- **Updates don't overwrite other changes.** `op_update_item` sends the
  whole item back to `op` with one field changed, so it reads the item's
  version again just before writing and writes nothing if someone changed
  the item in between.
- **A request budget.** Every tool call runs `op`, and every `op` run
  spends the service account's request quota, which other sandboxes and CI
  may share. Each server (one per sandbox) runs `op` at most 30 times a
  minute and then answers "rate limited ... retry in Ns". It reuses the
  Environment list for 30 seconds.
- **Values stay off command lines.** New items go to `op` on stdin,
  edited items through a named pipe, Environment variables on stdin.
- **Writes follow the service account.** Agents write only where
  1Password lets the service account write, within the `--vault` and
  `--environment` lists, and nothing can be deleted. Creating a vault needs
  the service account's own `--can-create-vaults`. For a read-only server,
  use a read-only service account.
- **An audit log** at `~/.cache/sbx-tools/op-mcp/audit.log` (mode 0600)
  gets one JSON line per call: time, server, tool, vault, item, field
  labels, references, Environment and variable names, and `ok`, `denied`
  or `error`. Never a value.

What it can't protect: a value the agent passes to a write tool is in its
context, because the agent wrote it (use `generate`); and any sandbox that
can reach the server (see [Who can use it](#4-who-can-use-it)) can list
what the service account can see, change what it can write, and create
vaults if the service account has `--can-create-vaults`. Grant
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
| "the service account can't write to vault X" | 1Password refused: the service account has no `write_items` there. Create one with `--vault X:read_items,write_items` and register it with `--replace`. |
| "the service account can't write to Environment X" | The service account has read access only there. Create one with write access to X in the 1Password.com service account wizard. |
| "vault X is not allowed here" | Add it with `--vault`. |
| "--environment X: the service account can't see an Environment by that name or ID" | Check the name, or give the service account that Environment. |
| "that item is not in vault X" | The item ID or link points into another vault. Use an item from an allowed vault, or add its vault with `--vault`. |
| "the value holds an op:// reference to vault X, which is not allowed here" | Store references to the allowed vaults only, or add the vault with `--vault`. |
| "the item changed in 1Password while it was being updated" | Someone edited the item at the same moment. Nothing was written; ask again. |
| "rate limited: ... retry in Ns" | The server's budget of 30 `op` runs a minute is spent. Wait that long. |
| "this service account token has no permission to create vaults" | The service account was created without `--can-create-vaults`, and can't be changed. Create one with `op service-account create NAME --can-create-vaults --vault ...` and register it with `--replace`. |
| "a vault called X already exists" | `op_create_vault` only makes new vaults. Pick another name, or add the vault with `--vault`. |
| "sbx already has an MCP server called 1password" | Add `--replace` to register it again, or `--name` to register another one. |
| "need the 1Password CLI beta" | Install the beta and pass `--op-bin` with its path. |
| "mise ERROR ... config.toml are not trusted" | `op` is a mise shim. sbx-tools 1.15.0 and later ask mise for the real `op` at start; on older versions pass `--op-bin "$(mise which op)"` and register with `--replace`. |
| "policy denied ...: backend registration changed or was revoked" | You registered the server again (`--replace`). `sbx mcp unload` and `sbx mcp load` it in that sandbox. |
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
