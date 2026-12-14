# Plan: 1Password for sandboxed agents (`sbx-tools op-mcp`)

Status: **planned**, nothing built yet. Written 2026-12-14. The user guide
for the finished feature is [1password-mcp.md](1password-mcp.md); this page
is how we get there.

## Goal

An agent in a sandbox can use 1Password, through a **service account
only**, while the service account token never enters the sandbox:

- read secrets by `op://` reference, and the variables of the 1Password
  Environments the service account can see;
- list the vaults and items it may use (names and field labels, never
  values);
- when you allow it, create and update items in vaults you pick, including
  items whose password 1Password generates and the agent never sees.

## Non-goals

- **Creating 1Password Environments.** 1Password only lets the desktop app
  (or its own Environments MCP server, which runs through the desktop app
  and asks you to approve each action) create Environments; a service
  account can read them, not create them. A separate, opt-in desktop route
  is phase 5, outside the service-account rule.
- **Using your own 1Password account.** The server never signs in as you
  and never uses the desktop app integration for its work.
- **`op` inside the sandbox.** That needs the token in the sandbox (`op`
  decrypts vault data locally, so sbx's credential proxy can't stand in for
  it). It may come later as an opt-in `op` kit; see D-OP5.
- **Deleting anything.** No tool deletes items, fields, vaults or
  Environments.

## How it fits sbx

```text
 host                                              sandbox
 ┌────────────────────────────────────────┐        ┌─────────────────────┐
 │ sbx-tools op-mcp  (stdio MCP server)   │        │ claude / omp / agy  │
 │   token: read once at start from       │ <────> │   MCP_GATEWAY_URL   │
 │   --token-ref / --token-file / env     │  sbx   │   tools: op_*       │
 │   runs: op ... (service account only)  │  MCP   │                     │
 │   audit log: ~/.cache/sbx-tools/op-mcp │ gateway│  never sees the     │
 └────────────────────────────────────────┘        │  token              │
                  │                                └─────────────────────┘
                  ▼
          1Password (service account)
```

sbx already gives us the pieces (checked with sbx v0.56):

- `sbx mcp add NAME --command CMD --args ...` registers a **local stdio
  server that runs on the host** with your permissions; sandboxes reach it
  through sbx's MCP gateway (`MCP_GATEWAY_URL`), and only the sandboxes you
  attach it to: `--static-mcp NAME` at create, or `sbx mcp load NAME
  --sandbox SANDBOX`.
- `sbx-tools mcp` (delegation, plan D11) is the same shape: hand-written
  JSON-RPC over stdio in `cli/src/mcp.rs`. The new server reuses its
  plumbing.
- sbx's gateway drops a tool call after about 50 seconds. Every `op` call
  here is short; each tool gets a 30-second limit.

## Decisions

