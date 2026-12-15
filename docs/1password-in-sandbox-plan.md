# Plan: 1Password inside the sandbox (sbx-tools 1.17.0)

> **Superseded in sbx-tools 1.21.0.** sbx-tools no longer passes
> `OP_SERVICE_ACCOUNT_TOKEN` into sandboxes, and the mise kit no longer
> installs `op` or allows the 1Password hosts: `op` needs the real token in
> the sandbox, where the agent can read and leak it. Agents get API keys as
> sbx custom secrets instead, which keep the key on the host:
> [secrets.md](secrets.md), plan D13 and phase 16. This page is kept as
> history.

Status: implemented for sbx-tools 1.17.0 (all steps below done and
tested). Replaces the host-side 1Password MCP server (`sbx-tools op-mcp`)
with the real `op` CLI running inside the sandbox. 1.18.0 removed what was
left of op-mcp (a hidden stub, `mcp refresh`'s note about its
registrations, migration notes, and its design doc, `1password-mcp-plan.md`).

## Goal

Pass the service account token to the sandbox once, when it is created,
and let the agent work for hours with no 1Password interruption: no Touch
ID, unlock or sign-in prompts, and no re-entering the token.

Done when:

- the token is given once, from the host environment, at sandbox creation;
- `op` in the sandbox signs in on its own on every call, with no prompt;
- re-attaching to the sandbox, or a long session, needs nothing new from
  the user;
