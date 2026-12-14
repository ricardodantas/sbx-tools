# Plan: 1Password for sandboxed agents (`sbx-tools op-mcp`)

Status: **built** (CLI 1.6.0); since CLI 1.7.0 **no tool returns a secret
value** (D-OP11, phase 6), and since 1.8.0 `sbx-tools op-mcp add`
registers it (phase 7); phase 9 adds `op_create_vault` for service
accounts that may create vaults (D-OP12); since 1.13.0 writes follow the
service account's own permissions, with no write flags (D-OP13, phase 10). Written and carried out on 2026-12-14. The user guide is
[1password-mcp.md](1password-mcp.md); this page is the design and what each
phase found.

## Goal

An agent in a sandbox can use 1Password, through a **service account
only**, while the service account token never enters the sandbox:

- find secrets: the vaults, items, fields and `op://` references it may
  use, and the 1Password Environments and their variable names;
- **never see a secret value.** No tool returns one (D-OP11);
- create and update whatever the service account may write (D-OP13):
  items in vaults where it has `write_items`, including items whose
  password the server generates and the agent never sees; variables in
  Environments it may write; new Environments;
- when the service account may create vaults (`--can-create-vaults`),
  create a new vault and store items in it (D-OP12, phase 9).

## Non-goals

- **Using your own 1Password account.** The server never signs in as you
  and never uses the desktop app integration for its work.
- **`op` inside the sandbox.** That needs the token in the sandbox (`op`
  decrypts vault data locally, so sbx's credential proxy can't stand in for
  it), and it would hand values to the agent; see D-OP5 and D-OP11.
- **Deleting anything.** No tool deletes items, fields, vaults,
  Environments or their variables.
