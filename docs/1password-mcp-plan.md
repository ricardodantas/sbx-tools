# Plan: 1Password for sandboxed agents (`sbx-tools op-mcp`)

> **Superseded in CLI 1.17.0 (D-OP14).** `sbx-tools op-mcp` is removed:
> agents now run `op` inside the sandbox, signed in with the service account
> token that `sbx-tools run` passes in. The user guide is
> [1password.md](1password.md); the plan is
> [1password-in-sandbox-plan.md](1password-in-sandbox-plan.md). This page
> stays as the history of the server and why it went.

Status: **built** (CLI 1.6.0); since CLI 1.7.0 **no tool returns a secret
value** (D-OP11, phase 6), and since 1.8.0 `sbx-tools op-mcp add`
registers it (phase 7); phase 9 adds `op_create_vault` for service
accounts that may create vaults (D-OP12); since 1.13.0 writes follow the
service account's own permissions, with no write flags (D-OP13, phase 10). Written and carried out on 2026-12-14. Its user guide
was `1password-mcp.md` (removed in 1.17.0); this page is the design and
what each phase found.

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
| D-OP5 | `op` in the sandbox (token inside) | **Reversed by D-OP14 in 1.17.0.** Until then: no. It would put the token, and every value `op` resolves, where the agent can read them, which D-OP11 rules out. (The earlier idea, a mixin kit with `op` and the token staged into `/run/host-auth`, is dropped.) |
| D-OP6 | Environments | Through the 1Password CLI beta (probe 0.4: 2.45.0-beta.02 has `op environment list/get/create/edit` and `op environment secret list/get/create/edit/delete`; `op environment read` is deprecated). Since 1.13.0 the write part below is replaced by D-OP13: no write flags, the service account's per-Environment access decides. `--op-bin PATH` points at a beta `op` if the one on `PATH` lacks `op environment`; the Environment tools then say "needs the 1Password CLI beta". Reading is on by default; `--environment NAME` (repeatable, name or ID, resolved to IDs at start since phase 8) narrows which ones. Writes need `--allow-write` plus `--write-environment NAME` (repeatable) for setting variables, or `--allow-create-environment` to create new ones, which the server may then also write to. Variable values go to `op` as piped JSON (`... secret create NAME - `), never on the command line. |
| D-OP7 | Secrets the agent never needs to see | `generate: true` on a field or variable makes the server generate a 32-character random value (letters and digits, from the OS random source) and return only where it went (an `op://` reference, or the Environment and variable name), so the agent can wire it into config (`op run`, `.env` with references) without reading it. Generated on the server rather than with `op --generate-password`, which only fills the password field of Login and Password items. |
| D-OP8 | Audit | Every tool call appends one JSON line to `~/.cache/sbx-tools/op-mcp/audit.log` (mode 0600): time, server name, tool, vault, item, field or reference, result (ok / denied / error). Never a secret value. |
| D-OP10 | Which sandboxes reach the server (found in 4.2) | sbx decides, and the server can't check: sbx passes a stdio server no sandbox identity (no variable, no `_meta`, `clientInfo` is `docker-sbx`). A sandbox created with `--static-mcp` gets exactly that set (plus `sbx mcp load`); one created without it, the default, gets sbx's dynamic `mcp-find`/`mcp-add` tools and its agent can add **any** registered server, this one included (tested: a default `shell` sandbox found and added a probe server and called its tool; a `--static-mcp none` sandbox had neither tool). sbx has no setting to hide a server. So the guide says to treat the service account's grants as readable by every sandbox without a fixed set, and to give other sandboxes `--static-mcp`. A per-sandbox check would need sbx to pass the caller's identity to stdio servers, as `--sandbox-identity-headers` does for `--url` servers. |
| D-OP11 | Secret values (asked for after 1.6.0: "we never want to reveal the values of the secrets") | **Moot since 1.17.0 (D-OP14): agents read values with `op` in the sandbox.** Until then: **Never returned to the agent**, with no opt-in. `op_read_secret` and `op_read_environment` are gone; `op_describe_environment` lists variable names only (`secret list` without `--reveal`, which still shows unconcealed values, so only names leave). `op`'s error text is the one remaining channel: each write tool scrubs the values it handled (given, generated, and for `op_update_item` every string in the item, nested ones such as password history, the TOTP code and SSH formats included) and every error is scrubbed of the whole token, then cut once to 500 characters, with a start of the token (8 or more characters) left at the cut hidden too (phase 8). A secret is used by putting its `op://` reference in config for `op run` / `op inject` outside the sandbox. sbx's own route, `sbx secret set-custom --ref` (a placeholder in the sandbox, the value put into request headers by sbx's proxy), would let sandboxed code use a secret without seeing it, but it didn't swap anything in the phase 6 test on sbx v0.56.0, so neither the server nor the guide sends agents there yet. |
| D-OP12 | Vaults the agent creates (asked for after 1.10.0) | Since 1.13.0 (D-OP13) a created vault only joins the allowlist; its writability is no longer a special case. **On by default, with no flag**: `op_create_vault` is always listed, and the service account's own `--can-create-vaults` permission decides whether it works. This changes D-OP4's "writes off by default" only for creating a vault and writing items into it, because 1Password already gates that per token: a service account created without `--can-create-vaults` can't create a vault, and one created with it gets access to each vault it makes, so its own grant is the limit, as D-OP3 says. A vault this server process creates joins its read allowlist and its write list by the ID `op vault create` returned, with or without `--allow-write`; existing vaults keep D-OP4 (read-only unless `--allow-write --write-vault`). So the item tools are always listed and check the vault on each call. The name must not match a vault the service account sees (by name or ID, on a fresh `op vault list`), and an ID `op` returns that was already a vault is refused, so creating can never reach an existing vault. The name follows the other name rules (200 characters, no leading `-`, no control characters) and goes after `--`; `description` and `icon` (op's keyword list) are optional; `--allow-admins-to-manage` is never passed. Returns the name and ID only (D-OP11). A refusal by 1Password (403, "Forbidden", "permission", "not authorized") becomes "this service account token has no permission to create vaults", with `op`'s scrubbed text after it; other errors pass through scrubbed. The allowance lasts as long as that server process, like a created Environment (D-OP6). No delete tool. |
| D-OP13 | Writes follow the service account (asked for after 1.12.0; replaces D-OP4 and the write flags of D-OP6) | **Agents may do whatever the service account token may do, except delete.** The write tools (`op_create_item`, `op_update_item`, `op_create_vault`, `op_create_environment`, `op_set_environment_variable`) are always listed, with no flag; 1Password's grants on the service account decide each write, as D-OP3 already made them the hard limit for reads. `--vault` and `--environment` still narrow what agents see and use, writes included, checked before any `op` call. A write 1Password refuses for lack of permission (`Permission`, `403`, `Forbidden`, `not authorized`) comes back as "the service account can't write to vault X" (or Environment X, or "can't create Environments"), followed by `op`'s text scrubbed of the call's values (`hide`), then of the token and cut (D-OP11). `op_list_vaults` marks `[write]` the vaults `op vault list --permission write_items` returned at start, and the vaults this process created; Environments get no mark, as 1Password has no such list. Environments: 1Password's docs for `op environment` say a service account "can only use the Environments you grant them access to, and need[s] write access to an Environment to manage its secrets", and "can only edit or delete Environments it created" (1password.dev, *Manage Environments* and *Programmatically access Environments*, read on 2026-12-14), so per-Environment write access is 1Password's to enforce and `--write-environment` and `--allow-create-environment` went too. Creating an Environment has no permission of its own: in phase 4.1 a service account with read-only grants created one. The docs call that out as the one thing a read-only service account can still write; leaving the CLI beta out turns the Environment tools off. The old flags (`--allow-write`, `--write-vault`, `--write-environment`, `--allow-create-environment`) stay accepted as hidden no-ops on the server and on `add`, so stored registrations still start; each prints one line on stderr naming the ones given; `add` registers none of them, and keeps a `--write-vault` (`--write-environment`) beside a `--vault` (`--environment`) list as an allowed one, as before. No delete tool. The audit log records every write, refused ones too. |
| D-OP9 | Command and tool names | Command `sbx-tools op-mcp`; register it as `1password`. Tools are prefixed `op_` so they don't clash with other servers behind the same gateway. |
| D-OP14 | Agents use secrets with CLIs (asked for in December 2026; reverses D-OP5 and D-OP11, removes the server) | **`op` runs in the sandbox with the service account token; `sbx-tools op-mcp` is removed.** By design (D-OP11) no tool returned a value, so an agent could find `op://Agents/Hetzner/credential` but couldn't run `hcloud` with it: every secret had to go through the user or CI, which defeated the point for infrastructure work. The owner chose the simpler model and accepts that the agent can read the token and every secret its service account reaches until it is revoked. `sbx-tools run` (and the delegation server, for sandboxes it creates) adds a bare `-e OP_SERVICE_ACCOUNT_TOKEN` to `sbx create` when the variable is set and not empty, so `sbx` reads the value from its environment and it is on no command line; a stderr line says so; `--no-op-token` skips it; a user's own `-e OP_SERVICE_ACCOUNT_TOKEN[=...]` wins. Only at creation: a reused sandbox keeps its token, with a note. The mise kit installs `op` lazily (`1password-cli`) and allows the 1Password hosts. Mitigations are on the user: a dedicated service account, one vault, read-only, `--expires-in`, sbx's network allowlist, revoke on suspicion; for a key the agent should never see, sbx's experimental `sbx secret set-custom --ref op://...` (headers only). `sbx-tools op-mcp` stays as a hidden command that exits 1 with a note, so old registrations fail clearly; `sbx-tools mcp refresh` names them (`sbx mcp rm NAME`) and never removes or re-registers one. Guide: [1password.md](1password.md). |