- the only thing that can stop `op` is outside the sandbox's control: token
  expiry, revocation, or 1Password's rate limits (see
  [Uninterrupted sessions](#uninterrupted-sessions)).

## Problem

op-mcp never returns a secret value (D-OP11). That keeps secrets out of the
agent's context, but it also means an agent can't use a secret with a CLI:
`hcloud` needs the token itself in `HCLOUD_TOKEN`, and no op-mcp tool can
give it one. Agents could find, create and generate credentials, but not
use them.

## Decision

The agent runs `op` inside the sandbox, signed in as a 1Password service
account through `OP_SERVICE_ACCOUNT_TOKEN`. `sbx-tools run` forwards that
variable from the host when it is set. op-mcp is removed.

The owner accepts the trade-off: the agent can read the token, and with it
every secret the service account can reach, until the token is revoked.

## Alternatives considered

| Option | Why not |
| --- | --- |
| Keep op-mcp only | Can't hand a value to a CLI, by design. |
| varlock broker on the host, placeholders in the sandbox | Works for HTTP APIs, but needs a broker bound off-loopback (`--expose`), a shared data-plane token and an sbx policy rule for `localhost:PORT`. Doesn't cover SSH keys or database passwords. More moving parts than the problem needs. |
| `sbx secret set ... --ref op://…` for the service account token | `sbx secret set` only takes built-in services (anthropic, github, openai, …). `set-custom` gives the sandbox a placeholder and swaps the real value into HTTP headers only; `op` decodes the token locally (end-to-end encryption) before any request, so a placeholder fails with `failed to DecodeSACredentials`. |
| `sbx secret set-custom --ref op://…` for each API token | Good for single HTTP API keys the agent should never see, and documented as such. Not a general answer: headers only, experimental, one command per secret. An earlier test on sbx v0.56.0 found it didn't swap the value in (D-OP11 of the op-mcp design doc, deleted in 1.18.0), so the guide says to check it first. |

## Design

### `op` in the mise kit

- `kits/mise/extras.mise.toml`: `1password-cli` as a lazy tool (binary
  `op`), installed on first use into the shared mise cache.
- `kits/mise/mise.yaml` network policy allows:
  - `cache.agilebits.com:443`: CLI download (aqua `1password/cli`);
  - `*.1password.com`, `*.1password.eu`, `*.1password.ca`: the 1Password
    service;
  - `*.1passwordservices.com`: supporting services;
  - `*.1passwordusercontent.com`, `.eu`, `.ca`: files saved in items.

  All on port 443, per 1Password's
  [ports and domains](https://support.1password.com/ports-domains/) page.

### Token forwarding in `sbx-tools run`

- If `OP_SERVICE_ACCOUNT_TOKEN` is set and not empty, `sbx-tools run` adds
  `-e OP_SERVICE_ACCOUNT_TOKEN` to `sbx create`. The bare-key form makes sbx
  read the value from its inherited environment, so the token never appears
  in a command line, `ps` or shell history.
- A one-line notice on stderr says the token is being passed in.
  `--no-op-token` skips it. A user-supplied `-e OP_SERVICE_ACCOUNT_TOKEN…`
  is not duplicated.
- The variable is set when the sandbox is created. Reusing an existing
  sandbox keeps the token it was created with; `sbx-tools run` says so.
- The delegation server (`sbx-tools mcp`) creates sandboxes through the same
  code and follows the same rule, using the sbx daemon's environment.
- How the user sets the variable on the host is their choice: exported as a
  string in the shell config, or `export OP_SERVICE_ACCOUNT_TOKEN="$(op read
  'op://…')"` in the terminal that starts the agent.

### Removing op-mcp

- `cli/src/op_mcp.rs` and its tests are deleted.
- A hidden `op-mcp` subcommand stays: old sbx registrations still start it,
  and it exits with a message pointing to the new guide and to
  `sbx mcp rm NAME`.
- `sbx-tools mcp refresh` no longer re-registers op-mcp servers; it prints
  the same advice. Nothing removes a registration automatically.
- A breaking change, released as 1.17.0 by the owner's choice, with a
  migration section in the guide.

### Docs and skill

- `docs/1password.md` and the website guide, "1Password in the sandbox",
  replace the op-mcp guide. They cover:
  - creating a dedicated service account (`op service-account create
    sbx-agents --vault Agents:read_items --expires-in 30d`);
  - exporting the token on the host, and how forwarding works;
  - using secrets: `HCLOUD_TOKEN=op://Agents/Hetzner/credential op run --
    hcloud server list`, `op read`;
  - the security trade-off and its mitigations;
  - rate limits;
  - `sbx secret set-custom` for API keys the agent should never see;
  - migrating from op-mcp.
- `skills/sbx-tools/SKILL.md`: how an agent uses `op` in the sandbox, never
  printing values, preferring `op run`, handling 429s.
- `docs/1password-mcp-plan.md` stays as history with a "superseded" banner
  and a decision row for this change.

## Security trade-off and mitigations

Inside the sandbox the agent can read the token. It can then read every
item the service account can reach and send it anywhere the sandbox's
network policy allows, until the token is revoked. To keep that small:

- a dedicated service account, limited to one agents vault;
- `read_items` only, unless the agent must write;
- an expiry (`--expires-in`) longer than the longest session, for example
  `7d` or `30d`;
- the sbx network allowlist, which limits where data can go;
- revoke the token in 1Password at any sign of misuse.

## Uninterrupted sessions

Service account tokens don't go through the 1Password desktop app, so `op`
in the sandbox never asks for Touch ID or unlock. The only possible prompt
is on the host, if the user reads the token with their own `op` before
starting the agent.

The limit to watch is 1Password's request quota for service accounts
([rate limits](https://www.1password.dev/service-accounts/rate-limits)):

| 1Password plan | Per token, per hour | Per account, per day |
| --- | --- | --- |
| Business | 10,000 reads, 1,000 writes | 50,000 |
| Teams | 1,000 reads, 100 writes | 5,000 |
| Individual, Families | 1,000 reads, 100 writes | 1,000 |

Each `op run` or `op read` costs a few requests. On an individual or
Families plan, an agent that calls `op` on every command for hours can hit
the daily limit and then gets 429 errors until the window resets.

## Tests

- Shell tests with the fake `sbx`:
  - the token set gives `-e OP_SERVICE_ACCOUNT_TOKEN` with no value in argv
    and the value in sbx's environment;
  - unset, empty and `--no-op-token` give no flag;
  - a user `-e` is not duplicated;
  - the token never shows in any recorded output.
- `sbx-tools mcp refresh` leaves op-mcp registrations alone and prints the
  removal advice.
- The hidden `op-mcp` stub exits 1 with the migration message.
- `scripts/test --no-sbx` and the website's `pnpm check` pass.
- Live check by the owner: a sandbox from the new kit, `op whoami`, then
  `op run -- hcloud server list`.

## Steps

Each box is ticked once the step is done and verified.

1. [x] Bump `cli/Cargo.toml` to 1.17.0.
2. [x] Add `1password-cli` (binary `op`) to `kits/mise/extras.mise.toml` as a
   lazy tool.
3. [x] Allow the 1Password hosts in the mise kit's network policy.
4. [x] `sbx-tools run` forwards `OP_SERVICE_ACCOUNT_TOKEN` with a bare `-e`,
   prints the notice, honours `--no-op-token`, doesn't duplicate a user
   `-e`, and notes that a reused sandbox keeps its token.
5. [x] The delegation server forwards the token by the same rule.
6. [x] Remove op-mcp; keep a hidden `op-mcp` stub that prints the migration
   message and exits 1.
7. [x] `sbx-tools mcp refresh` leaves op-mcp registrations alone and prints
   the removal advice.
8. [x] Tests for forwarding, refresh and the stub.
9. [x] `docs/1password.md` and the website guide "1Password in the sandbox".
10. [x] Mise kit docs mention `op`.
11. [x] Agent skill updated for `op` in the sandbox.
12. [x] `docs/1password-mcp-plan.md` marked superseded with a decision row;
    `AGENTS.md` and other op-mcp mentions reconciled.
13. [x] The docs index links this plan and the new guide.
14. [x] `cargo fmt`, `cargo clippy -D warnings`, `cargo test`,
    `scripts/test --no-sbx` and the website's `pnpm check` pass.

## Open items

- **Resolve once per session.** Wrap the agent in `op run --env-file` so
  the listed secrets are read once per session instead of once per command.
  Only needed if the 1,000 requests a day limit bites (individual and
  Families plans). Not in 1.17.0.
- **Presets for `sbx secret set-custom`** (`hcloud`, `bunny`, …) for keys
  the agent should never see. Not in 1.17.0.