- **Reading values.** Removed in 1.7.0 (D-OP11), with no flag to bring it
  back. A secret is used by its reference, resolved outside the sandbox.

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
| D-OP1 | Where the token lives | On the host, in the server's memory only. Read once at start from, in order: `--token-ref op://...` (resolved with your own `op` on the host, with `OP_SERVICE_ACCOUNT_TOKEN` removed from its environment so it uses your account; sbx starts one server per sandbox, so this can ask you to unlock 1Password once per sandbox), `--token-file PATH` (must be mode 0600), or `OP_SERVICE_ACCOUNT_TOKEN` in the server's environment (probe 0.1: that is the sbx daemon's environment from when it started, not the shell that ran `sbx mcp add`, so it's the fallback, not the recommended way). Since CLI 1.8.2, at the user's request, `add` accepts it too (phase 7.4): with neither flag it checks the variable in its own environment and registers no token flag. Never written to disk by sbx-tools, never logged, never sent to the sandbox. |
| D-OP2 | Which account `op` uses | Only the service account. Every `op` child gets a cleaned environment: `OP_SERVICE_ACCOUNT_TOKEN` set, every `OP_SESSION_*`, `OP_ACCOUNT`, `OP_CONNECT_*` removed, `OP_BIOMETRIC_UNLOCK_ENABLED=false`, and a private `OP_CONFIG_DIR` under the cache (mode 0700), so the desktop app integration and your sessions can't be used. At start, `op whoami --format json` must report a service account, or the server exits. |
| D-OP3 | Scope | The service account's own vault grants are the hard limit. `--vault NAME` (repeatable) narrows it further for one registration; with no `--vault`, every vault the service account sees is allowed. Vaults match by name or ID. Register several servers with different `--vault`s (`1password-web`, `1password-infra`) and attach each to the sandboxes that need it. |
| D-OP4 | Writes | **Replaced by D-OP13 in 1.13.0.** Until then: off by default. `--allow-write` turns on `op_create_item` and `op_update_item`, only in vaults given with `--write-vault NAME` (repeatable), which must also be allowed by `--vault`. The service account needs `write_items` there too. No delete tool. The one exception, a vault the agent creates, is D-OP12. |
| D-OP5 | `op` in the sandbox (token inside) | No. It would put the token, and every value `op` resolves, where the agent can read them, which D-OP11 rules out. (The earlier idea, a mixin kit with `op` and the token staged into `/run/host-auth`, is dropped.) |
| D-OP6 | Environments | Through the 1Password CLI beta (probe 0.4: 2.45.0-beta.02 has `op environment list/get/create/edit` and `op environment secret list/get/create/edit/delete`; `op environment read` is deprecated). Since 1.13.0 the write part below is replaced by D-OP13: no write flags, the service account's per-Environment access decides. `--op-bin PATH` points at a beta `op` if the one on `PATH` lacks `op environment`; the Environment tools then say "needs the 1Password CLI beta". Reading is on by default; `--environment NAME` (repeatable, name or ID, resolved to IDs at start since phase 8) narrows which ones. Writes need `--allow-write` plus `--write-environment NAME` (repeatable) for setting variables, or `--allow-create-environment` to create new ones, which the server may then also write to. Variable values go to `op` as piped JSON (`... secret create NAME - `), never on the command line. |
| D-OP7 | Secrets the agent never needs to see | `generate: true` on a field or variable makes the server generate a 32-character random value (letters and digits, from the OS random source) and return only where it went (an `op://` reference, or the Environment and variable name), so the agent can wire it into config (`op run`, `.env` with references) without reading it. Generated on the server rather than with `op --generate-password`, which only fills the password field of Login and Password items. |
| D-OP8 | Audit | Every tool call appends one JSON line to `~/.cache/sbx-tools/op-mcp/audit.log` (mode 0600): time, server name, tool, vault, item, field or reference, result (ok / denied / error). Never a secret value. |
| D-OP10 | Which sandboxes reach the server (found in 4.2) | sbx decides, and the server can't check: sbx passes a stdio server no sandbox identity (no variable, no `_meta`, `clientInfo` is `docker-sbx`). A sandbox created with `--static-mcp` gets exactly that set (plus `sbx mcp load`); one created without it, the default, gets sbx's dynamic `mcp-find`/`mcp-add` tools and its agent can add **any** registered server, this one included (tested: a default `shell` sandbox found and added a probe server and called its tool; a `--static-mcp none` sandbox had neither tool). sbx has no setting to hide a server. So the guide says to treat the service account's grants as readable by every sandbox without a fixed set, and to give other sandboxes `--static-mcp`. A per-sandbox check would need sbx to pass the caller's identity to stdio servers, as `--sandbox-identity-headers` does for `--url` servers. |
| D-OP11 | Secret values (asked for after 1.6.0: "we never want to reveal the values of the secrets") | **Never returned to the agent**, with no opt-in. `op_read_secret` and `op_read_environment` are gone; `op_describe_environment` lists variable names only (`secret list` without `--reveal`, which still shows unconcealed values, so only names leave). `op`'s error text is the one remaining channel: each write tool scrubs the values it handled (given, generated, and for `op_update_item` every string in the item, nested ones such as password history, the TOTP code and SSH formats included) and every error is scrubbed of the whole token, then cut once to 500 characters, with a start of the token (8 or more characters) left at the cut hidden too (phase 8). A secret is used by putting its `op://` reference in config for `op run` / `op inject` outside the sandbox. sbx's own route, `sbx secret set-custom --ref` (a placeholder in the sandbox, the value put into request headers by sbx's proxy), would let sandboxed code use a secret without seeing it, but it didn't swap anything in the phase 6 test on sbx v0.56.0, so neither the server nor the guide sends agents there yet. |
| D-OP12 | Vaults the agent creates (asked for after 1.10.0) | Since 1.13.0 (D-OP13) a created vault only joins the allowlist; its writability is no longer a special case. **On by default, with no flag**: `op_create_vault` is always listed, and the service account's own `--can-create-vaults` permission decides whether it works. This changes D-OP4's "writes off by default" only for creating a vault and writing items into it, because 1Password already gates that per token: a service account created without `--can-create-vaults` can't create a vault, and one created with it gets access to each vault it makes, so its own grant is the limit, as D-OP3 says. A vault this server process creates joins its read allowlist and its write list by the ID `op vault create` returned, with or without `--allow-write`; existing vaults keep D-OP4 (read-only unless `--allow-write --write-vault`). So the item tools are always listed and check the vault on each call. The name must not match a vault the service account sees (by name or ID, on a fresh `op vault list`), and an ID `op` returns that was already a vault is refused, so creating can never reach an existing vault. The name follows the other name rules (200 characters, no leading `-`, no control characters) and goes after `--`; `description` and `icon` (op's keyword list) are optional; `--allow-admins-to-manage` is never passed. Returns the name and ID only (D-OP11). A refusal by 1Password (403, "Forbidden", "permission", "not authorized") becomes "this service account token has no permission to create vaults", with `op`'s scrubbed text after it; other errors pass through scrubbed. The allowance lasts as long as that server process, like a created Environment (D-OP6). No delete tool. |
| D-OP13 | Writes follow the service account (asked for after 1.12.0; replaces D-OP4 and the write flags of D-OP6) | **Agents may do whatever the service account token may do, except delete.** The write tools (`op_create_item`, `op_update_item`, `op_create_vault`, `op_create_environment`, `op_set_environment_variable`) are always listed, with no flag; 1Password's grants on the service account decide each write, as D-OP3 already made them the hard limit for reads. `--vault` and `--environment` still narrow what agents see and use, writes included, checked before any `op` call. A write 1Password refuses for lack of permission (`Permission`, `403`, `Forbidden`, `not authorized`) comes back as "the service account can't write to vault X" (or Environment X, or "can't create Environments"), followed by `op`'s text scrubbed of the call's values (`hide`), then of the token and cut (D-OP11). `op_list_vaults` marks `[write]` the vaults `op vault list --permission write_items` returned at start, and the vaults this process created; Environments get no mark, as 1Password has no such list. Environments: 1Password's docs for `op environment` say a service account "can only use the Environments you grant them access to, and need[s] write access to an Environment to manage its secrets", and "can only edit or delete Environments it created" (1password.dev, *Manage Environments* and *Programmatically access Environments*, read on 2026-12-14), so per-Environment write access is 1Password's to enforce and `--write-environment` and `--allow-create-environment` went too. Creating an Environment has no permission of its own: in phase 4.1 a service account with read-only grants created one. The docs call that out as the one thing a read-only service account can still write; leaving the CLI beta out turns the Environment tools off. The old flags (`--allow-write`, `--write-vault`, `--write-environment`, `--allow-create-environment`) stay accepted as hidden no-ops on the server and on `add`, so stored registrations still start; each prints one line on stderr naming the ones given; `add` registers none of them, and keeps a `--write-vault` (`--write-environment`) beside a `--vault` (`--environment`) list as an allowed one, as before. No delete tool. The audit log records every write, refused ones too. |
| D-OP9 | Command and tool names | Command `sbx-tools op-mcp`; register it as `1password`. Tools are prefixed `op_` so they don't clash with other servers behind the same gateway. |

