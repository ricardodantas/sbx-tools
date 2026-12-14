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

   Or `--vault Agents:read_items,write_items` to let agents store new keys.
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
   shows up here. Then it runs `sbx mcp add` for you.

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

## Writes and Environments

To let agents create and update items in a vault, name it with
`--write-vault`; the check makes sure the service account can write there:

```console
$ sbx-tools op-mcp add --token-ref "op://Private/sbx agents service account/credential" \
    --vault Agents --write-vault Agents
```

For Environments, point `--op-bin` at the CLI beta, and add
`--write-environment NAME` or `--allow-create-environment`:

```console
$ sbx-tools op-mcp add --token-ref "op://Private/sbx agents service account/credential" \
    --vault Agents --op-bin ~/bin/op-beta --write-environment staging
```

Any field can be a random value 1Password generates and the agent never
sees (`generate: true`). Nothing can be deleted. To change a registration,
run `add` again with `--replace`, then `sbx mcp unload` and `sbx mcp load`
it in sandboxes that had it. Every flag is in the
[CLI reference](/docs/reference/cli/#sbx-tools-op-mcp-add).

## What to ask your agent

Ask in plain words; the agent picks the tools.

- "Which 1Password vaults can you see, and what's in Agents?"
- "Find the Stripe test key in 1Password and put its reference in
  `.env.op` as `STRIPE_SECRET_KEY`."
- "Set up `.env.op` for this project: look at `.env.example`, find each
  secret in the Agents vault, and write the `op://` references."
- "Create a webhook signing secret for staging in the Agents vault, let
  1Password generate it, and wire the app's config to its reference."

The agent writes references, not values:

```dotenv
STRIPE_SECRET_KEY="op://Agents/Stripe test/credential"
```

Then run the command outside the sandbox, where `op` puts the real value
into the process:

```console
$ op run --env-file .env.op -- npm test
```

## Several servers

To give two projects different access, register two servers, each with its
own service account, and give each project's sandboxes only its own:

```console
$ sbx-tools op-mcp add --name 1password-web --token-ref "op://Private/sbx web agents/credential" --vault Web
$ sbx-tools op-mcp add --name 1password-infra --token-ref "op://Private/sbx infra agents/credential" --vault Infra
$ sbx run claude --static-mcp 1password-web
```

## How secrets stay safe

- **The token never enters a sandbox.** It lives in the server's memory on
  the host, never on a command line, on disk or in a log.
- **Only the service account.** Every `op` the server runs gets a cleaned
  environment with nothing of your own sessions or the desktop app.
- **No value comes back.** No tool returns one, and error text is scrubbed
  of every value the call handled and of the token.
- **Two limits:** what the service account was granted, and the `--vault`
  and `--environment` lists.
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
| "--write-vault X: the service account can't write items in X" | Create a service account with `--vault X:read_items,write_items`. |
| "writes to vault X are off" | Register again with `--write-vault X` and `--replace`. |
| "sbx already has an MCP server called 1password" | Add `--replace`, or `--name` to register another one. |
| "need the 1Password CLI beta" | Install the beta and pass `--op-bin` with its path. |
| "backend registration changed or was revoked" | You registered it again. `sbx mcp unload` and `sbx mcp load` it in that sandbox. |
| The tools don't show up | `sbx mcp load 1password --sandbox NAME`, or create the sandbox with `--static-mcp 1password`. |
| An unlock prompt for every new sandbox | sbx starts one server per sandbox and `--token-ref` reads the token in each. Use `--token-file` with a 0600 file instead. |

The full guide, with Environments examples and the design, is
[docs/1password-mcp.md](https://github.com/ricardodantas/sbx-tools/blob/main/docs/1password-mcp.md)
on GitHub.