| # | Question | Decision |
| --- | --- | --- |
| D-OP1 | Where the token lives | On the host, in the server's memory only. Read once at start from, in order: `--token-ref op://...` (resolved with your own `op` on the host, so it may ask for Touch ID once), `--token-file PATH` (must be mode 0600), or `OP_SERVICE_ACCOUNT_TOKEN` in the server's environment. Never written to disk by sbx-tools, never logged, never sent to the sandbox. |
| D-OP2 | Which account `op` uses | Only the service account. Every `op` child gets a cleaned environment: `OP_SERVICE_ACCOUNT_TOKEN` set, every `OP_SESSION_*`, `OP_ACCOUNT`, `OP_CONNECT_*` removed, `OP_BIOMETRIC_UNLOCK_ENABLED=false`, and a private `OP_CONFIG_DIR` under the cache (mode 0700), so the desktop app integration and your sessions can't be used. At start, `op whoami --format json` must report a service account, or the server exits. |
| D-OP3 | Scope | The service account's own vault grants are the hard limit. `--vault NAME` (repeatable) narrows it further for one registration; with no `--vault`, every vault the service account sees is allowed. Vaults match by name or ID. Register several servers with different `--vault`s (`1password-web`, `1password-infra`) and attach each to the sandboxes that need it. |
| D-OP4 | Writes | Off by default. `--allow-write` turns on `op_create_item` and `op_update_item`, only in vaults given with `--write-vault NAME` (repeatable), which must also be allowed by `--vault`. The service account needs `write_items` there too. No delete tool. |
| D-OP5 | `op` in the sandbox (token inside) | Not now. If wanted later: a mixin kit `ghcr.io/ricardodantas/sbx-tools/op` with the `op` binary and the 1Password hosts in its network policy, and `sbx-tools run --op-token-ref op://...` staging the token into `/run/host-auth` for `sbx-launch` to export. Documented as "the agent can read the token". |
| D-OP6 | Environments | Read only, through `op environment read` (1Password CLI beta, 2.33.0-beta.02 or later). `--op-bin PATH` points at a beta `op` if the stable one on `PATH` lacks it; the tool reports "needs the 1Password CLI beta" otherwise. Creating Environments is phase 5 (opt-in, desktop app). |
| D-OP7 | Secrets the agent never needs to see | `op_create_item` with `generate_password: true` lets 1Password generate the value and returns only the item's `op://` reference, so the agent can wire it into config (`op run`, `.env` with references) without reading it. |
| D-OP8 | Audit | Every tool call appends one JSON line to `~/.cache/sbx-tools/op-mcp/audit.log` (mode 0600): time, server name, tool, vault, item, field or reference, result (ok / denied / error). Never a secret value. |
| D-OP9 | Command and tool names | Command `sbx-tools op-mcp`; register it as `1password`. Tools are prefixed `op_` so they don't clash with other servers behind the same gateway. |

## Tools

All return MCP `text` content; errors set `isError: true` with a message
the agent can act on.

| Tool | Arguments | Returns | Needs |
| --- | --- | --- | --- |
| `op_list_vaults` | none | allowed vaults: name, ID | read |
| `op_list_items` | `vault`, optional `tag`, `category` | title, ID, category, tags, field labels and types (no values) | read |
| `op_read_secret` | `references`: 1 to 20 `op://vault/item[/section]/field` | each reference with its value, or an error per reference | read |
| `op_read_environment` | `environment_id` | `NAME=value` lines | read, CLI beta |
| `op_create_item` | `vault`, `title`, `category` (`api_credential`, `password`, `login`, `secure_note`), `fields` (label, value, `concealed` or `text`), optional `tags`, `generate_password` | the item's ID and an `op://` reference per field (values not echoed) | `--allow-write`, write vault |
| `op_update_item` | `reference` (`op://vault/item/field`), `value` or `generate_password` | the reference | `--allow-write`, write vault |

Validation, before any `op` call: references parse as `op://` with 3 or 4
segments of `[A-Za-z0-9 ._-]`, no `?` query options except `attribute=otp`;
the vault is allowed; titles and labels are at most 200 characters; at
most 50 fields per item; values at most 10 KiB. Item values go to `op`
through a JSON template on stdin (`op item create --template -`), never on
the command line, so they can't show up in `ps`.

## Options

```text
sbx-tools op-mcp [--token-ref op://...] [--token-file PATH]
                 [--vault NAME]... [--allow-write --write-vault NAME...]
                 [--op-bin PATH] [--name NAME]
```

`--name` labels the audit log lines when several registrations run.

## Phases

### Phase 0: probes (answer before writing the server)

- [ ] **0.1** Does a `sbx mcp add --command` server inherit the host
  environment of `sbx`'s daemon, or start with an empty one? Decides
  whether `OP_SERVICE_ACCOUNT_TOKEN` in the environment is a usable source
  or only `--token-ref`/`--token-file`.
- [ ] **0.2** When does the gateway start a local server: once, or per
  sandbox that connects? Decides how often `--token-ref` asks for Touch ID,
  and whether the token is cached for the server's lifetime.