## Tools

All return MCP `text` content; errors set `isError: true` with a message
the agent can act on. **None returns a secret value** (D-OP11): errors are
scrubbed of the values the call handled and of the token. 1.6.0 also had
`op_read_secret` and `op_read_environment`; 1.7.0 removed them.

| Tool | Arguments | Returns | Needs |
| --- | --- | --- | --- |
| `op_list_vaults` | none | allowed vaults: name, ID, `[write]` where the service account may write items | read |
| `op_list_items` | `vault`, optional `tag`, `category` | title, ID, category and tags (no values) | read |
| `op_describe_item` | `vault`, `item` | the item's fields: label, type, section and `op://` reference (no values) | read |
| `op_list_environments` | none | allowed Environments: name, ID | read, CLI beta |
| `op_describe_environment` | `environment` (name or ID) | its variable names (no values) | read, CLI beta |
| `op_create_item` | `vault`, `title`, `category` (`api_credential`, `password`, `login`, `secure_note`), `fields` (label, `value` or `generate`, `concealed` or `text`), optional `tags` | the item's ID and an `op://` reference per field (values not echoed) | the service account's `write_items` there (D-OP13) |
| `op_update_item` | `reference` (`op://vault/item/field`), `value` or `generate` | the reference | the service account's `write_items` there (D-OP13) |
| `op_create_vault` | `name`, optional `description`, `icon` | its name and ID | the service account's `--can-create-vaults` (D-OP12); no flag |
| `op_create_environment` | `name` | its name and ID | CLI beta; 1Password decides (D-OP13) |
| `op_set_environment_variable` | `environment`, `name` (`[A-Z_][A-Z0-9_]*`), `value` or `generate`, optional `concealed` (default true) | the Environment and variable name (value not echoed) | the service account's write access to it, CLI beta (D-OP13) |

Validation, before any `op` call: references parse as `op://` with 3 or 4
segments of `[A-Za-z0-9 ._-]`, no `?` query options except `attribute=otp`;
the vault is allowed; titles, labels, item selectors, tags and categories
are at most 200 characters and don't start with `-`; at most 50 fields per
item; values at most 10 KiB; a value to store that holds an `op://`
reference names an allowed vault. After `op item get`, the item's
`vault.id` must be the allowed vault asked for (phase 8). Values never go on the
command line, so they can't show up in `ps`: `op item create` reads its
JSON template on stdin (`op item create --vault V -`); `op item edit`
refuses a template and stdin together, so the server writes the edited
item JSON into a named pipe in its private config dir and passes that as
`--template` (probe 0.3); Environment variables go as piped JSON.

## Options

```text
sbx-tools op-mcp [--token-ref op://...] [--token-file PATH]
                 [--vault NAME]... [--environment NAME]...
                 [--op-bin PATH] [--name NAME]
```

`--name` labels the audit log lines when several registrations run.
Before 1.13.0 there were also write flags; they are accepted and ignored
now (D-OP13).

## Phases

### Phase 0: probes (answer before writing the server)

- [x] **0.1** Does a `sbx mcp add --command` server inherit the host
  environment of `sbx`'s daemon, or start with an empty one? Decides
  whether `OP_SERVICE_ACCOUNT_TOKEN` in the environment is a usable source
  or only `--token-ref`/`--token-file`.
  *Result:* it inherits the **daemon's** environment (53 variables, cwd
  `$HOME`, parent the `sbx` daemon), not the environment of the `sbx mcp
  add` call: a variable set only on that call was missing. So the
  environment works only if it held the token when the daemon started;
  `--token-ref` and `--token-file` are the documented sources. The daemon
  can also carry `OP_SERVICE_ACCOUNT_TOKEN`/`OP_SESSION_*` from your shell,
  which is why D-OP2 cleans the environment of every `op` child.
- [x] **0.2** When does the gateway start a local server: once, or per
  sandbox that connects? Decides how often `--token-ref` asks to unlock 1Password,
  and whether the token is cached for the server's lifetime.
  *Result:* not on `sbx mcp add`; one process per sandbox, started at that
  sandbox's first connection and reused for its later ones (two sandboxes,
  two PIDs; the first sandbox reconnecting got its old PID). The token is
  read once per process, so `--token-ref` can ask to unlock 1Password once per
  sandbox.
- [x] **0.3** `op` with only `OP_SERVICE_ACCOUNT_TOKEN`, a fresh
  `OP_CONFIG_DIR` and the session variables removed: `whoami`, `vault
  list`, `item list`, `read`, `item create --template -` all work, and
  nothing touches `~/.config/op`.
  *Result:* with `env -i`, only the token, a 0700 `OP_CONFIG_DIR` and a
  throwaway `HOME` (op 2.41.1): `whoami` says `SERVICE_ACCOUNT`, `vault
  list`, `item list` and `read` work; `item create --vault V -` takes the
  template on stdin (checked with `--dry-run`, which wrote nothing); `op`
  wrote only `config` and `op-daemon.sock` into the config dir and nothing
  into `HOME`. `op item edit` refuses `--template /dev/stdin` with piped
  input ("cannot edit an item from template and stdin at the same time");
  a named pipe as `--template` works (dry run, item version unchanged).
  `op` prints "Using configuration at non-standard location" on stderr
  with a custom config dir; the server ignores it.
