---
title: 1Password for agents
description: Let sandboxed agents use 1Password secrets without ever seeing a value.
---

`sbx-tools op-mcp` is an MCP server that runs **on your host** (macOS or
Linux), signed in to 1Password as a **service account** you create for
agents. sbx's MCP gateway passes its tools to the sandboxes. The agent works
with names and `op://` references only: **no tool returns a secret value**,
and there is no option to turn that on. To use a secret, the agent writes
its reference into the project's config, and you or CI resolve it outside
the sandbox with `op run` or `op inject`.

```text
 host (macOS / Linux)                         sandbox
 sbx-tools op-mcp  ◄──── sbx MCP gateway ────►  claude / omp / agy / ...
   └─ op (service account only)                   tools: op_describe_item, ...
        └─ 1Password: only the vaults and Environments you granted
```

## Before you start

- The [1Password CLI](https://developer.1password.com/docs/cli/get-started/)
  (`op`) 2.18 or later on the host, signed in to your own account.
- For Environments, the 1Password CLI **beta** (the stable CLI has no
  `op environment`). Keep it beside the stable one, for example as
  `~/bin/op-beta`.
- A 1Password account where you can create service accounts.

## Set it up

1. **Make a vault for agents.** Keep agent secrets apart from yours, and
   leave production secrets out unless an agent really needs them.

   ```console
   $ op vault create Agents
   ```

2. **Create a service account** with the smallest access that does the job,
   and an expiry. Read-only:

   ```console
   $ op service-account create "sbx agents" --vault Agents:read_items --expires-in 90d
   ```

   Or `--vault Agents:read_items,write_items` to let agents store new keys:
   agents can write exactly where the service account can
   ([What agents can write](#what-agents-can-write)).
   Add `--can-create-vaults` to let agents make their own vaults.
   For Environments, use the
   [service account wizard](https://start.1password.com/developer-tools/infrastructure-secrets/serviceaccount/)
   on 1Password.com instead. 1Password shows the token **once**: save it in
   your Private vault as an API Credential, for example
   `sbx agents service account`.

3. **Register the server with sbx**, once, on the host:

   ```console
   $ sbx-tools op-mcp add --token-ref "op://Private/sbx agents service account/credential" --vault Agents
   ```

   `add` reads the token, signs in as the service account and checks the
   vaults before it registers anything, so a wrong reference or vault name
   shows up here. Then it runs `sbx mcp add` for you. To keep the token in
   a file or in `OP_SERVICE_ACCOUNT_TOKEN` instead, see
   [Give it the token](#give-it-the-token); for other access,
   [Choose the flags](#choose-the-flags).

4. **Turn it on for a sandbox:**

   ```console
   $ sbx run claude --static-mcp 1password                 # new sandbox, fixed set
   $ sbx mcp load 1password --sandbox claude-my-project    # one that already runs
   ```

:::caution[Who can use it]
sbx decides which sandboxes reach the server, and the server can't tell them
apart. A sandbox created **with** `--static-mcp` has a fixed set of servers.
A sandbox created **without** it (sbx's default) gets sbx's `mcp-add` tool,
so its agent can add any server you registered, this one included. Create
other sandboxes with a fixed set (`--static-mcp none`, or only the servers
they need), and grant the service account only what those sandboxes may
read.
:::

## Give it the token

The server needs the service account token. It takes it from the first of
these it's given:

| Option | Pick it when | Keep in mind |
| --- | --- | --- |
| **1Password item** (`--token-ref`), recommended | Almost always. The token stays in your vault. | Your own `op` reads it when sbx starts the server, once per sandbox, so 1Password may ask you to unlock it. You have 120 seconds to answer. |
| **File** (`--token-file`) | The unlock prompt per sandbox is too often, or nobody is at the host to answer it. | The token sits on disk. The file must be mode 0600, or the server won't start. |
| **Environment variable** (`OP_SERVICE_ACCOUNT_TOKEN`) | Another MCP client starts the server with the token in its environment, or sbx's daemon was started with it set. | With sbx, the server reads the sbx daemon's environment, not your shell's. `add` uses it when you pass neither flag. |

### 1Password item

The recommended option. Point `--token-ref` at the field that holds the token, the item you saved
in step 2, then load the server in a sandbox:

```console
$ sbx-tools op-mcp add --token-ref "op://Private/sbx agents service account/credential" --vault Agents
$ sbx run claude --static-mcp 1password
```

The server reads the reference with your own `op`, never with a service
account from its environment, and keeps the token in memory only.

### File

Copy the token from 1Password into a file only you can read, then point
`--token-file` at it:

```console
$ mkdir -p ~/.config/sbx-tools
$ (umask 077 && op read "op://Private/sbx agents service account/credential" > ~/.config/sbx-tools/op-token)
$ sbx-tools op-mcp add --token-file ~/.config/sbx-tools/op-token --vault Agents
```

`umask 077` creates the file as 0600. If the file already exists, run
`chmod 600` on it: the server refuses a token file others can read. `add`
stores the absolute path, since sbx starts the server from another folder.
When you rotate the token, write the new one to the same file.

### Environment variable

`sbx-tools op-mcp` without a token flag takes `OP_SERVICE_ACCOUNT_TOKEN`
from its environment, the variable the 1Password CLI itself uses for
service accounts. This suits an MCP client that starts the server itself,
for example in a project's `.mcp.json` for Claude Code, which fills in
`${OP_SERVICE_ACCOUNT_TOKEN}` from the environment it was started with:

```json
{
  "mcpServers": {
    "1password": {
      "command": "sbx-tools",
      "args": ["op-mcp", "--vault", "Agents"],
      "env": { "OP_SERVICE_ACCOUNT_TOKEN": "${OP_SERVICE_ACCOUNT_TOKEN}" }
    }
  }
}
```

An agent started that way runs on your host, outside any sandbox, and can
read its own environment, token included. Use this route for tools you
trust, or to test the server by hand:

```console
$ OP_SERVICE_ACCOUNT_TOKEN="$(op read "op://Private/sbx agents service account/credential")" sbx-tools op-mcp --vault Agents
```

That starts the server on stdin and stdout; a token or vault problem shows
up at once. Press Ctrl-C to stop it.

#### With sbx

`add` takes the variable too. In a shell where `OP_SERVICE_ACCOUNT_TOKEN`
is set, leave out both token flags:

```console
$ sbx-tools op-mcp add --vault Agents
```

`add` checks the token from the variable, as it would one from a flag, then
registers the server with no token flag.

The token never goes into the registration: sbx stores only
`op-mcp,--vault,Agents`. Without the variable, or with it empty, `add`
stops and names the three options.

The catch is where the server finds the token later. sbx starts the server
from its daemon, so the server sees the **daemon's** environment from when
the daemon started, not the shell where you ran `add`, and `sbx mcp add`
has no option to set a variable for a local server. `add` can only check
your shell, so it ends with a note saying the daemon must have been started
with the variable set. Neither sbx's help nor Docker's docs say how to give
the daemon a variable (or whether `sbx daemon restart` takes your shell's),
and sbx-tools hasn't tested it. A daemon that has the token also passes it
to every other local MCP server it starts.

If the tools don't show up in a sandbox, the daemon didn't have the
variable: register again with `--replace` and `--token-ref` or
`--token-file`.

## Choose the flags

Each example builds on step 3. Run `add` with `--replace` to change a
server you already registered.

**Read one vault.** The usual setup. Name the vault; without `--vault`,
agents see every vault the service account can. With the token in a file:

```console
$ sbx-tools op-mcp add --token-file ~/.config/sbx-tools/op-token --vault Agents
```

**Read several vaults.** Repeat `--vault`. Use it when one project's agents
need shared keys as well as their own.

```console
$ sbx-tools op-mcp add --token-ref "op://Private/sbx agents service account/credential" \
    --vault Agents --vault Shared
```

**Let agents create items in one vault.** No flag: give the service
account `write_items` in that vault, and agents can create and update items
there. Use it when agents should store new keys or 1Password-generated
values. `add`'s check shows each vault as read or read and write.

```console
$ op service-account create "sbx agents" --vault Agents:read_items,write_items --expires-in 90d
$ sbx-tools op-mcp add --token-ref "op://Private/sbx agents service account/credential" --vault Agents
```

Any field can be a random value 1Password generates and the agent never
sees (`generate: true`). Nothing can be deleted.

**Let agents make vaults.** No flag either: `op_create_vault` is always
listed, and the service account decides. Create it with
`--can-create-vaults`, and agents can make a new vault and create and
update items in it. Use it when an agent should keep a project's or a
branch's secrets in a vault of its own.

```console
$ op service-account create "sbx agents" --can-create-vaults --vault Agents:read_items --expires-in 90d
$ sbx-tools op-mcp add --token-ref "op://Private/sbx agents service account/credential" --vault Agents
```

A vault the agent created joins the server's vaults, beside `--vault`, for
the server process that created it (one per sandbox). A name that is
already a vault is refused, so an agent can't reach an existing vault this
way. Without `--can-create-vaults`, the tool answers that the token has no
permission to create vaults. Nothing deletes a vault: remove the ones you
don't need in 1Password.

**Environments with the CLI beta.** Point `--op-bin` at the 1Password CLI
beta (the stable CLI has no `op environment`), and narrow with
`--environment`. Use it when the project reads its config from 1Password
Environments.

```console
$ sbx-tools op-mcp add --token-ref "op://Private/sbx agents service account/credential" \
    --vault Agents --op-bin ~/bin/op-beta --environment staging
```

Agents can set variables in the Environments the service account has
write access to, and create new Environments, which a service account can
always write to.

**Two servers with different vaults.** `--name` registers a second server
beside the first. Use it to give two projects different access, each with
its own service account, and load only the right one in each sandbox.
The name also labels the server's lines in the audit log.

```console
$ sbx-tools op-mcp add --name 1password-web --token-ref "op://Private/sbx web agents/credential" --vault Web
$ sbx-tools op-mcp add --name 1password-infra --token-ref "op://Private/sbx infra agents/credential" --vault Infra
$ sbx run claude --static-mcp 1password-web
```

**Preview without registering.** `--dry-run` prints the `sbx` commands
`add` would run, and checks nothing. Use it to see the exact
`sbx mcp add` line, or to register by hand.

```console
$ sbx-tools op-mcp add --token-file ~/.config/sbx-tools/op-token --vault Agents --dry-run
```

**Register again after changing flags.** `--replace` removes the server of
that name and registers it with the new flags. Sandboxes that had it lose
it until you load it again.

```console
$ sbx-tools op-mcp add --token-ref "op://Private/sbx agents service account/credential" \
    --vault Agents --vault Shared --replace
$ sbx mcp unload 1password --sandbox claude-my-project
$ sbx mcp load 1password --sandbox claude-my-project
```

**After upgrading sbx-tools.** `add` registers a stable path to
`sbx-tools` when one on your `PATH` is the binary you run (Homebrew's link,
`~/.local/bin`, mise's `latest` folder), else the path it runs from. When
that path is one version's folder, `sbx-tools setup`, which the installers
run after an upgrade, registers the server again with the same flags;
`sbx-tools mcp refresh` does the same on its own (`--dry-run` to preview).
Then load it again into sandboxes that had it, since they refuse its tools
until you do (and one that ran it keeps the old version until then):
`sbx mcp load 1password --sandbox claude-my-project`.

**Skip the check.** `--no-check` registers without reading the token or
checking the vaults. Use it only when you can't run the check now, for
example offline; mistakes then show up when a sandbox first uses the
server.

Every flag is in the [CLI reference](/docs/reference/cli/#sbx-tools-op-mcp-add).

## What agents can write

What agents can write is what the service account can write. The write
tools (`op_create_item`, `op_update_item`, `op_create_vault`,
`op_create_environment`, `op_set_environment_variable`) are always listed,
and 1Password decides each call:

- **Items** in any vault where the service account has `write_items`,
  within `--vault` if you gave it. `op_list_vaults` marks those vaults
  `[write]`.
- **Vaults**, if the service account was created with
  `--can-create-vaults`, and items in the vaults it makes.
- **Environment variables** in the Environments the service account has
  write access to, within `--environment` if you gave it.
- **Environments**: 1Password lets a service account create one and write
  to the ones it created.

A write 1Password refuses comes back as "the service account can't write to
vault X" (or Environment X), with 1Password's reason. Nothing can be
deleted: there is no delete tool. The audit log records every write.

**A read-only server.** Create the service account with read access only
(`--vault Agents:read_items`, no `--can-create-vaults`, read-only
Environments). 1Password can't change an existing service account's access,
so to change what agents can write, create a new one and register it with
`--replace`. One gap: 1Password let a service account with read-only
access create a new Environment and set its variables when this was tested,
and has no setting to stop it. To rule that out, run the server without the
CLI beta (no `--op-bin` pointing at it): the stable CLI has no
`op environment`, so no Environment tool works.

**Registered before 1.13.0?** Servers registered with the old write flags
keep working: the server ignores those flags, prints a note, and writes
follow the service account's permissions as above.

## What to ask your agent

Ask in plain words; the agent picks the tools.

- "Which 1Password vaults can you see, and what's in Agents?"
- "Find the Stripe test key in 1Password and put its reference in
  `.env.op` as `STRIPE_SECRET_KEY`."
- "Set up `.env.op` for this project: look at `.env.example`, find each
  secret in the Agents vault, and write the `op://` references."
- "Create a webhook signing secret for staging in the Agents vault, let
  1Password generate it, and wire the app's config to its reference."
- "Make a 1Password vault called `preview-123` for this branch, store a
  generated session secret in it, and put its reference in `.env.op`."
  (needs a service account with `--can-create-vaults`)

The agent writes references, not values:

```dotenv
STRIPE_SECRET_KEY="op://Agents/Stripe test/credential"
```

Then run the command outside the sandbox, where `op` puts the real value
into the process:

```console
$ op run --env-file .env.op -- npm test
```

**Check what the agent wrote before you resolve it.** `op run` and `op
inject` resolve every `op://` reference in the file with the access of
whoever runs them. Signed in as you, that includes vaults the server
doesn't allow, such as your Private vault, so an agent (or a prompt
injected into it) could write `op://Private/...` and your own `op` would
resolve it. Read the references first (they should name only the vaults
you gave the server), or resolve them with the service account token so
its grants are the limit:

```console
$ OP_SERVICE_ACCOUNT_TOKEN="$(op read "op://Private/sbx agents service account/credential")" \
    op run --env-file .env.op -- npm test
```

Write `op inject` output outside the project folder: the sandbox mounts it
and can read anything written there.

## How secrets stay safe

- **The token never enters a sandbox.** It lives in the server's memory on
  the host. sbx-tools never puts it on a command line, writes it to disk
  or logs it (a `--token-file` is yours to keep at 0600).
- **Only the service account.** Every `op` the server runs gets a cleaned
  environment with nothing of your own sessions or the desktop app.
- **No value comes back.** No tool returns one, and error text is scrubbed
  of every value the call handled (for an update, every string in the
  item) and of the whole token before it's cut to 500 characters.
- **Two limits:** what the service account was granted, and the `--vault`
  and `--environment` lists, resolved to IDs when the server starts. An
  item `op` finds in another vault is refused, and so is a value to store
  that refers to a vault outside the list.
- **Updates don't overwrite other changes.** `op_update_item` checks the
  item's version again just before writing, and writes nothing if it
  changed.
- **A request budget.** Each server (one per sandbox) runs `op` at most 30
  times a minute, so one sandbox can't spend the service account's shared
  request quota.
- **Writes follow the service account.** Agents create and update only
  where 1Password lets the service account write, within `--vault` and
  `--environment`; nothing can be deleted. Vaults the agent creates need
  the service account's own `--can-create-vaults`, and an existing vault's
  name is refused.
- **An audit log** at `~/.cache/sbx-tools/op-mcp/audit.log` (mode 0600)
  gets one line per call, never a value.

## Turn it off

- For one sandbox: `sbx mcp unload 1password --sandbox NAME`.
- Everywhere: `sbx mcp rm 1password`.
- For good: revoke the service account in 1Password, which stops its token
  at once.

## Troubleshooting

| Symptom | Fix |
| --- | --- |
| "the token is not a 1Password service account" | Point `--token-ref` or `--token-file` at the service account token. |
| "no service account token" | Pass `--token-ref` or `--token-file`, or set `OP_SERVICE_ACCOUNT_TOKEN`. With sbx, the server reads that variable from the sbx daemon's environment, not your shell's. |
| "--token-file PATH can be read by others" | `chmod 600 PATH`. |
| "the service account can't write to vault X" | 1Password refused: the service account has no `write_items` there. Create a service account with `--vault X:read_items,write_items` and register it with `--replace`. |
| "the service account can't write to Environment X" | The service account has read access only there. Create one with write access to X in the [service account wizard](https://start.1password.com/developer-tools/infrastructure-secrets/serviceaccount/). |
| "this service account token has no permission to create vaults" | The service account was created without `--can-create-vaults` and can't be changed. Create one with `op service-account create NAME --can-create-vaults --vault ...` and register it with `--replace`. |
| "a vault called X already exists" | `op_create_vault` only makes new vaults: pick another name, or add the vault with `--vault`. |
| "sbx already has an MCP server called 1password" | Add `--replace`, or `--name` to register another one. |
| "need the 1Password CLI beta" | Install the beta and pass `--op-bin` with its path. |
| "mise ERROR ... config.toml are not trusted" | `op` is a mise shim. sbx-tools 1.15.0 and later ask mise for the real `op` at start; on older versions pass `--op-bin "$(mise which op)"` and register with `--replace`. |
| "--environment X: the service account can't see an Environment" | Check the name, or give the service account that Environment. |
| "that item is not in vault X" | The item ID or link points into another vault. Use an item from an allowed vault. |
| "the value holds an op:// reference to vault X, which is not allowed here" | Store references to the allowed vaults only, or add the vault with `--vault`. |
| "the item changed in 1Password while it was being updated" | Someone edited it at the same moment. Nothing was written; ask again. |
| "rate limited: ... retry in Ns" | The server's 30 `op` runs a minute are spent. Wait that long. |
| "backend registration changed or was revoked" | You registered it again. `sbx mcp unload` and `sbx mcp load` it in that sandbox. |
| The tools don't show up | `sbx mcp load 1password --sandbox NAME`, or create the sandbox with `--static-mcp 1password`. |
| An unlock prompt for every new sandbox | sbx starts one server per sandbox and `--token-ref` reads the token in each. Use `--token-file` with a 0600 file instead. |

The full guide, with Environments examples and the design, is
[docs/1password-mcp.md](https://github.com/ricardodantas/sbx-tools/blob/main/docs/1password-mcp.md)
on GitHub.
