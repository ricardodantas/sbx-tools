# Plan: the `rex` kit, and dropping `--rex`

Status: **done, Phases 0 to 3** (2026-12-26): `rex` 1.0.0 is released, and
`--rex` is dropped in CLI 1.34.0, with the docs in the same pull request. The owner accepted the P1 risk on 2026-12-26. Written against sbx v0.57.0, Rex 1.0.1
and sbx-tools CLI 1.33.0. Facts marked **verified** come
from this repo's code, `--help` on a Mac, Rex's docs or the source of
[`dirien/rex-sandbox-kit`](https://github.com/dirien/rex-sandbox-kit) at
`58c1288`. Facts marked **probe** must be checked in Phase 0 before the
phase that relies on them starts.

The owner asked for: a new kit, the Rex server kit, based on
`dirien/rex-sandbox-kit`; the `--rex` flag dropped; docs updated, with
examples of how to use the kit.

## Goal

A sandbox can be opened in [Rex](https://www.superlogical.com/rex/docs) like
any remote host, through a kit. sbx-tools itself no longer runs `rex`.

Done when:

- `sbx run claude --kit ghcr.io/ricardodantas/sbx-tools/rex:1`, then
  `ssh://claude-my-project.sbx` added as a host in Rex, gives: a new tab
  with the agent running in the project, a split with a shell there, and a
  shell when the agent quits;
- the same works with the mise kit in the sandbox (the default) and for
  every agent in the table of RK5;
- `sbx-tools` has no code that runs `rex`; scripts and MCP registrations
  that still pass `--rex` keep working, and the flag does nothing;
- the docs have a Rex kit guide with examples, and no page presents
  `--rex` as a feature;
- `scripts/test` and `pnpm check` (in `website/`) pass.

Not in scope: sbx-tools adding hosts to Rex, a `rexsbx`-style host script,
Rex in macOS VMs, and the kit in delegated `dlg-` sandboxes.

## The kit does not replace what `--rex` did

They share a name and point in opposite directions:

| | `--rex` (today) | `rex` kit |
| --- | --- | --- |
| Where the Rex server runs | On the host | In the sandbox |
| Who runs `rex` | sbx-tools' delegation server | Nobody on the host; the Rex app connects over SSH |
| Watch a delegated run in a pane | Yes, a tab per run | **No.** Follow the log: `tail -f ~/.cache/sbx-tools/delegations/dlg-omp-my-project.log`, in a Rex tab if you like |
| `delegate` with `mode: "chat"` opens a missing chat (Mac) | Yes | **No.** It is refused with "the user can open one with `sbx run codex` in …", as it already is without `--rex` |
| Several agents and shells in one sandbox, kept across disconnects | No | Yes |

Dropping the flag therefore removes two features (plan Phase 6's pane and
Phase 23's chat opener, DL11). The owner accepted that on 2026-12-25.
Delegation, chats, `--ask`, `--live` and the
readable logs stay as they are.

One more limit to document: an agent started in a Rex tab is not under the
terminal relay (DL6), so other agents can't ask questions in it. For that,
open the chat with `sbx run AGENT`. It can still delegate, if the
environment reaches it (P4).

## Security: the kit opens a path from the sandbox to the host

This decides whether the kit ships. Until now no sandbox could reach Rex on
the host (D11, DL11). With this kit, the Rex app on the host is a client of
a server the sandbox's agent controls (same user). Rex lets a program on the
server act on the connected app. **Verified** in Rex's docs and `--help`:

- `rex open URL|FILE` opens a URL in the host's browser, or downloads a
  file to the host and opens it in its default app. Rex terminals set
  `BROWSER=rex-open`, so tools do this by themselves.
- `rex -C CLIENT do ACTION` runs actions of the Mac app. The list includes
  `client.url.open`, `client.update.install`, `client.host.connect` and
  `client.server.restart`.

`rex forward share` and `rex forward ssh-agent` do **not** reach the Mac when
the sandbox runs them (observed, P1). They act for the machine the command
runs on, so there they go from the sandbox to itself. Only someone who runs
them on the Mac forwards something of the Mac's.

What isn't documented is which of these ask first when the server is a
remote host. P1 finds out. **Gate:** if code in the sandbox can, without a
prompt, run a command on the host, open a file it chose, use the SSH agent,
or act on another Rex host or session, stop and take it to the owner. The
choices then are: don't ship, or ship with the risk at the top of the guide.
Turning features off inside the sandbox is hardening, not a boundary: the
agent owns the server process there.

**Outcome (2026-12-26): the gate tripped, and the owner accepted the risk.**
This is not a pass.

- **SSH agent.** Code in a `claude` or `codex` sandbox can list the keys in
  the host's SSH agent without a prompt (observed); whether it can sign with
  them was not tested. sbx does this, with or without the kit. The kit ships
  with this risk, and the setting `ssh.agentForwardingEnabled`, at the top of
  the guide.
- **Remote Control.** With it off, Rex for Mac refused every open and action
  (observed). With it on: not tested. The guide says to keep it off while
  connected to a sandbox, because the app then accepts actions from the
  sandbox (documented), and its action list looks like a way to run a command
  on the Mac (P1).

## Decisions

| # | Topic | Decision |
| --- | --- | --- |
| RK1 | Name | `rex`: `kits/rex/`, image `ghcr.io/ricardodantas/sbx-tools/rex`, tag `rex-v1.0.0`. Display name "Rex server" |
| RK2 | How it is added | `--kit` with the full reference, and `sbx-tools init --kit rex`. Opt-in, never a default, because of the security section and because it keeps the sandbox running. No new `sbx-tools run` flag |
| RK3 | Rex binary | Commercial, so never in the image. An `install` hook downloads it. Unlike the reference kit, which pipes a 2,895-line installer that always takes the channel's newest build, ours downloads one **pinned** archive and checks a SHA-256 held in the descriptor, as `codex-acp` does for its packages. Releases have fixed URLs with their commit in them (**verified**; old preview builds still download, P3). The archive holds only `rex`, so the kit makes the `rex-open` link itself. The network helpers are not installed |
| RK4 | Network | `blob.superlogical.com:443` and `dl.superlogical.com:443`: the first redirects to the second (P3). The reference kit needs three hosts for the installer. Needed again only if the binary is missing at start |
| RK5 | Autostart | `--kit-arg rex.autostart=true\|false`, default `true`. Starts the sandbox's own agent, with the command its entrypoint uses. The reference kit does this for `claude` only; ours covers four, chosen by `SBX_AGENT`, with the commands seen in P5: `claude --dangerously-skip-permissions`, `codex --dangerously-bypass-approvals-and-sandbox`, `sbx-launch omp` and `sbx-launch agy`. `omp` and `agy` never start by bare name: a mise shim can come first on `PATH` and skip `sbx-launch`, which brings config and sign-ins. Any other agent gets a shell and starts by typing its name |
| RK6 | Keeps running | `long-running@1`, or the sandbox stops when nothing is attached and every Rex session ends. The guide says it uses memory until `sbx stop` |
| RK7 | Hardening | Ships `/etc/rex/device-policy.jsonc` (root-owned) with `allow_remote_access: false`, meant to stop Tailscale, TCP listeners and pairing from the sandbox. **Rex 1.0.1 ignores the file, so it protects nothing** until the pin moves to a version that reads it (seen in 1.0.2-preview.3 and 1.1.0-preview.4, where `ssh://` still connects, P2). Sets `REX_BROWSER=off` in `/etc/environment`, since the Rex server doesn't see it elsewhere (P4). The root `install` hook appends the line once, if it isn't there; the image never ships an `/etc/environment`, which would replace the workload's. The agent can undo it |
| RK8 | `--rex` | Accepted and ignored, like `--no-op-token`. **It must keep parsing**: `sbx-tools run --rex` wrote `mcp,--caller,NAME,--rex` into registrations, `mcp refresh` keeps their arguments, and re-attach leaves them alone when no `--ask` is given. Removing the flag from clap would stop the delegation server of each of those sandboxes from starting |
| RK9 | Licence | The reference is MIT, this repo Apache-2.0. Files adapted from it keep "Copyright (c) 2026 Engin Diri", with the MIT text in `kits/rex/LICENSE.rex-sandbox-kit`; README and guide credit it |
| RK10 | Versions | Kit `rex` 1.0.0 (automatic). CLI **1.34.0**: a feature goes, but no command line breaks |

## Design

```text
kits/rex/
  rex.yaml                    descriptor: kind mixin
  rex.dockerfile              FROM scratch, copies the files below
  scripts/rex-install         install and startup hook
  scripts/zz-sbx-rex.sh       login snippet, /etc/profile.d
  device-policy.jsonc         /etc/rex (RK7; ignored by Rex 1.0.1)
  LICENSE.rex-sandbox-kit
```

**Descriptor.** Args: `version` (build arg `KIT_VERSION`, as in the mise
kit), `rex_version`, a commit and two digests for the pin, and `autostart`.
Capabilities: `network-policy@1`, `long-running@1`, `lifecycle@1`, and an
optional `agent-context@2` note, `REX.md` in `/home/agent/.config/sbx`: this
is a Rex host, don't stop its server, and don't use `rex open` or act on the
user's app unless asked.

**Hooks.** `install`: first, as root, append `REX_BROWSER=off` to
`/etc/environment` if the line is missing (starting on a new line, keeping
what is there); create `~/.local/bin`, owned by `agent`; then, as `agent`,
download, check the digest, unpack, and link `rex-open` to `rex`. A failed
install fails `sbx create`. `startup` installs again only if the binary is
missing, and never fails the start.

The order of `--kit` flags does not matter (P6). The workload's hooks run
first, then the kits' in the order of their full references, sorted as text.
A local `./kits/rex` runs before the published mise kit; the published
`…/sbx-tools/rex:1` runs after `…/sbx-tools/mise:1` (confirmed, P6). So the
hook must work in both orders and rely on nothing from mise's. `~/.local`
belonged to `agent` in every workload checked, even before mise's hook, so
making the folder first is only insurance.

**Login snippet.** POSIX `sh`, since Rex runs the agent user's login shell,
and only for interactive shells with `REX_BLOCK` set. (Corrected in Phase 1:
that shell is `dash` in `claude` and `codex` but `bash` in `omp` and `agy`,
where `$-` has no `s` yet while the profile runs. The tests cover both.)

1. Restore the sandbox environment Rex drops, from `/proc/1/environ`
   (credential placeholders, `MCP_GATEWAY_URL`, `WORKSPACE_DIR`), without
   overriding what is set. The reference kit does it with `eval` over `sed`
   output; keep the behaviour, and test quotes, newlines and `$( )`.
2. `cd` to the workspace when the shell starts in `$HOME`.
3. In the first terminal of a tab, once, start the agent with its RK5
   command. Not with `exec`: quitting it leaves a shell, and Rex can resume
   it.

**Directory modes.** Everything is copied with mode 0755 on folders. The
reference kit found that an overlay's folders replace the workload's own, so
a wrong mode on `/etc` breaks DNS and user lookup for the agent.

**Size.** A few kilobytes. Budget 1 MB, the smallest `scripts/image-size`
can express.

## Phases

Two pull requests: the kit first (Phases 0 and 1), then the CLI and docs
(Phases 2 and 3), since the docs name an image that must exist. Each in its
own worktree.

### Phase 0: probes

Use throwaway `sbx-probe-rex-*` sandboxes and remove them and their Rex
hosts afterwards. Needs `sbx setup ssh` on the test Mac, which adds an
include to `~/.ssh/config`; the owner approved it on 2026-12-25.

- [x] **P1 (gate)** From the sandbox, with Rex for Mac connected: `rex open`
  with a URL and with a file, `rex client ls`, `rex -C … do
  client.url.open`, one harmless other action, `rex forward share`,
  `rex forward ssh-agent`, a clipboard read. For each: does it work, does
  Rex ask, can the user turn it off? Also whether another Rex host or the
  Mac's own sessions can be reached.

  **Result (2026-12-26): with Remote Control off, the Rex app refused every
  action and open; the gate trips on sbx's SSH agent, and the owner accepted
  that risk.** The owner connected Rex for Mac 1.0.2 to a `claude` sandbox
  with Rex 1.0.1 (probe kit),
  and each probe ran once from a tab there. Remote Control was **off**
  (observed: the app refuses and names the setting). Nothing was tried with it
  on.

  | Capability, run in the sandbox | Seen with the app attached | Asks? | Off switch |
  | --- | --- | --- | --- |
  | `rex open https://example.com`, `rex-open` | Refused: `Rex.app is not accepting actions. Turn on Remote Control` | No, refused | Host: Remote Control in the app, off by default (documented); no per-host switch is documented |
  | `rex open FILE` | Refused, same message; the file did not appear in the Mac's Downloads or temporary folders | No, refused | Host: same |
  | `rex -C … do client.url.open`, `client.update.status` | Refused, same message | No, refused | Host: same |
  | `rex -C … actions` | **Works with Remote Control off**: lists 239 actions, among them `client.update.install`, `client.server.restart` and `client.host.connect` (not run) | No | None found |
  | `rex client ls` | Shows the app's label (here the Mac's name), version and its session on this server. No other host or session | No | None found |
  | `rex forward share 18080`, also with `-C` | Sandbox to sandbox. With a server on that port on both sides, the sandbox's answered and the Mac's got no request from it | No | None needed |
  | `rex forward ssh-agent`, also with `-C` | Forwards the sandbox's agent, not the Mac's: with an empty agent forwarded, no key was listed | No | See the next row |
  | `ssh-add -l` | **Every key in the host's agent is listed** in `claude`, **with or without the kit**, and in `codex` (tried only with it). This is sbx's own forwarding. `shell`, `omp` and `agy` have no agent socket | No, for listing. Signing not tested | Host: `ssh.agentForwardingEnabled` (sbx, default `true`) |
  | Clipboard read (OSC 52) | **Not tested.** One read got no answer in 45 seconds, but whether the tab was focused and the clipboard held text was not confirmed, so this says nothing about whether Rex blocks it. sbx's own `wl-paste` failed (`clipboard.textPaste` is `false`) | Not tested | Host: Clipboard read access in the app (documented; applies to the focused pane) |
  | The Mac's Rex server, sessions, other hosts | Not reachable: the sandbox's host list is empty. Checked on 2026-12-25 without the app: the Mac's server has no TCP listener, and host loopback gives 403 `Approval required` (left unanswered) | sbx asks | Host: sbx network policy |

  **Remote Control on: not tested.** The app then lets "Rex and other clients
  perform actions" (documented), and the switch is for the whole app. The list
  has `client.setting.terminal.shell.command` ("sets the command a new local
  terminal runs") and `session.new`: together they would be a way to run a
  command on the Mac. Read from the action list, not tried. Rex for Mac runs
  actions only from its own `init.lua`; Rex for iOS uses the server's, which
  here is the sandbox's (both documented).

  The owner saw no prompt and nothing open on the Mac.

  Owner's decisions (2026-12-26): ship the kit, with the SSH agent risk and
  `ssh.agentForwardingEnabled` at the top of the guide; tell users to keep
  Remote Control off while connected to a sandbox, and why; skip the
  clipboard.

  Not tested: signing with the SSH agent, the clipboard, links clicked in a
  tab, and every row with Remote Control on.
- [x] **P2** With the device policy in place, `rex server device-policy`
  says `valid` and locked, and `ssh://NAME.sbx` still connects.

  **Result (2026-12-25): not with 1.0.1.** Stable 1.0.1 has no
  `rex server device-policy` (`unknown command`) and its binary does not
  contain the policy's name or keys, so it ignores the file. 1.0.2-preview.3
  and 1.1.0-preview.4 say `store: … valid`, with remote access, Tailscale,
  anonymous listeners and pairing `locked`. `ssh://` connects in all three.
- [x] **P3** The pinned archive for amd64 and arm64: digest, contents, and
  whether an older release's URL still answers. How a newer Rex app copes
  with the pinned server, and with one older than it.

  **Result (2026-12-25).** Rex 1.0.1, commit
  `fd6318a2a8b1aeb29f554dc25d55aaaa8febbdb0`, from
  `https://blob.superlogical.com/download/rex/stable/COMMIT/rex-linux-ARCH.tar.gz`:

  | ARCH | SHA-256 |
  | --- | --- |
  | `amd64` | `5edbd023e837b88cc376b547ac0c8408091930ba61cb941e5b429da1e22a19ac` |
  | `arm64` | `8668f9a895c444e18c6df83094e290cdb920c5ae7cbc92eb4d3e12fc10d05cea` |

  Both match the channel's release list
  (`https://blob.superlogical.com/api/releases/rex/stable`). No signature file
  was found. Each archive holds one file, `rex`, so the kit makes the
  `rex-open` link. These are glibc builds; musl ones have other names.
  `blob.superlogical.com` redirects to **`dl.superlogical.com`**, so the kit
  needs both hosts.

  Old URLs: five of five preview builds still download, the oldest built on
  2026-10-30 (0.1.0-preview.12). Check with GET: HEAD gave 403 for three of
  them. No older *stable* URL was found to test.

  Skew, run with the host's `rex` CLI 1.0.1 (new session, command, exit code,
  capture): servers 0.1.0-preview.22, 1.0.1, 1.0.2-preview.3 and
  1.1.0-preview.4 work; 0.1.0-preview.25 and 1.0.0-preview.2 opened a session,
  the rest not run; 0.1.0-preview.12 fails (`EOF`). Only arm64 was run. App
  1.0.2 works with the Mac's own 1.0.1 server. On 2026-12-26 it also connected
  to the pinned 1.0.1 in a sandbox, stayed connected and was the owner of the
  session's pane (P1).

  Not run: app 1.0.2 against any other sandbox server, older or newer; any
  other app version; Rex for iOS; the CLI at a version other than 1.0.1; and
  every combination on amd64.
- [x] **P4** What a Rex shell has: which variables are missing next to
  `sbx exec`, that the mise shims are on `PATH`, and that an agent in a tab
  can call `delegate`.

  **Result (2026-12-25).** A Rex shell is a login `/bin/sh` in `$HOME`. It
  lacks `WORKSPACE_DIR`, `SBX_AGENT`, `SANDBOX_*`, `SBX_CRED_*`,
  `SBX_MISE_*`, `MCP_GATEWAY_URL`, `IS_SANDBOX`, `SSL_CERT_FILE`,
  `REQUESTS_CA_BUNDLE`, `GIT_CONFIG_*`, `GH_TOKEN`, model settings and the
  placeholders of custom secrets. All of them are in `/proc/1/environ`. The
  mise shims are on `PATH` in all four workloads. The reference kit's `eval`
  kept quotes and `$( )` as text and skipped a value with a newline.

  The MCP gateway answers `initialize` with 200 from a Rex shell in `claude`,
  even with nothing restored: its address is in the agent's config.

  **`delegate` (2026-12-26): the call works from a Rex tab; no finished
  answer was seen.** In a `claude` sandbox made by `sbx-tools run` (CLI
  1.27.0, with `--no-sync --no-mise`), `claude -p` in a Rex tab, with none of
  the variables above restored, listed the delegation tools and called
  `delegate` for `codex`. The `dlg-codex-…` sandbox was made and got the task,
  and `delegation_result` brought its error back:
  `session/prompt failed: Authentication required`. Codex was not signed in,
  which has nothing to do with Rex. Not tested: a run that ends with an
  answer, an interactive agent in the tab, other agents, and CLI 1.33.0.

  `REX_BROWSER=off` in `/etc/sandbox-persistent.sh` reaches the shell but not
  the Rex server, so `BROWSER` stays `rex-open`. With it in
  `/etc/environment` too, `BROWSER` is unset. The agent can undo either.
- [x] **P5** `SBX_AGENT` (or what else names the workload) and the
  entrypoint command in `claude`, `codex`, `omp` and `agy` sandboxes.

  **Result (2026-12-25).** `SBX_AGENT` holds the name in all four, and is in
  `/proc/1/environ`. Seen in the process list after `sbx run`:

  | `SBX_AGENT` | Command |
  | --- | --- |
  | `claude` | `claude --dangerously-skip-permissions` |
  | `codex` | `codex --dangerously-bypass-approvals-and-sandbox` |
  | `omp` | `sbx-launch omp` |
  | `agy` | `sbx-launch agy` |

  Start `omp` and `agy` through `sbx-launch`, not by name. `~/.local/share/mise`
  is shared between sandboxes, and here it held an `agy` shim that comes
  before the template's `/usr/local/bin/agy` on `PATH`.
- [x] **P6** The order of install hooks with the kit before and after
  mise's, and who owns `~/.local` when ours runs.

  **Result (2026-12-25).** The order of `--kit` flags does not matter. The
  workload's hooks run first, then the kits' in the order of their full
  references, sorted as text (checked with local folders whose names and
  paths sort differently). A local `./kits/rex` runs before
  `ghcr.io/…/mise:1`; the published `…/sbx-tools/rex:1` runs **after**
  `…/sbx-tools/mise:1`. **Confirmed on 2026-12-26** with the released kit:
  mise's install hook ran before both rex hooks for `claude`, `codex`, `omp`
  and `agy`, even with `--kit rex` first.

  When ours ran, before mise's, `~/.local`, `~/.local/bin` and
  `~/.local/share` belonged to `agent` (755) in `claude`, `codex`, `omp`,
  `agy` and `shell`; only the mount, `~/.local/share/mise`, was root's. `agent`
  could write to `~/.local/bin`. The root-owned case was not reproduced;
  making the folder first stays cheap insurance.
- [x] **P7** Sessions survive closing Rex. After `sbx stop`, connecting
  starts the sandbox again, and what is left of the sessions.

  **Result (2026-12-25).** With nothing attached, a loop in a tab ran on and
  the sandbox stayed `running` for the 90 seconds watched (with
  `long-running@1`; not compared without it). Checked with the CLI, not by
  quitting the app. After `sbx stop`, `rex -S HOST ls` started the sandbox in
  2.8 seconds. Sessions, tabs, labels and block IDs were back, each with a new
  shell; the running program was not.

Done when each box has its result next to it and the owner has seen P1.

### Phase 1: the kit

- [x] **1.1** `kits/rex/` as designed.
- [x] **1.2** `tests/rex-kit.test.sh`: `rex-install` with a fake `curl`
  (right digest, wrong digest, already installed, each architecture, the
  `rex-open` link, and `/etc/environment`: line added once, other lines kept,
  no newline at the end of the file) and the
  snippet under a POSIX `sh` with a fake `rex` (non-interactive, no
  `REX_BLOCK`, first pane, split, `autostart=false`, the RK5 command of each
  agent, unknown agent, hostile
  environment values). Shell files get a shebang, so `scripts/test` lints
  them.
- [x] **1.3** `rex` in `release.yml` (dispatch options, `all`, changed
  images, folder), `ci.yml` (`all`, changed images, folder) and
  `scripts/image-size`. Release notes print `sbx run IMAGE`, which is wrong
  for a mixin: print `--kit IMAGE` for `mise` and `rex`.
- [x] **1.4** `docs/kits/rex.md`, and rows in `docs/README.md`,
  `docs/image-size.md`, `docs/release-workflow.md` and `docs/plan.md`
  (decision D14, a phase with the probe results).
- [x] **1.5** `sbx kit validate ./kits/rex`, then the Goal's first two
  points by hand from the local folder (`--kit ./kits/rex`). Its hook runs
  before mise's there, and should run after it once published, so check the
  published order in 3.7.

  Result (2026-12-26, arm64, Rex 1.0.1 on both sides): valid, and `claude`,
  `codex`, `omp` and `agy` did what the Goal says, with and without mise,
  driven by the host's `rex` CLI. `omp` and `agy` came up at their sign-in
  screens. The shell after quitting `omp` was seen with mise only. The Rex app
  was not tried with this kit; 3.7 covers it. Details:
  [kits/rex.md](kits/rex.md#checked).

Merging releases `rex` 1.0.0. The owner then sets the new GHCR package to
**Public**. Done when a clean machine can pull `rex:1`.

Result (2026-12-26): `rex` 1.0.0 is released (PR #54), and its manifest
downloads from GHCR without signing in.

### Phase 2: drop `--rex` (CLI 1.34.0)

- [x] **2.1** `run.rs`: `--rex` prints one line (ignored; use the `rex` kit
  to open a sandbox in Rex; link to the guide) and sets nothing. It must not
  fall through to `sbx create`. Remove `RunArgs::rex` and the `rex`
  parameter of `delegation_reg::extra_args`.
- [x] **2.2** `main.rs`: `rex` in `McpServeArgs` gets `hide = true` and is
  ignored, with a line on stderr (stdout is the protocol).
- [x] **2.3** `mcp.rs`: remove `RexPane`, `TabCommand`, `rex()`,
  `rex_allowed`, `RexFailure`, `oldest_session`, the `REX_*` constants,
  `start_pane`/`end_pane`, `ChatTarget::Opening`, and `Sink`'s view with
  `TerminalSafe` if nothing else uses it. `mode: "chat"` with no open chat
  always gives today's refusal.
- [x] **2.4** `init.rs`: add `rex` to `NAMED_KITS`. The interactive picker
  preselects **every** named kit today, so make `mise` the only default.
- [x] **2.5** Tests: remove the pane and chat-opener tests and the fake
  `rex`. Add: `run --rex` prints the note and reaches neither `sbx create`
  nor the registration; `mcp --caller X --rex` starts and answers
  `tools/list`; refresh still handles a registration with `--rex`; `init
  --kit rex`; `rex` not preselected.
- [x] **2.6** Bump `cli/Cargo.toml`.

  Result (2026-12-26): `scripts/test` passes. `mcp refresh` keeps `--rex` in a
  registration that has it (RK8: unchanged arguments); `run --ask` registers
  again without it. `SBX_REX_KIT` overrides the kit's reference, as
  `SBX_MISE_KIT` does.

Done when `rg -i '\brex\b' cli/src` finds only the ignored flag, its note
and the kit's name.

### Phase 3: docs with examples (same pull request as Phase 2)

- [x] **3.1** New page `guides/rex-kit.md`, in `docs-nav.ts` after the mise
  kit, from the [draft](#draft-of-the-guides-examples) below. It **opens**
  with what the sandbox can do to your Mac (P1): the SSH agent and
  `ssh.agentForwardingEnabled`, then keeping Remote Control off, and why.
  Then: what you get, set up once, open a sandbox, examples, options, limits
  (the device policy does nothing with Rex 1.0.1), troubleshooting.
- [x] **3.2** `guides/delegation.md`: remove the `--rex` row, "Watch runs in
  Rex", "A new chat in Rex, on a Mac", the pane paragraph and the Rex item
  in "How it stays contained". Keep `tail -f` as the way to watch.
- [x] **3.3** `reference/cli.md`: remove `--rex` from the `run` synopsis,
  both tables and the examples; say it is accepted and ignored beside
  `--no-op-token`. `check-docs.mjs` requires that mention, because it
  reads `run`'s flags from `run.rs`. It keeps one list of flags for all
  commands, so it can't catch a stale `--rex` under `mcp`, where the flag is
  hidden: check that by hand. `reference/mcp-tools.md`: `mode`.
- [x] **3.4** The kit in `reference/templates.md`, `guides/projects.md`
  (`--kit rex`), `docs/index.md`, `project/contributing.md` and
  `project/releases.md`.
- [x] **3.5** `README.md` ("What's included", a short Rex example, the two
  delegation paragraphs, the repo layout), `skills/sbx-tools/SKILL.md` (two
  `--rex` mentions out, the kit in) and `AGENTS.md`.
- [x] **3.6** `docs/delegation-plan.md`: mark DL11 and Phase 8 superseded by
  this plan; leave their history. This page's status, and its row in
  `docs/README.md`.
- [x] **3.7** Run every example in the guide against the released kit, and
  check that its install hook works after mise's (P6) and that the Rex app
  opens the sandbox, then `pnpm check` and `scripts/test`.

  **Result (2026-12-26; released `rex:1`, sbx v0.57.0, a build of CLI
  1.34.0).** Every example with the kit was run. `omp` ran with a throwaway
  folder over its kept sign-ins. Not run, because they change the owner's setup:
  `sbx settings set ssh.agentForwardingEnabled false`, and `sbx setup ssh` and
  `sbx-tools setup` again. sbx-tools ran without config sync and delegation;
  its default form was a dry run.

  - Right as written: `rex hosts add` and `remove`, `ssh NAME.sbx whoami`
    (`agent`), `rex version`, `rex.autostart=false`, and `init` with both kits.
    The sandbox still ran a minute after the first agent was quit.
  - Wrong, now corrected in the guide and the draft below:
    - `sbx rm` fails on a running sandbox, and the kit keeps it running:
      `sbx stop` first. `sbx rm` then asks for confirmation.
    - Plain `sbx run omp` and `sbx run agy` fail (`"omp" is not an existing
      sandbox, known agent…`): the short names need sbx-tools. The full image
      reference works with plain sbx, without the mise kit.
    - Plain sbx refuses `--kit` on an existing sandbox; sbx-tools 1.34.0
      re-attaches. Come back with `sbx run claude`, no `--kit`.
    - Only sbx-tools adds the mise kit; plain sbx doesn't.
  - Also found: `rex -S NAME new` prints a session ID and opens no window; folder
    names are normalised, so take the name from `sbx ls` (plain sbx keeps a
    `.`, `run::sanitize_name` in sbx-tools makes it a `-`); `sbx env run`
    asks to approve a plan; after a stop, every restored tab starts a new
    agent, even one where it had been quit.
  - Hook order: confirmed (P6).
  - Quitting to a shell: run for `claude` only. `omp` and `agy` started at
    their setup and sign-in screens.
  - Rex for Mac with the released kit: checked by the owner on a `claude`
    sandbox, with Remote Control off. **Add Remote Host…** opened it, a new tab
    started Claude, a split gave a shell in the project, and quitting Claude
    left a shell.

## Draft of the guide's examples

Run in 3.7 and corrected from its result. The guide itself is the current text.

**Before you connect.** This comes first in the guide:

> - sbx lets some sandboxes, such as `claude` and `codex`, use your Mac's SSH
>   agent, with or without this kit. Code in the sandbox can list your keys
>   without asking you. If you don't want that, turn off sbx's
>   `ssh.agentForwardingEnabled` setting.
> - Keep **Remote Control** off in Rex (Settings > General > Client Info)
>   while you are connected to a sandbox. It is off by default. When it is on,
>   programs in the sandbox can make Rex act on your Mac.

**Set up once.** `sbx-tools setup` already allows this project's kits.

```console
$ sbx setup ssh
```

**Open a project in Rex.** Create the sandbox with the kit:

```console
$ cd ~/dev/my-project
$ sbx run claude --kit ghcr.io/ricardodantas/sbx-tools/rex:1
```

In Rex, open the command palette, choose **Add Remote Host…** and enter
`ssh://claude-my-project.sbx`. Or, with the `rex` CLI:

```console
$ rex hosts add my-project ssh://claude-my-project.sbx
```

Then open the host in Rex. `rex -S my-project new` only starts a session and
prints its ID.

You can now quit the agent in the first terminal; the sandbox keeps running.
Come back to it with `sbx run claude`, without `--kit`.

**Day to day.**

| I want to | Do this |
| --- | --- |
| Start another agent on the same files | New tab |
| Run tests beside the agent | Split the tab |
| Stop the sandbox | `sbx stop claude-my-project` |
| Start it again | Connect to it in Rex |
| Remove it from Rex and sbx | `rex hosts remove my-project`, `sbx stop claude-my-project`, then `sbx rm claude-my-project` |

**Another agent** (through sbx-tools; plain sbx needs
`ghcr.io/ricardodantas/sbx-tools/omp:1` in place of `omp`):

```console
$ sbx run omp --kit ghcr.io/ricardodantas/sbx-tools/rex:1
```

**Only shells, no agent started for you:**

```console
$ sbx run claude --kit ghcr.io/ricardodantas/sbx-tools/rex:1 --kit-arg rex.autostart=false
```

**For everyone on a project**, in its `sbxenv.yaml`:

```console
$ sbx-tools init --agent claude --kit mise --kit rex --yes
```

**A sandbox you already have.** Kits are added when a sandbox is created, so
make it again. This deletes what is inside it, chat history included; your
project folder stays.

```console
$ sbx stop claude-my-project
$ sbx rm claude-my-project
$ sbx run claude --kit ghcr.io/ricardodantas/sbx-tools/rex:1
```

**Watch a delegated run**, in place of `--rex`, in any terminal:

```console
$ tail -f ~/.cache/sbx-tools/delegations/dlg-omp-my-project.log
```

**Rex can't connect.** Check each step:

```console
$ sbx ls
$ ssh claude-my-project.sbx whoami
$ sbx exec claude-my-project /home/agent/.local/bin/rex version
```

## Risks

| Risk | Answer |
| --- | --- |
| The agent reaches the host through the Rex app | Refused while Remote Control is off (P1); opt-in kit; the guide opens with keeping it off. With it on: not tested |
| The agent uses the host's SSH keys through sbx's forwarding | Accepted by the owner on 2026-12-26. Not caused by the kit; the guide opens with it and names `ssh.agentForwardingEnabled` |
| Someone relied on panes or the chat opener | The flag still parses and its note points to the guide, which gives the `tail -f` replacement |
| The pinned Rex falls behind the app | Bump by hand, which releases a new kit. If P3 shows versions must match closely, add Rex to `acp-watch` |
| Superlogical removes old archives, so new sandboxes fail to create | Old preview builds still download (P3). If that ends, fall back to the channel's current release with its published digest, and say so in the kit's doc |
| Kits, `long-running@1` and `sbx setup ssh` are experimental | Checked against sbx v0.57.0; `sbx kit validate` before each pull request |