- [x] **0.4** `op environment read` with a service account on the CLI
  beta: output format, and whether a list command exists.
  *Result:* the stable CLI (2.41.1) has no `op environment`; the beta
  (2.45.0-beta.02) has `list`, `get`, `create`, `edit`, `delete`, `read`
  (deprecated in favour of `secret list`) and `secret
  list/get/create/edit/delete`. With the service account, `environment
  list --format json` gives `[{id, name, ...}]` (8 Environments here) and
  `secret list ENV --format json` gives `[{name, value, concealed}]`, with
  concealed values masked unless `--reveal`. `secret create/edit` take
  the value as piped JSON (`{"value": ...}` with `-`). This widens D-OP6:
  Environments can be created and written through the service account,
  not only read.

### Phase 1: read-only server

- [x] **1.1** `cli/src/op_mcp.rs`: shared JSON-RPC plumbing factored out of
  `mcp.rs` (initialize, tools/list, tools/call, protocol versions) into
  `mcp_common.rs`, used by both servers.
  *Result:* `cli/src/mcp_common.rs` holds the stdio loop, initialize, `text()` and the cache dir behind a `Handler` trait (`instructions`, `tools`, `call_tool`, `runs_in_background`); `mcp.rs` implements it with `delegation_result` in the background, its 8 shell tests unchanged and green; the protocol test moved to `mcp_common`.
- [x] **1.2** Token loading (D-OP1), cleaned `op` environment and private
  config dir (D-OP2), the service-account check at start.
  *Result:* `load_token` takes `--token-ref` (your `op read --no-newline`, with `OP_SERVICE_ACCOUNT_TOKEN` and `OP_CONNECT_*` removed, 120-second limit for the 1Password unlock prompt), `--token-file` (refused unless mode 0600) or the environment. Every `op` child gets `env_clear` plus the token, `OP_CONFIG_DIR` = `HOME` = `~/.cache/sbx-tools/op-mcp/run-<pid>` (0700, removed on exit), `OP_BIOMETRIC_UNLOCK_ENABLED=false`, `PATH` and `TMPDIR`; 30-second limit per call. Start-up runs `whoami` and stops unless it says `SERVICE_ACCOUNT`, then resolves `--vault` and `--write-vault` against `vault list`, stopping on a name it can't see. The CLI exits 2 on these errors.
- [x] **1.3** `op_list_vaults`, `op_list_items`, `op_read_secret` with the
  vault allowlist (D-OP3) and validation; the audit log (D-OP8).
  *Result (`op_read_secret` / `op_read_environment` removed in 6.1):* `op_list_vaults`, `op_list_items` (title, ID, category, tags), a new `op_describe_item` (labels, types, sections and `op://` references, no values; listing fields for every item would have meant fetching every item's values) and `op_read_secret` (1 to 20 references, all checked before any is read, read in parallel, each rewritten to `op://<vault ID>/...` so a name can't resolve to another vault). Refusals are `denied`, `op` failures `error`; each call appends `{ts, server, tool, vault/item/references/..., result}` to `audit.log` (0600), field labels but never values. Smoke test against real 1Password with the beta `op`: vault, 32 items, a field list, a 93-character secret, 8 Environments and one variable read; `op://Private/...` denied.