- [ ] **0.3** `op` with only `OP_SERVICE_ACCOUNT_TOKEN`, a fresh
  `OP_CONFIG_DIR` and the session variables removed: `whoami`, `vault
  list`, `item list`, `read`, `item create --template -` all work, and
  nothing touches `~/.config/op`.
- [ ] **0.4** `op environment read` with a service account on the CLI
  beta: output format, and whether a list command exists.

### Phase 1: read-only server

- [ ] **1.1** `cli/src/op_mcp.rs`: shared JSON-RPC plumbing factored out of
  `mcp.rs` (initialize, tools/list, tools/call, protocol versions) into
  `mcp_common.rs`, used by both servers.
- [ ] **1.2** Token loading (D-OP1), cleaned `op` environment and private
  config dir (D-OP2), the service-account check at start.
- [ ] **1.3** `op_list_vaults`, `op_list_items`, `op_read_secret` with the
  vault allowlist (D-OP3) and validation; the audit log (D-OP8).
- [ ] **1.4** `tests/sbx-tools-op-mcp.test.sh` with a fake `op` that
  records its arguments and environment: the token reaches `op` and
  nothing else (not argv, not the audit log, not a reply), session
  variables are stripped, a non-service-account `whoami` stops the server,
  a vault outside `--vault` is denied without calling `op`, malformed
  references are rejected. Rust unit tests for reference parsing.

### Phase 2: writes

- [ ] **2.1** `op_create_item` and `op_update_item` behind `--allow-write`
  and `--write-vault` (D-OP4), values through a stdin template,
  `generate_password` returning references only (D-OP7).
- [ ] **2.2** Tests: writes refused without the flags or outside a write
  vault; values never in argv; a generated password never in the reply.

### Phase 3: Environments

- [ ] **3.1** `op_read_environment` through `--op-bin` (D-OP6), with a
  clear error on a stable CLI. Test with a fake beta `op`.

### Phase 4: end to end, docs, release

- [ ] **4.1** Live run: a test vault and a 1-day service account;
  register with `sbx mcp add 1password ...`; in a `claude` sandbox and an
  `omp` sandbox, list, read, create (generated), update; confirm the token
  appears nowhere in the sandbox (`grep` its prefix across `/`, the
  environment and the agent's transcript) and the audit log has no values.
  Revoke the service account afterwards.
- [ ] **4.2** Docs: [1password-mcp.md](1password-mcp.md) loses its
  "planned" banner and matches what shipped; README section; the agent
  skill (`skills/sbx-tools/SKILL.md`) gains the tools; AGENTS.md points
  at `cli/src/op_mcp.rs`; this plan gets results per box.
- [ ] **4.3** Release as the next CLI minor version.

### Phase 5 (optional, later): create Environments through the desktop app

- [ ] **5.1** Probe: register 1Password's own Environments MCP server
  (`sbx mcp add 1password-env --command 1password-mcp`) and check that its
  approval prompts on the Mac work through sbx's gateway. If they do,
  document it as a separate opt-in that uses your account with per-action
  approval, outside the service-account rule.

## Risks

- **Values reach the model.** Whatever `op_read_secret` returns is in the
  agent's context, and so with the model provider. The guide says to give
  the service account only what the agent's job needs, and to prefer
  references (`op run`, `generate_password`) over reading values.
- **A sandbox can ask for anything the registration allows.** The gateway
  doesn't tell a stdio server which sandbox is calling, so per-sandbox
  limits come from separate registrations (D-OP3), attached only where
  needed.
- **Prompt injection.** Text in a repo or web page could steer an agent to
  read a secret and send it somewhere. The sandbox network policy limits
  where it can send it; read-only, narrow vaults and the audit log limit
  the damage and show what happened.
- **The 1Password CLI beta** may change `op environment` output; phase 3
  keeps the parsing in one function with a test.