- [x] **1.4** `tests/sbx-tools-op-mcp.test.sh` with a fake `op` that
  records its arguments and environment: the token reaches `op` and
  nothing else (not argv, not the audit log, not a reply), session
  variables are stripped, a non-service-account `whoami` stops the server,
  a vault outside `--vault` is denied without calling `op`, malformed
  references are rejected. Rust unit tests for reference parsing.
  *Result:* `tests/sbx-tools-op-mcp.test.sh`, 19 tests with a fake `op` (the server clears `op`'s environment, so the fake has its test dir baked in): token only in `op`'s environment, session variables gone, `HOME` = config dir, run dir removed, audit log 0600; `--token-ref` read runs without the service account; `--token-file` mode check; non-service account and unknown `--vault` stop the server; vault outside the list denied with no `op read`; malformed references; vault ID pinning; no values in list/describe output. Rust unit tests: reference parsing and rejection, values and generation, names, template fields, stderr cleanup.

### Phase 2: writes

- [x] **2.1** `op_create_item` and `op_update_item` behind `--allow-write`
  and `--write-vault` (D-OP4), values through a stdin template (create)
  or a named pipe (edit), `generate` returning references only (D-OP7).
  *Result:* Category templates come from `op item template get` (built-in fields filled by ID or label, others added as custom fields, `CONCEALED` unless `concealed: false`); create pipes the template to `op item create --vault ID -`; update fetches the item JSON (which holds real values, checked: a 93-character credential came back), changes the one matching field (refusing none or several) and hands it to `op item edit --template` through a `mkfifo` pipe in the run dir. `generate: true` makes 32 letters and digits from `/dev/urandom` with rejection sampling. Write tools are listed only when turned on.
- [x] **2.2** Tests: writes refused without the flags or outside a write
  vault; values never in argv; a generated value never in the reply.
  *Result:* In the 19: write flags need each other (`--allow-write` alone, `--write-vault` alone, a write vault outside `--vault`); writes refused without flags or outside a write vault; given and generated values only on stdin or in the pipe, never in argv, replies or the audit log; the pipe is removed afterwards.

### Phase 3: Environments

- [x] **3.1** `op_list_environments` and `op_read_environment` through
  `--op-bin` (D-OP6), with `--environment` narrowing and a clear error on a
  CLI without `op environment`.
  *Result (`op_read_secret` / `op_read_environment` removed in 6.1):* `op_list_environments` and `op_read_environment` (`secret list ID --reveal --format json`, optional `names`), narrowed by `--environment`; "unknown command" from `op` becomes "need the 1Password CLI beta ... --op-bin". Tested with the fake and against real 1Password with the beta.
- [x] **3.2** `op_create_environment` and `op_set_environment_variable`
  behind `--allow-write` with `--allow-create-environment` /
  `--write-environment`, values as piped JSON, `generate` supported.
  *Result:* `op_create_environment` (`--allow-write --allow-create-environment`; an Environment it creates is readable and writable by that server process) and `op_set_environment_variable` (`--write-environment`; `secret list` decides `create` or `edit`, the value goes as `{"value": ...}` on stdin, names must match `[A-Za-z_][A-Za-z0-9_]*`).
- [x] **3.3** Tests with a fake beta `op`: reads, the narrowing, writes
  refused without the flags, values never in argv, a stable `op` gives the
  "needs the beta" error.
  *Result:* In the 19: reads and narrowing, the stable-CLI error, write flags, a created Environment becoming writable, `--help` refused as a name, values only on stdin.

### Phase 4: end to end, docs, release

- [x] **4.1** Live run: a test vault and a 1-day service account;
  register with `sbx mcp add 1password ...`; in a `claude` sandbox and an
  `omp` sandbox, list, read, create (generated), update; confirm the token
  appears nowhere in the sandbox (`grep` its prefix across `/`, the
  environment and the agent's transcript) and the audit log has no values.
  Revoke the service account afterwards.
  *Result:* run on the maintainer's macOS host with the service account already there (read access to two vaults, no `write_items`; chosen over a new vault and service account), the debug build and the CLI beta, registered with `sbx mcp add` and attached with `--static-mcp`. **claude sandbox**, every tool through the gateway (sbx adds its own `code-mode` and `mcp-exec` tools; successful replies come back without `isError`): vault list, field list, a 93-character secret, an Environment **created by the service account**, a variable added, a generated variable added, the first changed, read back; a vault outside `--vault` denied. `op_create_item` failed with 1Password's "Permission (101)" because the account can't write items, which led to the start-up check against `op vault list --permission write_items` (the server now refuses such a `--write-vault` with the fix in the message; the live server did). So item create and update are covered by the fake `op` and the real-`op` dry runs of 0.3, not by a live write. **omp sandbox** (re-registered read-only plus `--allow-create-environment`): write tools hidden, reads fine, writing to the Environment the other sandbox's server created denied, an unlisted tool rejected by the gateway. Re-registering a server under the same name revokes it in sandboxes that had it ("backend registration changed or was revoked") until `sbx mcp unload`/`load`; the guide says so. **A real agent**: `claude -p` in the sandbox answered "Only one vault is available, `<vault>`, and it holds 32 items" (vault name replaced here) from two tool calls, both in the audit log. **No token in a sandbox**: no `ops_ey` in either sandbox's environment, in any `/proc/*/environ`, or in any file (the only hit was the search script). The audit log held 20 entries, keys only names and references, no value. Removing the sandboxes stopped both server processes and their run dirs went with them. Cleaned up: the test Environment deleted (no item had been created), sandboxes, registration, audit log, scratch files. No service account was created, so none to revoke.
- [x] **4.2** Docs: [1password-mcp.md](1password-mcp.md) loses its
  "planned" banner and matches what shipped; README section; the agent
  skill (`skills/sbx-tools/SKILL.md`) gains the tools; AGENTS.md points
  at `cli/src/op_mcp.rs`; this plan gets results per box.
  *Result:* the guide lost its "planned" banner and now matches the code:
  `op_describe_item`, `generate` instead of `generate_password`, the
  Environment tools and flags, the start-up checks, the CLI beta, the
  registration-revoked fix. It gained a "Who can use it" section after a
  last probe found sandboxes without `--static-mcp` can add any registered
  server (D-OP10, now also in Risks). The README has a "1Password for
  agents" section, a bullet and the CLI row; `cli/README.md` a command row;
  the skill a section with the tools and the warning; AGENTS.md a pointer
  to `op_mcp.rs`, `mcp_common.rs`, this plan and the test file; the docs
  index and `docs/plan.md` link here as built. Crate description mentions
  1Password. Relative links and anchors in the changed docs checked.
- [x] **4.3** Release as the next CLI minor version.
  *Result:* released as CLI **1.6.0** (`cli-v1.6.0`): GitHub release with
  4 platform builds, crates.io and the Homebrew tap, all from
  `cli-release.yml`. The first run failed its test job because the audit-log
  mode check tried macOS `stat -f` first, which on Linux succeeds with
  filesystem status; the test now tries GNU `stat -c` first, and the second
  run passed every job.

### Phase 5: is the desktop-app route still needed?

- [x] **5.1** The first version of this plan routed Environment creation
  through 1Password's own desktop-app MCP server, because the docs only
  showed the desktop app creating Environments. Probe 0.4 found the CLI
  beta does it. Once the live run (4.1) confirms a service account can
  create an Environment and set its variables, drop the desktop route and
  say why; if it can't, register 1Password's server
  (`sbx mcp add 1password-env --command 1password-mcp`), check its
  approval prompts work through sbx's gateway, and document it as a
  separate opt-in.
  *Result:* dropped. The live run (4.1) showed a service account creating an Environment and setting, changing and reading its variables through `op environment` in the CLI beta, so Environments stay inside the service-account rule and 1Password's desktop-app MCP server isn't needed. The non-goal about creating Environments is gone from this plan.

### Phase 6: never return a value (CLI 1.7.0)

- [x] **6.1** Remove every tool that returns a value: `op_read_secret`,
  `op_read_environment`; add `op_describe_environment` (names only).
  *Result:* gone from `tools/list` with any flags; calling them gives
  "unknown tool"; `op read` and `--reveal` are never run.
  `test_no_tool_returns_a_value` checks every tool's output, the audit log
  and stderr against every value the fake `op` holds.
- [x] **6.2** Keep values out of error text. *Result:* `scrub` replaces the
  call's values (longest first) and the token with `[hidden]` and caps the
  text at 500 characters; unit-tested, and `test_errors_never_carry_values`
  makes the fake `op` fail every write and echo its stdin, template and
  token on stderr.
- [x] **6.3** Can sandboxed code use a secret without seeing it, through
  sbx? *Result:* not yet. `sbx secret set-custom --sandbox S --host H --env
  VAR --ref op://...` stores the binding and prints a placeholder, but on
  sbx v0.56.0: the variable isn't set in an existing sandbox (sbx says so:
  "You may need to update environment variable ... to the placeholder
  value"); a global custom secret sets it in new sandboxes; and in five
  variations (1Password and dummy `--command` values, sandbox and global
  scope, a restarted and a new sandbox, `Authorization` and `X-Api-Key`)
  an echo server received the placeholder unchanged: no swap. Requests to
  a host bound to an `op://` reference hung until they timed out. Nothing
  printed a value: the checks compared SHA-256 prefixes. Test secrets,
  sandboxes and policy rules were removed. Recheck on the next sbx release;
  if the swap works, document it as the way to use a secret in a sandbox.
- [x] **6.4** Docs, skill and release as CLI 1.7.0.
  *Result:* the guide, README, `cli/README.md`, the skill and AGENTS.md say
  no tool returns a value and show the reference workflow (`.env.op` with
  `op run` / `op inject` outside the sandbox); D-OP5 now rules out `op` in
  the sandbox. Released as `cli-v1.7.0` (GitHub release, crates.io,
  Homebrew tap) with every job green.

### Phase 7: one command to register (CLI 1.8.0)

Registering meant writing the server's flags as one comma list inside
`sbx mcp add --args`, plus `--allow-write` beside every write flag, and
mistakes only showed when a sandbox first used the server.

- [x] **7.1** `sbx-tools op-mcp add` takes the server's flags as normal
  flags, runs the server's own start-up checks (token, service account,
  vaults, `write_items`) without serving, then runs `sbx mcp add` with the
  `--args` list built for it: CSV-quoted values, `--allow-write` implied by
  any write flag, write vaults added to `--vault`, `--op-bin` and
  `--token-file` made absolute, and `--command` the `sbx-tools` on `PATH`
  (a link that survives upgrades; since 1.14.0, the first one that is the
  running binary, and `sbx-tools mcp refresh`, run by `setup`, registers
  a versioned path again after an upgrade, plan Phase 12). It refuses an existing name unless
  `--replace`; `--dry-run` prints the commands; `--no-check` skips the
  check. `sbx-tools op-mcp` with flags and no subcommand is still the
  server, so existing registrations keep working.
  *Result:* six tests in `tests/sbx-tools-op-mcp.test.sh` with a fake `sbx`
  (check then register; write vault joins the allowed list; CSV quoting;
  no registration when the check fails; existing name and `--replace`; a
  token source is required). The token never reaches the output.
- [x] **7.2** The guide's setup uses `add`, and a new section, "What to ask
  your agent", gives prompts to try. README and skill updated.
- [x] **7.3** Release as CLI 1.8.0.
  *Result:* `cli-v1.8.0` on the GitHub release, crates.io and the Homebrew
  tap, every job green.
- [x] **7.4** At the user's request, `add` takes the token from
  `OP_SERVICE_ACCOUNT_TOKEN` when neither `--token-ref` nor `--token-file`
  is given (the two stay mutually exclusive). An unset or empty variable
  stops it with the three options named. The check runs with the variable;
  the registration carries no token flag, so the server falls back to the
  daemon's environment (probe 0.1), and `add` (and `--dry-run`) ends with a
  note saying the daemon must have been started with the variable set.
  `add` doesn't check the daemon itself: `sbx daemon status` shows no
  process or environment, and reading the daemon's environment would mean
  reading the token. Release as CLI 1.8.2.
  *Result:* four more tests in `tests/sbx-tools-op-mcp.test.sh` (register
  with only the variable, no token in the fake `sbx` argv, output or files
  sbx-tools wrote; missing or empty variable; `--dry-run` without the
  token; a token flag gives no daemon note) plus the two flags excluding
  each other.

### Phase 8: security audit fixes

A security audit of the CLI (commit 0b08a64) left six op-mcp leads to
check against the code, plus hardening notes. All still applied to 1.9.0.

- [x] **8.1** Errors: the write tools scrubbed their values and cut the
  text to 500 characters, and only then was the token scrubbed, so a
  token crossing the cut was not matched and its start reached the agent
  (audit N16). Now `redact` replaces the values and the whole token in the
  full text, and `clip` cuts once, in `call_tool`, then hides a token start
  of 8 or more characters left at the cut.
  *Result:* unit tests, and the error test now runs with an 808-character
  token and checks that no 16-character piece of it reaches the agent.
- [x] **8.2** `op_update_item` scrubbed only `fields[].value` and
  `notesPlain`, though it sends the whole item back to `op` (N17). Now
  every string in the item is scrubbed except metadata keys (`id`,
  `title`, `category`, `type`, `purpose`, `label`, `reference`,
  `strength`, `vault`, `tags`): password history, the current TOTP code,
  SSH key formats and anything `op` adds later. Short values are scrubbed
  too, as before.
  *Result:* the fake `op`'s item now has a password history, an OTP field
  and its code; the error test checks none of them reaches the agent.
- [x] **8.3** `op_describe_item` and `op_update_item` held the item to the
  allowed vault only through `op ... --vault ID` (N6). Whether real `op`
  holds an item ID or a link from another vault to `--vault` is not
  known, and the service account may see more vaults than the
  registration allows (D-OP3). Now the item's `vault.id` must equal the
  allowed vault, or the call is refused before anything is shown or
  edited, without naming the other vault; a selector starting with `-` is
  refused.
  *Result:* the fake `op` returns an item in vault Other for an ID or a
  link; describe and update are denied and no `op item edit` runs.
- [x] **8.4** `op_update_item` sends the whole item back as the edit
  template (N7). A field-level `op item edit` assignment would put the
  value in argv, so the template stays, and the server reads the item
  again right before the edit and writes nothing if its `version` changed.
  This shrinks the window to two `op` runs; it can't close it, and how
  `op item edit --template` treats keys it can't take as input (files,
  password history, passkeys) is still not tested against real `op`.
- [x] **8.5** The reference workflow has whoever runs `op run` / `op
  inject` resolve the references the sandbox wrote, with their own access
  (N5): under your own session, a reference to a vault the server doesn't
  allow resolves too. The server can't see files the agent writes, so the
  guide now says to read sandbox-written references before resolving them
  or to resolve them with the service account token, and to keep `op
  inject` output out of the sandbox-mounted folder. What the server does
  see, a value to store in an item or Environment, is refused when it
  holds a reference to a vault outside the `--vault` list. The
  instructions tell agents to reference only the vaults
  `op_list_vaults` shows. A command that checks a file's references
  against a registration is left for later.
- [x] **8.6** No request budget (N20): every tool call ran 0 to 3 `op`
  children, each spending the service account's quota, and a denied
  Environment still ran `op environment list`. Now each server process
  (one per sandbox) has a token bucket of 30 `op` runs, refilled at 30 a
  minute; past it a call answers "rate limited ... retry in Ns".
  `--environment` and `--write-environment` resolve to IDs at start (an
  unknown one stops the server, as `--vault` does), so allowed and denied
  Environment calls need no list, and the full list (no `--environment`)
  is reused for 30 seconds.
- [x] **8.7** Hardening: tag and category filters go to `op` as
  `--tags=VALUE` / `--categories=VALUE` and can't start with `-`;
  `op_create_item` tags are checked the same way. `concealed` already
  defaulted to true for custom fields and Environment variables. The
  private config folder of a server ended by a signal is removed at the
  next start (a `run-<pid>` whose process is gone); a signal handler would
  need a new dependency.
  *Result:* 9 new or changed cases in `tests/sbx-tools-op-mcp.test.sh`
  (37 in all) and 6 new unit tests; each new case fails on 1.9.0.

### Phase 9: vaults the agent creates (D-OP12)

Asked for after 1.10.0: some service accounts are created with
`op service-account create NAME --can-create-vaults`, and agents should be
able to use that. The first brief put it behind `--allow-create-vault`
plus `--allow-write`, like `--allow-create-environment`; the user then
chose no flag at all, with the token's permission as the only control.

- [x] **9.1** `op_create_vault`. *Result:* always listed. Probe of the
  stable `op` (2.41.1, `--help` and an empty config with no account, so
  nothing reached 1Password): `op vault create <name>` takes
  `--description`, `--icon` (a fixed keyword list) and
  `--allow-admins-to-manage`; it accepts `--` before the name and reads a
  `-x` after it as the name, and joined `--description=-d` as a value. The
  server runs `vault list` (fresh) to refuse an existing name or ID, then
  `vault create --format json [--description=D] [--icon=I] -- NAME`. Both
  count against the 30-a-minute budget. There is no vault cache to clear:
  `--vault` resolves once at start and created vaults are kept in their
  own list. The audit line carries `name`, `description` and `icon`.
- [x] **9.2** Writes into a created vault. *Result:* `op_create_item` and
  `op_update_item` are always listed; the vault check allows a vault this
  process created, and a `--write-vault` only with `--allow-write`. A
  stored value may refer to a created vault (N5 check uses the full
  allowlist). `--allow-write` alone still needs `--write-vault`,
  `--write-environment` or `--allow-create-environment`, since created
  vaults need no flag.
- [x] **9.3** Tests. *Result:* 9 new cases in
  `tests/sbx-tools-op-mcp.test.sh` (46 in all) with a fake `op` that
  creates vault `v3`, lists it from then on, can return an existing ID,
  and can refuse as a service account without `--can-create-vaults` does
  (a 403 that echoes the token): always listed; create then add an item
  with no flags; existing vaults stay read-only and `Other` stays out;
  `--write-vault` still works beside it; existing names and IDs refused
  before `vault create`; flag-like names, bad icons and control
  characters refused; the permission error with the hint and the token
  hidden; another error passed through; `add`'s summary. 3 unit tests for
  the argv, the validation and the error mapping. Not run against real
  1Password: the exact text of a real refusal is a guess, so the hint
  matches several phrasings and anything else is shown as `op` said it.

### Phase 10: writes follow the service account (D-OP13)

Asked for after 1.12.0: the server should let agents do whatever the
service account token may do, with 1Password's permissions as the only
limit on writes, and nothing deleted.

- [x] **10.1** Environments first: does 1Password enforce write access per
  Environment for service accounts? *Result:* yes, by its docs. The
  current *Manage Environments* (CLI) and *Programmatically access
  Environments* pages say a service account needs write access to an
  Environment to manage its secrets and can only edit or delete the
  Environments it created; the older service-account *Get started* page
  still says service accounts "can only be granted read access to
  Environments", which, if still true, makes 1Password stricter, not
  looser. So `--write-environment` and `--allow-create-environment` went
  with the vault flags. Creating an Environment has no permission of its
  own (phase 4.1's read-only service account created one); the guide says
  so.
- [x] **10.2** Code. *Result:* `Options` lost the four write fields;
  `op_create_environment` and `op_set_environment_variable` are always
  listed; the write checks are gone and `write_error` turns a 1Password
  refusal into "the service account can't write to ...", values scrubbed
  first. `--vault` / `--environment` checks are unchanged. The start-up
  `op vault list --permission write_items` now only feeds the `[write]`
  marks and `add`'s summary, and a failure there doesn't stop the server.
  A created vault or Environment joins the allowlist as before; the
  "writable whatever the flags" special case is gone. The old flags are a
  hidden `IgnoredWriteFlags` group in `main.rs`, flattened into the server
  and `add`; `check-docs.mjs` skips `hide = true` flags, so the docs may
  not name them.
- [x] **10.3** Tests. *Result:* the fake `op` refuses writes to vault
  Other and Environment prod as 1Password does ("Permission (101)"),
  echoing the values and the token. `tests/sbx-tools-op-mcp.test.sh` (47
  cases): every tool listed with no flags; writes allowed in Agents and
  refused in Other with the plain, scrubbed error; the same for
  Environments; `--vault` and `--environment` still stop writes before
  `op`; old flags accepted with one stderr line, hidden from `--help`;
  `add` drops them and keeps a `--write-vault` as a `--vault`. Unit tests
  for the error mapping and the note. Not run against real 1Password:
  the refusal text is matched loosely, as in D-OP12.

## Risks

- **Vaults agents create.** With a `--can-create-vaults` service account,
  any sandbox that reaches the server can create vaults and fill them, up
  to the account's limits and the request budget. They are not deleted by
  the server; review them in 1Password. To rule it out, use a service
  account without `--can-create-vaults` (D-OP12).

- **References are resolved with the resolver's access.** The vault list
  limits what agents look up and store. A reference the agent writes into
  a project file is resolved later by `op run` / `op inject` with whatever
  account runs them: yours, if you're signed in, which may reach vaults the
  server doesn't allow. Check those files, or resolve them with the
  service account token (phase 8.5).

- **Values the agent gives.** `value` arguments to the write tools are in
  the agent's context because the agent supplied them. Prefer `generate`:
  that value is never in any context.
- **Using a secret means leaving the sandbox.** Until sbx's placeholder
  swap works (6.3), a secret is used where its reference is resolved: `op
  run` / `op inject` on the host or in CI, not in the sandbox.
- **A sandbox can ask for anything the registration allows, and more
  sandboxes can reach it than you attached it to.** The gateway doesn't
  tell a stdio server which sandbox is calling, and sandboxes without a
  fixed `--static-mcp` set can add any registered server (D-OP10). Per-
  sandbox limits come from separate registrations (D-OP3) and fixed sets
  on the other sandboxes.
- **Prompt injection.** Text in a repo or web page could steer an agent to
  misuse the tools. It can't make the server return a stored value; it
  could create or overwrite items wherever the service account may write
  (D-OP13), so keep the service account's write grants narrow. The audit
  log shows what happened.
- **Read-only service accounts can still create Environments.** 1Password
  has no permission for it (phase 4.1, D-OP13). Run the server without the
  CLI beta to rule it out.
- **The 1Password CLI beta** may change `op environment` output or flags;
  phase 3 keeps the calls and the parsing in one place, with tests.
