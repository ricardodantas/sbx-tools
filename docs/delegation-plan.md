# Plan: delegation on by default, and agents that talk in open chats

Status: **proposed** (2026-12-16), nothing built. Written against sbx
v0.56.0, Rex for Mac and sbx-tools CLI 1.21.0. Builds on D11 and phases 6,
10, 11 and 12 in [plan.md](plan.md). The owner approved driving delegated
agents over ACP, the Agent Client Protocol (DL17), and two new templates,
`claude-acp` and `codex-acp`, that carry the ACP adapters for claude and
codex (DL19). The owner's remaining calls (DL1, DL2, DL6, DL8, DL11, DL22
and DL23) were made on 2026-12-16 and are recorded in the decisions. Facts
marked **verified** come from the code, from `--help` on the owner's host,
or from vendor docs and the ACP registry ([References](#references)); facts
marked **probe** must be checked in Phase 0 before the phase that relies on
them starts.

**Superseded in part (2026-12-26, CLI 1.34.0):** sbx-tools no longer runs
`rex`. DL11 and Phase 8, and every mention below of a Rex pane or of `--rex`,
describe CLI 1.33.0 and earlier. The flag is accepted and ignored;
`mode: "chat"` with no open chat is always refused; `tail -f` on the log is the
way to watch a run. See [rex-kit-plan.md](rex-kit-plan.md).

## Goal

Two things:

- **A. Delegation needs no setup.** An agent started with `sbx run AGENT`
  (through sbx-tools) can be asked "ask codex to review this" and it works.
  No `sbx mcp add`, no `--static-mcp`, no `sbx mcp load`, no `--allow-root`.
- **B. Agents talk in chats the user can see.** When the user has a codex
  chat open and asks claude to "ask codex", the question appears in the
  codex chat as a message, codex answers there, and the answer goes back to
  claude. The user follows both sides live, on macOS and Linux.

Done when:

- after `sbx-tools setup`, a new `sbx run claude` in a project lists
  `delegate` among its tools, and "ask codex to review the changes in this
  repo" returns codex's answer, with the delegated agent working in the
  same project folder;
- with `sbx run codex` open in a second terminal on the same project, the
  same request shows up in that codex chat, codex answers there, and claude
  gets the answer;
- with no codex chat open, the request still works: the delegated agent
  runs over ACP, its answer comes back structured, and the user can follow
  a readable transcript of the run in a log or a Rex pane;
- no sandbox gets the Rex socket, a host shell, or a socket of any kind
  from the host, and no delegated agent can read or write a host file
  through the broker (D11 holds);
- `scripts/test` and `pnpm check` (in `website/`) pass.

## Problem

### Today's steps (from the docs)

From the [delegation
guide](../website/src/content/docs/docs/guides/delegation.md) and
[SKILL.md](../skills/sbx-tools/SKILL.md):

1. Register the server on the host, choosing roots up front:

   ```console
   $ sbx mcp add sbx-tools --command sbx-tools --args mcp,--allow-root,$HOME/dev
   ```

2. Start the caller with the server, or load it into a running sandbox:

   ```console
   $ sbx run omp --static-mcp sbx-tools
   $ sbx mcp load sbx-tools --sandbox omp-myproject
   ```

3. Ask the agent, which must pass an absolute `workspace` inside a root, or
   the task runs in an empty scratch folder.
4. The agent calls `delegate`, then `delegation_result` again and again
   (each call waits at most 40 seconds) until the answer is ready.
5. To watch, `tail -f ~/.cache/sbx-tools/delegations/<sandbox>.log`, or
   register with `--rex` and watch a Rex pane (visible on a Mac only; gone
   since CLI 1.34.0).
6. To change roots, add sandboxes or turn on Rex: `sbx mcp rm` and
   `sbx mcp add` again, then `sbx mcp load` in every sandbox that had it.

### Why it is too much

- Three host commands before the first question, and the user has to know
  the MCP gateway exists. `--static-mcp` only works at creation, so an
  existing sandbox needs a different command.
- The server can't tell which sandbox calls it (stdio servers get no caller
  identity, plan Phase 11), so it can't default to the caller's project.
  The user picks broad roots (`$HOME/dev`) once, or gets a scratch folder.
- The delegated agent runs headless with one command shape per agent
  (`claude -p`, `codex exec`, `copilot --prompt=`, ...). The answer is the
  tail of its stdout, and the log is raw terminal output. The user sees a
  log or a Rex pane, not a chat, and can't step in.
- A chat the user already has open for that agent is never used.

## Findings

| # | Finding | Source |
| --- | --- | --- |
| F1 | `--static-mcp` takes a list (comma or repeated), is fixed at creation, and `none` means no servers. What a sandbox gets **without** the flag is not documented. | `sbx create --help` (verified); default: **probe P1** |
| F2 | `sbx mcp load NAME --sandbox S` adds a server to a running sandbox; agents see the tools at once (`tools/list_changed`); a stopped sandbox gets it at its next start. `sbx mcp unload` exists. | `sbx mcp load --help`, `sbx mcp --help` (verified) |
| F3 | Local (stdio) servers run on the host "with your full permissions". Only remote (`--url`) servers can get the caller's identity (`--sandbox-identity-headers`: `X-SBX-Sandbox-Name`). | `sbx mcp add --help` (verified) |
| F4 | `sbx mcp add` over an existing name replaces it, and sandboxes that had it loaded fail closed until loaded again. | plan Phase 12 (verified) |
| F5 | `sbx-tools run` builds `sbx create` in `run::prepare` and then `exec`s `sbx run --name NAME` (`cli/src/run.rs`, `prepare`, `cmd_run`). The delegation server calls the same `prepare` with `--static-mcp none` in `create_flags` (`cli/src/mcp.rs`). | code (verified) |
| F6 | `sbx attach` is cloud only; `sbx exec` sessions can't detach or join a running process. sbx has no way to send input to an agent that is already running. | `sbx attach --help`, `sbx exec --help` (verified) |
| F7 | Rex can type into a pane (`rex send -b BLOCK 'text'`, `rex send-key -b BLOCK enter`) and read it (`rex capture -b BLOCK`), but has no idle signal, and panes show only in Rex for Mac. | `rex --help`, `rex skill show` (verified); plan Phase 6 |
| F8 | No sbx-tools image has tmux. sbx's own agent images are not ours to change. | grep of `templates/`, `kits/`, `shared/` (verified) |
| F9 | Session transcripts are internal formats: claude JSONL under `~/.claude/projects/`, codex `rollout-*.jsonl` plus a SQLite index, opencode a SQLite database. The others are unknown. | host files and source (verified for those three) |
| F10 | sbx writes an `mcp-gateway` entry for claude, codex, copilot, devin, kiro and opencode; omp and agy add it in `sbx-launch`; cursor needs approval; docker-agent and droid get none. | plan Phase 15, delegation guide (verified) |
| F11 | sbx-tools ships for macOS and Linux only (`cli-release.yml` targets). | code (verified) |
| F12 | The delegation server's limits (4 running tasks, 12 sandboxes) are per server process. | `cli/src/mcp.rs` (verified) |
| F13 | **ACP covers all 11 agents.** Native: copilot (`--acp --stdio`, public preview), cursor-agent (`cursor-agent acp`), devin (`devin acp`), docker-agent (`serve acp`), droid (`droid exec --output-format acp-daemon`, in the ACP registry but not in Factory's CLI reference), kiro (`kiro-cli acp`), opencode (`opencode acp`), omp (`omp acp`, not in the registry), agy (`agy acp`). claude and codex through adapters co-authored with the vendors: claude-agent-acp and codex-acp (F22, F23). | vendor docs and the ACP registry, 2026-12-16 (verified on paper; no CLI was run: **probe P10**) |
| F14 | ACP is JSON-RPC over the agent's stdin and stdout. The client sends `initialize`, `session/new` (with a `cwd` and MCP servers), `session/prompt`; the agent streams `session/update` notifications (message chunks by `messageId`, tool calls, plans) and answers the prompt with a `stopReason`. The agent may ask the client `session/request_permission`, and file or terminal requests only if the client advertised those capabilities. `session/load` replays a session's history to the client. | ACP spec and the Rust SDK docs (verified) |
| F15 | **ACP does not show messages in a TUI the user already has open.** They show in the ACP client, which would be our broker. | ACP spec (verified) |
| F16 | Live-in-open-chat paths are agent-specific: opencode v2's shared server (`opencode run --session <id>`; live view unconfirmed); codex's app-server daemon with `codex queue --thread <id> --resume` and a TUI watching through `codex --remote`; claude background sessions (`claude --resume <id> "msg"`, refused while waiting on a question or when output is piped) and channels (research preview); Antigravity Remote Control. None is checked inside an sbx sandbox. | each vendor's docs and help (verified on paper; **probe P15 to P17**) |
| F17 | A2A is native only in docker-agent (`serve a2a`). `a2aproject/a2a-serve` bridges other agents to A2A, but drives them over ACP underneath. (IBM's older "ACP", the Agent Communication Protocol, merged into A2A; it is not the Agent Client Protocol.) | A2A project docs (verified on paper) |
| F18 | **MCP can't drive agents.** All 11 are MCP clients, so the calling side stays MCP. Only claude (`claude mcp serve`) and docker-agent serve themselves as MCP servers, and codex removed `codex mcp-server`. | vendor docs (verified on paper) |
| F19 | A Rust SDK exists: the `agent-client-protocol` crate, major version 5, async, with a `process` feature for launching agents, `Client.v1().connect_with(...)`, `SessionSetup` and `read_update`. A protocol v2 is behind an unstable feature. | rust-sdk docs through Context7 (verified) |
| F20 | The mise kit (on every sandbox `sbx-tools run` and the delegation server create, unless `--no-mise`) bakes node, allows `registry.npmjs.org`, and installs lazy tools into a `host-mount@1` cache shared across sandboxes, once per machine (`npm:@bunny.net/cli` is already one). `extras.mise.toml` is copied into a sandbox only once, at first start. | [kits/mise.md](kits/mise.md) (verified) |
| F22 | **claude-agent-acp ships standalone Linux binaries.** Each GitHub release (v0.118.1 checked) attaches `linux-x64`, `linux-arm64` and `-musl` variants as `.tar.gz`, about 200 MB each. Each holds `claude-agent-acp` and the Claude CLI (`claude`) it runs, to be kept in one folder; `CLAUDE_CODE_EXECUTABLE` points it at another Claude CLI (Claude Code 2.1.327 or later). No Node needed; built with bun. The bundled CLI comes from `@anthropic-ai/claude-agent-sdk-linux-*` 0.3.347. `claude-agent-acp --cli auth login` runs the bundled CLI's sign-in. The release publishes **no checksum file**, but GitHub's release API gives a `sha256` digest per asset. | the repo's README and release v0.118.1; asset digests from `gh api .../releases/tags/v0.118.1` (verified) |
| F23 | **codex-acp is npm only.** v2.16.1 is TypeScript (`@agentclientprotocol/codex-acp`); the GitHub release has no binary assets, but `package.json` has `bundle:linux-x64` and `bundle:linux-arm64` scripts (`bun build --compile`). The npm package depends on its own `@openai/codex`; `CODEX_PATH` points it at another codex binary. It starts the Codex App Server and translates to ACP. | the repo at v2.16.1 (verified); release assets via `gh release view` (verified: none) |
| F24 | Sizes today: omp 290 / 278 MB, agy 154 / 145 MB; Claude Code was about 150 MB when it was dropped from the omp template. `release.yml` and `ci.yml` list the images by name (`for t in omp agy`, `image: [mise, omp, agy]`), and `scripts/image-size` has one budget per name, so a new template is not picked up by itself. | [image-size.md](image-size.md), `.github/workflows/release.yml`, `ci.yml`, `scripts/image-size` (verified) |
| F25 | A new template touches: `stage::TEMPLATES` (`cli/src/stage.rs`, today `["omp", "agy"]`), a row in `agents::AGENTS` (`cli/src/agents.rs`), the supported-agents page and the README's "Supported agents" (a Rust test and `check-docs.mjs` compare them with the rows), `init`'s agent list, the `shell-init` routing (D9), and `agent_of_sandbox` in `cli/src/mcp.rs`, which reads a template image reference as the template it names. `kit.allowedSources` already allows the `ghcr.io/ricardodantas/sbx-tools/` prefix. | code and AGENTS.md (verified) |
| F21 | Unconfirmed: cursor's current resume flag (cursor's CLI docs now redirect to xAI Grok Build docs); kiro `session/load` (docs say yes, a registry probe reported no capabilities); opencode's live view; droid's ACP mode outside the registry. | research notes (**probes P11 to P17**) |

## Decisions

Each has a recommendation. **Decided (2026-12-16)** records the owner's
choice; every decision that needed the owner is now made.

### Delegation on by default (goal A)

| # | Question | Recommendation |
| --- | --- | --- |
| DL1 | How delegation becomes default | `sbx-tools run` gives each sandbox its own registration, `sbx-tools-<sandbox>`, with `--command sbx-tools --args mcp,--caller,<sandbox>`, and creates the sandbox with `--static-mcp sbx-tools-<sandbox>` (added to any set the user passed). On re-attach, a sandbox without it gets `sbx mcp add` + `sbx mcp load` once, with one line saying so. The `--caller` argument is written by the host, so a sandbox can't claim to be another. Rejected: one shared `sbx-tools` registration added by `setup` (no caller identity, so no per-project default, F3); a host HTTP server with identity headers (needs a long-running service, a port and a shared secret). **Decided (2026-12-16)**: per-sandbox registration with `--caller`, as recommended. If P1 to P3 show it can't work, it goes back to the owner |
| DL2 | Default allowed folders | The caller's own read-write workspaces, read from `sbx ls --json` when the server starts. A delegated agent gets no folder the caller can't already write. Without `workspace`, `delegate` uses the caller's primary workspace (today: an empty scratch folder). `workspace: "scratch"` still asks for one. Read-only mounts of the caller never become roots. A registration without `--caller` (the old manual one) keeps today's behaviour. **Decided (2026-12-16)**: the caller's own read-write workspace by default, as recommended |
| DL3 | Opt-outs | `sbx-tools run --no-delegate` and `SBX_TOOLS_DELEGATE=0` skip the registration and the `--static-mcp` entry. A user's `--static-mcp none` wins (nothing added). `setup` gets no new step: registrations are made per sandbox |
| DL4 | Recursion and limits | Sandboxes the server makes keep `--static-mcp none`, so a headless delegate can't delegate. The 4-running and 12-sandbox limits move from per process to per host user: counted in the shared state folder under a lock file, since every sandbox now has its own server process (F12). Chat asks (DL8) carry a depth: at most 2 hops, and an ask that would close a cycle is refused |
| DL5 | How the caller learns it can delegate | The server's `instructions` and the `delegate` description name the trigger phrases ("ask codex ...", "get a second opinion from ...") and, for a `--caller` server, the caller's workspace. `list_delegations` also lists the chats it can ask (DL8). `delegate` waits up to 30 seconds before returning, so a short question comes back in one call; longer runs still poll `delegation_result`. The synced `sbx-tools` skill gets a two-line "asking other agents" section |

### Driving the delegated agent over ACP (headless runs)

| # | Question | Recommendation |
| --- | --- | --- |
| DL17 | How a headless delegated run talks to the agent | **ACP, with the broker as the ACP client.** The delegation server (the broker, on the host) runs `sbx exec -i -w WS SANDBOX <ACP command>` and speaks JSON-RPC over that pipe: `initialize`, `session/new` (`cwd` = the workspace, no MCP servers), `session/prompt` with the task, then `session/update` until the prompt's `stopReason`. The answer is the agent's message text of that turn, assembled by `messageId` (F14); no stdout parsing. `AGENTS` in `cli/src/mcp.rs` gets one ACP command per agent (table below); each row keeps its headless command as a fallback until that agent's ACP probe passes (an `acp_checked` field picks one), and the headless command is removed once ACP passes end to end. **The broker advertises no `fs` and no `terminal` capability**, so the agent uses its own tools inside the sandbox and can never read or write a host file through the broker; any other agent-to-client request gets a JSON-RPC error. The ~50-second gateway limit is handled as today: the ACP connection lives in the run's background thread, where the `sbx exec` child lives now; `delegate` and `delegation_result` read what has arrived and return within 40 seconds. On timeout the broker sends `session/cancel`, waits 5 seconds, then kills the exec. For `agent: claude` and `agent: codex`, the sandbox the server creates comes from the `claude-acp` and `codex-acp` templates (DL19). Model: the agent's `--model` flag on the ACP command line where it takes one, else the session's model option if the agent advertises one (P10), else refused with a clear message. Follow-ups: the session stays open 10 minutes after a turn; `delegate` with `follow_up: <run name>` sends the next `session/prompt` to it (or `session/load` after the process ended, where the agent supports it). Approved by the owner |
| DL18 | `session/request_permission` | Follow the sandbox's own mode. In a `dlg-` sandbox, which the server creates with tool use approved (today's headless flags; the sandbox is the boundary), the broker picks the request's `allow_once` option, and sets a session mode that approves everything when the agent offers one, so fewer requests arrive. In one of the user's own sandboxes (`--allow-sandbox`), a request means the user's own config didn't approve that tool, so the broker picks `reject_once` and the run's result lists each denied request ("codex asked to run `npm install`; denied"). With no option of the right kind, it answers `cancelled`. Every request and answer goes in the run's transcript |
| DL19 | How claude and codex speak ACP | **Two workload templates, `claude-acp` and `codex-acp`** (replaces "install the npm adapters on first use with `mise exec`", now fallback (a)). Both build on the shared base at the omp and agy digest ([image-size.md](image-size.md) rule 2). **`claude-acp`**: the pinned claude-agent-acp release archive for `TARGETARCH` (glibc), checked against a `sha256` pinned in the descriptor args, since releases publish no checksum file (F22); the digest comes from GitHub's release API. Both files stay in one folder (`/usr/local/libexec/sbx-tools/`), not stripped (rule 8: bun binaries), with `claude` and `claude-agent-acp` on `PATH` as `sbx-agent` links (plan Phase 17), so `sbx-launch` runs first and the adapter still finds the real `claude` beside it. `sbx-launch` does Anthropic access as omp does ([templates/omp.md](templates/omp.md#anthropic-access)), adds the gateway entry, and syncs config from claude's rows in `agents::AGENTS`. Interactive entrypoint: the bundled `claude`. ACP command: `claude-agent-acp`. **`codex-acp`**: the official codex release binary, plus a codex-acp single binary we build with `bun build --compile` in CI from a pinned tag, run with `CODEX_PATH` set to the image's codex, so there is one codex (rule 11). Interactive entrypoint: `codex`. ACP command: `codex-acp`. Sign-in through sbx's proxy for a third-party codex template is unknown (P22); if it fails, codex signs in inside the sandbox, kept in a kit-managed auth folder (D6). **Names** (decided 2026-12-16: they stay separate names; `sbx run claude` keeps meaning sbx's own claude): sbx owns `claude` and `codex`, so `sbx run claude-acp` and `sbx run codex-acp` go through the D9 shell function and `sbx-tools run`. The built-in `claude` and `codex` stay supported for chats. When the delegation server creates a sandbox for `agent: claude` or `codex`, it uses the template; the `agent` names callers pass don't change. If the user's open chat is the built-in claude or codex (no ACP there), the relay (DL6) or the agent's live path (DL22) still delivers into it; only headless runs need the template. An older `dlg-claude-*` sandbox made from sbx's own image runs headless until removed. **Versions** (D7): claude's version follows the adapter release, codex-acp follows its tag and codex its release, all pinned in descriptor args, bumped by PR; a watcher workflow opens one PR per upstream version (DL23). **Fallbacks, in order**: (a) a thin `acp` mixin kit on sbx's built-in images: a launcher and network policy, the adapter downloaded on first use into a `host-mount@1` cache, `CLAUDE_CODE_EXECUTABLE` and `CODEX_PATH` pointing at the image's own binaries (the `mise exec npm:...` idea, P11); (b) the broker speaks claude's own `--input-format stream-json --output-format stream-json` and `codex app-server` directly, without adapters; (c) today's headless commands. Approved by the owner |
| DL20 | ACP client code | A small hand-written client over `serde_json`, like the hand-written MCP server in `cli/src/mcp_common.rs`: `initialize`, `session/new`, `session/load`, `session/prompt`, `session/cancel`, the `session/update` and `session/request_permission` handlers, an error for everything else. ACP protocol v1 only. It keeps the CLI free of an async runtime (it uses threads today). Alternative: the `agent-client-protocol` crate 5.x with the `process` feature (F19); revisit if the hand-written subset grows past the messages above or v2 lands |
| DL21 | What the user sees of a headless run | The run's log becomes a readable transcript rendered from `session/update`: the task, the agent's messages as text, one line per tool call (`> tool: <title> [status]`), plan entries, permission requests and answers, and the stop reason. Thoughts are one line each. Control characters stay stripped. `tail -f` and the existing Rex pane (`--rex`) follow this transcript instead of raw terminal output (the pane was removed in CLI 1.34.0). The raw JSON-RPC goes to `<sandbox>.acp.jsonl` beside it, capped at 10 MB, for debugging |
| DL23 | Keeping `claude-acp` (and `codex-acp`) on every upstream version | **A watcher workflow, `.github/workflows/acp-watch.yml`, that opens one PR per new upstream version.** **Watching:** GitHub can't subscribe to another repo's releases, so it polls: hourly `schedule`, `workflow_dispatch`, and a `push` to `main` that changes `templates/claude-acp/**` (so the next version's PR opens right after the previous one merges). It reads `gh api repos/agentclientprotocol/claude-agent-acp/releases`, skips drafts and prereleases (the `preview` channel), and compares with the version pinned in `templates/claude-acp/claude-acp.yaml`. **Every version, one at a time:** it takes the oldest stable release newer than the pin and opens a PR for it; while a bump PR for that image is open, it opens no other. Several releases between polls become one PR each, in ascending order, each merged and released before the next opens. Why one PR at a time rather than one PR per version at once: every bump edits the same lines, so parallel PRs would conflict, and only a merge to `main` ships an image (release.yml), so each upstream version gets its own CI run, its own image release and a readable history. The cost is latency during a burst: one version per merge, not one per poll. **Assets not there yet** (upstream attaches binaries after the tag): no PR, a notice in the run log, retried next poll; after 24 hours still missing, it counts as a failure (below). **Pinning:** the PR sets the adapter version and the `linux-x64` and `linux-arm64` `sha256` digests (the asset's `digest` field) in the descriptor args, after downloading both archives and checking each digest with `sha256sum` (never run, then deleted). Title `claude-acp: claude-agent-acp <version>`; body links the upstream release notes and `CHANGELOG.md` at that tag, and the bundled Agent SDK version from upstream `package.json` at that tag. Branch `acp-watch/claude-agent-acp-<version>`. **Token:** PRs and pushes made with the default `GITHUB_TOKEN` trigger no other workflow, so `ci.yml` would not run on the PR and `release.yml` would not run on the merge. Use a GitHub App installed on this repo only (contents and pull requests write), with a short-lived token from `actions/create-github-app-token`; the App also turns on auto-merge, so the merge push is the App's and triggers `release.yml`. Fallback: a fine-grained PAT as a repo secret. Rejected: calling `ci.yml` and `release.yml` from the watcher with `workflow_call` or `workflow_dispatch` (two release paths to keep in step). **Shipping:** merging ships the image. Recommended: the watcher enables auto-merge, and the PR merges once CI passes: the build, the size budget, and a smoke test that runs `claude --version` and `claude-agent-acp --version` inside the built image for both platforms. That needs the repo's auto-merge setting (off today) and branch protection on `main` with those checks required (none today). **Decided (2026-12-16): auto-merge once CI passes.** Mitigations for unreviewed upstream changes: the smoke test and the size budget must pass; an easy pause (the repo variable `ACP_WATCH_PAUSED=1` makes the watcher open no PRs and enable no auto-merge, or disable the workflow in the Actions tab); rollback by reverting the bump commit, which ships the previous adapter as the next image version. **Image versions:** our tags stay `claude-acp-v<our version>` (release.yml's minor bump). The adapter version and the Agent SDK version go into OCI labels (from descriptor args); `release.yml` adds both, and the Claude Code version from the smoke test's `claude --version`, to the release notes, so users can map one to the other. **Concurrency and idempotency:** `concurrency: acp-watch` without cancelling; no PR for a version that already has a branch or PR (open, closed or merged) or is at or below the pin; a closed, unmerged PR means "skip this version" and the watcher moves on to the next; no PR when nothing changed. **Scope:** a small list, one matrix entry per watched source: `claude-agent-acp` releases for `claude-acp`; for `codex-acp`, `agentclientprotocol/codex-acp` tags (pin the tag's commit, since CI builds it from source) and `openai/codex` stable releases (version plus per-arch digests) as separate entries. **Security:** top-level `permissions: {}`, each job only what it needs, every action pinned by SHA as the other workflows are. Only the version and digests come from upstream, each validated before it is written (`^v?[0-9]+\.[0-9]+\.[0-9]+$`, which also rejects prerelease suffixes, and `^sha256:[0-9a-f]{64}$`), with asset names from a fixed list. Downloaded files are never run in the watcher; the only place they run is the CI smoke test, inside the built image. **Failure visibility:** one issue, "acp-watch failing", opened or commented on by the watcher when a run fails and closed by the next success. Chosen over Actions e-mail, which goes only to whoever last changed the schedule and is easy to miss |

ACP command per agent (after `sbx exec -i -w WS NAME`). All need P10.

| `agent` | ACP command | Source | Notes |
| --- | --- | --- | --- |
| omp | `sbx-launch omp acp` | omp (not in the registry) | through `sbx-launch`, as the headless command, so older images work |
| agy | `sbx-launch agy acp` | Antigravity docs, registry | as omp |
| claude | `claude-agent-acp`, in a `claude-acp` sandbox | claude-agent-acp | template (DL19); probe P20, not P10 |
| codex | `codex-acp`, in a `codex-acp` sandbox | codex-acp | template (DL19); probe P21 and P22, not P10 |
| copilot | `copilot --acp --stdio` | GitHub docs | public preview |
| cursor | `cursor-agent acp` | registry | |
| devin | `devin acp` | registry | |
| docker-agent | `docker-agent serve acp` | docker-agent docs | which agent file it serves (`default` today): P10 |
| droid | `droid exec --output-format acp-daemon` | registry only | not in Factory's CLI reference |
| kiro | `kiro-cli acp` | Kiro docs, registry | `session/load` unconfirmed (F21) |
| opencode | `opencode acp` | opencode docs, registry | |

### Chats the user can see (goal B)

| # | Question | Recommendation |
| --- | --- | --- |
| DL6 | Universal mechanism for chats the user can see | A **host-side terminal relay** in `sbx-tools run`: instead of `exec`ing `sbx run --name NAME`, sbx-tools runs it on a pseudo-terminal it owns, passes the user's keys and the screen through unchanged, and listens on a host socket where the delegation server can hand it a message to type. Works for every agent's TUI, on macOS and Linux, with no image change and no Rex. ACP can't do this (F15). **Decided (2026-12-16)**: the relay is on by default once Phase 0 passes for every agent; `--no-chat` (or `SBX_TOOLS_CHAT=0`) opts out |
| DL22 | Per-agent live paths | **Decided (2026-12-16): opt-in, with `sbx-tools run --live`** (changed from the recommendation of on by default). Without the flag, `sbx run claude`, `codex` and `opencode` start as today and receive questions through the relay (DL6). With `--live`, and only for an agent whose probe passed, `sbx-tools run` starts the agent in a mode that lets a message reach the open chat through the agent's own mechanism (F16): **opencode** (the TUI and the broker share opencode's server in the sandbox; the broker sends with `opencode run --session <id>`), **codex** (the app-server daemon in the sandbox and the TUI with `--remote` to it; the broker sends with `codex queue --thread <id> --resume`), **claude** (a background session the TUI attaches to; the broker sends with `claude --resume <id> "msg"` through `sbx exec -t`). The same works in the `claude-acp` and `codex-acp` templates (codex's app-server is in the same codex binary; the template's `claude` is a normal Claude CLI). For any other agent, or a failed probe, `--live` prints one line and the chat uses the relay. `SBX_TOOLS_LIVE=1` sets it for every run. `--live` clashes with no `sbx-tools run` flag and no `sbx create` or `sbx run` flag (checked: `cli/src/run.rs`, `cli/src/main.rs`, `sbx create --help`, `sbx run --help`). Channels (claude, research preview) and Antigravity Remote Control: probe only, not planned. The answer still comes back through `answer_delegation` (DL7), so every path returns the same way |
| DL7 | How the answer comes back from a chat | A new tool, `answer_delegation {id, answer}`, on the **target's** own server. The typed message ends with "when done, call `answer_delegation` with id ...". The target's server accepts an answer only for an ask addressed to its own `--caller` name. Works for every agent that loads the gateway (F10). Transcripts (F9) are not parsed; screens are never scraped. With no answer before the timeout, the caller gets "no answer yet; the question is in `<sandbox>`'s chat" |
| DL8 | Which open chats a caller may ask | Chats opened with `sbx-tools run` on the same primary workspace as the caller, other than the caller itself. Other chats need `sbx-tools run --ask NAME` (repeatable) on the caller, which becomes `--allow-sandbox NAME` in its registration. A chat runs the task with that sandbox's own MCP servers and sign-ins (the Phase 11 risk), so the default stays inside one project. **Decided (2026-12-16)**: chats on the same project by default, as recommended; others only with `--ask NAME` |
| DL9 | Target busy, or the user typing | The relay types a message only when (a) nothing has been typed for 3 seconds, (b) nothing typed since the last Enter is pending, and (c) the screen has not changed for 2 seconds (agents redraw a spinner while they work: **probe P7**). Otherwise the ask waits in a queue of at most 3 per chat, delivered in order, for up to `timeout_minutes`. One ask at a time per chat: the next is typed after the previous one is answered or times out |
| DL10 | No open chat for that agent | Fall back to a headless run over ACP (DL17) in a `dlg-` sandbox (or an `--allow-sandbox` one), with the readable transcript (DL21) and the optional Rex pane (removed in CLI 1.34.0). The reply says so and how to follow the next one: "open `sbx run codex` in this folder". `delegate` gets `mode`: `auto` (default: chat if one is open, else headless), `chat` (refuse when none is open) or `headless` |
| DL11 | Hosts without Rex for Mac, and a Rex tab opener | **Superseded (2026-12-26) by [rex-kit-plan.md](rex-kit-plan.md): the pane and the tab opener were removed in CLI 1.34.0. What follows is the decision as made.** Nothing changes for chats: the relay is a plain pseudo-terminal, so it works in any terminal on macOS and Linux, and the transcript (DL21) can be followed with `tail -f`. Rex stays optional. Opening a new chat for the user in a Rex tab is a later, Mac-only extra (Phase 8). **Its security boundary:** the sandbox never gets the Rex socket (D11); only the host server calls `rex`; the one command it opens is fixed: `sbx-tools run <agent>` in the caller's workspace, the agent from the `AGENTS` allowlist, every argument built by the server, no free text from the caller; it only creates new tabs in the `sbx-tools` session and never types into or reads an existing pane (`rex send`, `send-key` and `capture` are never called); text typed into a chat goes through the relay socket (DL15), not Rex. So a delegating agent gains no way to run anything in any Rex terminal. Today's `--rex` pane already keeps to this (checked below, Phase 8). **Decided (2026-12-16)**: Phase 8 is in scope, Mac only, with the code-level allowlist of `rex` argument lists (task 8.2); on other hosts nothing changes |
| DL12 | Sign-in failures | Headless runs: an ACP error or a failed `initialize` returns the agent's message and today's per-agent sign-in line. In a chat the user is present: a sign-in prompt shows in that chat, and the ask times out with "no answer; check `<sandbox>`'s chat" |
| DL13 | Concurrency | A caller may have several asks out, to different chats or agents. Each chat takes one at a time (DL9). Ask records live in `~/.cache/sbx-tools/delegations/asks/<id>.json`, written under the shared lock, so every server process sees them. Ids are 128-bit random, so one sandbox can't guess another's |
| DL14 | What the relay types | Only printable text: C0 and C1 control characters and DEL are removed (newline and tab stay), as the Rex pane filter did (until CLI 1.34.0). The text goes in as a bracketed paste (`ESC [200~` ... `ESC [201~`, with any end marker inside removed), then Enter. At most 32 KiB. A header names the asker, the ask id and the depth: `[sbx-tools] claude-myproject asks (id 7f3a...):`. The relay types only while its `sbx run` child is alive, and never into anything else |
| DL15 | The relay socket | `~/.cache/sbx-tools/chats/<sandbox>.sock` in a `0700` folder, `0600`, outside every folder `sbx-tools run` mounts into a sandbox. The relay checks the peer's uid (`getpeereid` on macOS, `SO_PEERCRED` on Linux) and accepts one JSON line per connection: `{"id", "text"}` answered with `queued`, `delivered`, `busy` or `gone`. A registry file beside it, `<sandbox>.json`, holds the agent, primary workspace, chat path (relay or a DL22 path), relay pid and start time |
| DL16 | Agent-native shared sessions | Folded into DL22 |

### Mechanisms compared

| Mechanism | How it works | Reliability | Agents | Host OS | Security vs D11 | Verdict |
| --- | --- | --- | --- | --- | --- | --- |
| A. Rex pane typing | Host server runs the TUI in a Rex pane, types with `rex send`, reads with `rex capture` | Typing fine; reading means scraping redraws; no idle signal (F7) | Any TUI | Visible on macOS only (Phase 6) | Fits: only the host server talks to Rex | No: Mac-only, and only chats opened in Rex |
| B. tmux in the sandbox | `sbx exec NAME tmux send-keys` / `capture-pane`; user attaches with `sbx exec -it NAME tmux attach` | Robust input; scraping for output | Needs tmux in 11 images, 9 of them sbx's (F8) | Any | Fits: all inside the sandbox | No: can't add tmux to sbx's images; tmux key bindings get in the user's way |
| C. Transcript files | Read the agent's session file through `sbx exec` | Good per agent, breaks on format changes (F9) | claude, codex, opencode known; rest unknown | Any | Fits | No: ACP gives the same data structured |
| D. Headless with resume | `claude -p --resume ID`, `codex exec resume`, `opencode run -s ID`; user opens the session later | Good | claude, codex, opencode; rest unknown | Any | Fits | No: replaced by ACP for headless runs |
| G. Host terminal relay | `sbx-tools run` owns the pseudo-terminal of `sbx run`; host server asks it to type | Input: good, with the idle rules (DL9); output not read | Every agent's TUI | macOS, Linux | Fits: socket stays on the host, sandbox gets nothing new | **Yes**: universal path into an open chat (DL6) |
| H. Answer tool | Target agent calls `answer_delegation` on its own server | Depends on the model following one instruction (P8) | Every agent with the gateway: omp, agy, claude, codex, copilot, devin, kiro, opencode; not cursor (until approved), docker-agent, droid | Any | Fits: an MCP tool like the others | **Yes**: answers from chats (DL7) |
| I. ACP, broker as client | `sbx exec -i NAME <ACP command>`, JSON-RPC over stdio; structured updates and stop reason (F14) | Good: one documented protocol; maturity varies per agent (copilot preview, droid unlisted, kiro `session/load` unclear) | All 11: 9 native, claude and codex through adapters in the `claude-acp` and `codex-acp` templates (F13, DL19) | Any | Fits: runs in the sandbox through `sbx exec`; broker advertises no `fs` or `terminal`, so nothing on the host is exposed | **Yes**: headless runs (DL17). Doesn't reach an open TUI (F15) |
| J. A2A | Agents served over HTTP; docker-agent `serve a2a`, others through `a2a-serve` | Adds a server and a port per agent | docker-agent native; the rest through a bridge that speaks ACP underneath (F17) | Any | Needs a listening port per agent and a way for the host to reach it (published ports) | No: it would wrap ACP in a network layer the host broker doesn't need |
| K. MCP as the driver | Target agent serves itself as an MCP server | Fine where it exists | claude and docker-agent only; codex removed its server (F18) | Any | Fits | No: 2 of 11. The calling side stays MCP |
| L. opencode shared server | TUI and broker attach to opencode's server in the sandbox; `opencode run --session <id>` | Unknown: live view unconfirmed (P15) | opencode | Any | Fits if the server stays inside the sandbox (no published port) | **Preferred for opencode** if P15 passes (DL22) |
| M. codex app-server | Daemon in the sandbox; TUI with `--remote`; `codex queue --thread <id> --resume` | Unknown in a sandbox (P16) | codex | Any | Fits if the daemon listens inside the sandbox only | **Preferred for codex** if P16 passes (DL22) |
| N. claude background session | `sbx-tools run claude` attaches to a background session; `claude --resume <id> "msg"` sends a turn | Refused while claude waits on a question or when piped (F16); needs `sbx exec -t` (P17) | claude | Any | Fits | **Preferred for claude** if P17 passes (DL22) |
| O. Channels, Remote Control | claude channels (research preview); Antigravity Remote Control | Unknown | claude, agy | Unknown | Unknown | Probe only |

The recommendation: ACP (I) for every headless run; in an open chat, the
agent's own live path (L, M, N) where its probe passes, else the relay (G);
answers from chats through the answer tool (H).

## Target user experience

**Before:**

```console
$ sbx mcp add sbx-tools --command sbx-tools --args mcp,--allow-root,$HOME/dev
$ cd ~/dev/myproject && sbx run claude --static-mcp sbx-tools
> ask codex to review the uncommitted changes in /full/path/to/dev/myproject
  (claude: delegate ... delegation_result ... delegation_result ...)
$ tail -f ~/.cache/sbx-tools/delegations/dlg-codex-myproject.log   # raw
terminal output
```

**After:**

```console
$ cd ~/dev/myproject
$ sbx run codex            # terminal 1: a normal codex chat
$ sbx run claude           # terminal 2
> ask codex to review the uncommitted changes
```

- Terminal 1 shows, as a new message in the codex chat:
  `[sbx-tools] claude-myproject asks (id 7f3a...): Review the uncommitted
  changes in this repository ... When done, call answer_delegation ...`.
  Codex works on it there; the user can watch, scroll, or interrupt.
- Codex calls `answer_delegation`; claude's `delegation_result` returns the
  answer, and claude carries on in terminal 2.
- Without terminal 1, the same question runs in `dlg-codex-myproject`, a
  sandbox of the `codex-acp` template, over ACP on the same folder. `tail
  -f` on its log (or the Rex pane) shows codex's messages and one line per
  tool call, not raw terminal output. claude's reply ends with "open `sbx
  run codex` here to follow the next one in a chat".
- `sbx run codex --live` (optional) starts codex so the question arrives
  through codex's own app-server instead of being typed in; without it,
  the relay types it.
- `sbx run claude --no-delegate` gives the old, tool-free sandbox.

## Phases

Work top to bottom. Tick a box only when its check has passed, and write
what was learned next to it, as in [plan.md](plan.md). Each phase that
changes `cli/` bumps the version in `cli/Cargo.toml` in the same change
(1.22.0 for Phase 1, 1.23.0 for Phase 3, 1.24.0 for Phase 4, 1.25.0 for
Phases 5 and 6 together, 1.26.0 for Phase 7, 1.27.0 for Phase 8), and
records its result as a new phase in plan.md (Phase 18 on). Phase 3 adds
two templates under `templates/`: merging it releases `claude-acp` and
`codex-acp` images (first `1.0.0`), so it follows
[image-size.md](image-size.md) and runs `sbx kit validate` on both.

### Phase 0: probes

Throwaway sandboxes and registrations only; remove them afterwards
(AGENTS.md cleanup rules). Record each answer next to its box. There is
no P9: it was dropped while drafting, and the numbers were kept so
references stay stable.

Delegation on by default:

- [x] **P1** A sandbox made without `--static-mcp`: which registered
  servers does it load? Does `--static-mcp a --static-mcp b` with a user's
  own list give both? (`sbx mcp ls`, `sbx inspect --json`, the agent's
  tool list.)
  **Result (sbx 0.56.0, macOS):** none. `sbx inspect --json` shows
  `"mcp_mode": "dynamic"`, `"mcp_servers": []`, and the gateway offers its
  own tools `mcp-find`, `mcp-add`, `mcp-config-set`, `mcp-exec` and
  `code-mode`. **`mcp-find` lists every registered server and `mcp-add`
  loads any of them from inside the sandbox** (checked: a dynamic sandbox
  added a probe server and called its tool). With `--static-mcp a
  --static-mcp b` (or `a,b`), the mode is `static`, both load, and
  `mcp-find`/`mcp-add` are gone (only `mcp-exec` and `code-mode` stay). So
  a per-sandbox registration is only as private as the static set: a
  sandbox in dynamic mode (made by plain `sbx`, or with `--no-delegate`)
  could load another sandbox's `sbx-tools-<name>` and act as its caller.
  The same is true today of the single manual `sbx-tools` registration.
  Every sandbox `sbx-tools run` makes with delegation is static; the docs
  say that `--no-delegate` leaves sbx's dynamic mode, and Risks records it.
- [x] **P2** Per-sandbox registrations: longest accepted name and allowed
  characters for `sbx mcp add`; 20 registrations at once; how the gateway
  names tools from a server called `sbx-tools-claude-myproject` (prefix or
  not) in claude, codex and omp; `sbx mcp rm` of a server loaded in a
  stopped or removed sandbox.
  **Result:** names take letters, digits, `.`, `-` and `_` (`:` refused);
  110 characters worked, 310 failed (a file name over 255 bytes). Sandbox
  names are at most 63, so `sbx-tools-<sandbox>` (73 at most) needs no
  cutting. 20 registrations were added in 5 seconds and loaded together
  into one sandbox; all 20 tools listed and callable. The gateway passes
  tool names through **without a server prefix** (`delegate`, not
  `sbx-tools-x/delegate`); each agent then shows them under its one
  gateway entry: claude `mcp__mcp-gateway__probe_dlgp-a`, omp
  `mcp__sbx_gateway_probe_dlgp_a` (both asked headless). codex's entry is
  `[mcp_servers.mcp-gateway]`; its own answer could not be read because the
  test account's codex quota ran out (a usage-limit error, which also shows
  the sign-in reached OpenAI through sbx). Two loaded servers
  with the same tool name show **one** tool, so a sandbox must never load
  both the old `sbx-tools` registration and its own. `sbx mcp rm` asks for
  confirmation, and without a terminal it fails unless `--force` is given,
  for loaded and unloaded servers alike. `rm --force` works for a server
  loaded in a running, a stopped or a removed sandbox; a running sandbox
  then gets "backend registration changed or was revoked" for its tools.
- [x] **P3** Server processes: one per sandbox per registration? Which uid,
  `HOME` and `PATH` does a stdio server get on macOS and on Linux (Phase 6
  saw "a server running as another user")? Both server processes and the
  user's `sbx-tools run` must share `~/.cache/sbx-tools/` and the sockets.
  **Result (macOS):** one process per sandbox per registration, child of
  `sbx daemon start`, started when the sandbox starts (or when the server
  is loaded) and kept across `sbx stop` and restart (not restarted). It
  runs as the user (uid 501), `HOME` the user's home, cwd `$HOME`, and the
  daemon's environment, `PATH` led by sbx's own `libexec` folders. So the
  server, other servers and `sbx-tools run` share `~/.cache/sbx-tools/`.
  No Linux host was available for this run: the code keeps the Phase 6
  rule (never assume the server's uid; every shared file is created with
  explicit modes and checked by owner) and the relay checks the peer uid
  (DL15). A server starts as the sandbox is created, so `sbx ls` may not
  list its caller yet: 1.1 reads the caller lazily, retrying briefly,
  rather than refusing at start.
- [x] **P4** Does a `sbx mcp load` survive `sbx stop` and a restart? Does
  `sbx inspect --json` show the loaded servers (so re-attach can skip the
  load)?
  **Result:** yes to both. A server loaded into a running sandbox, dynamic
  or static, is still loaded after `sbx stop` and the next start (its tool
  answers), and `sbx inspect --json` lists it in `mcp_servers` (also one an
  agent added with `mcp-add`). `mcp_mode` says `static` or `dynamic`.
  Re-attach reads `mcp_servers` and loads only when the name is missing.

ACP:

- [x] **P10** For each agent except claude and codex (P20 to P22), its ACP
  command (table above) inside its sbx sandbox under `sbx exec -i`, driven
  by a scratch client (a `jq` script is enough): `initialize` (capabilities:
  `loadSession`, modes, models), `session/new` with the workspace as `cwd`,
  `session/prompt` with "what is 17 x 23", the reply's chunks and
  `stopReason`. Also: which permission requests arrive for a file write and
  a shell command, and which session modes approve everything; how `--model`
  or a model option is taken; whether stdout carries anything but JSON-RPC;
  docker-agent's agent file.
  **Result (sbx 0.56.0; a Python scratch client):** every one of the nine
  commands answers `initialize` with protocol 1. The test host has sign-ins
  for Anthropic (OAuth), OpenAI (OAuth, quota used up) and GitHub, so the
  prompt ran end to end for three:

  | agent | version | `loadSession` | 17 x 23 | file write / shell | approve-all mode | model |
  | --- | --- | --- | --- | --- | --- | --- |
  | omp | 19.6.1 | yes | `391`, `end_turn` | write: no request; shell: request (`allow_once`, `allow_always`, `reject_once`, `reject_always`) | none (`default`, `plan`) | config option `model` (`set_config_option`) |
  | agy | 1.5.30 | yes | `391`, `end_turn` | write: no request; shell: request (`allow`/`allow_once`, `deny`/`reject_once`) | `auto` (asks before irreversible actions) | `models` list (`session/set_model`) |
  | copilot | 1.0.127 | yes | `391`, `end_turn` | one shell call, one request (`allow_once`, `allow_always`, `reject_once`) | `…#autopilot`, config option `allow_all` | none over ACP |
  | cursor | 2026.12.15 | yes | `session/new`: "Authentication required" | | | |
  | devin | (sbx image) | | no `initialize`: not signed in, it prints a sign-in prompt **on stdout** and exits 1 | | | |
  | docker-agent | 1.171.0 | yes | `session/new` fine; prompt: HTTP 401 from OpenAI (needs an API key) | | `autonomous` | config option `model` takes only `default` and the agent file's aliases |
  | droid | 1.35.0 | yes | `session/new`: "Authentication required" | | | |
  | kiro | 3.11.0 | **no** | `session/new`: "Authentication required" | | `kiro-cli acp --trust-all-tools` | `kiro-cli acp --model` |
  | opencode | 2.5.1 | yes | `session/new` fine; prompt: "provider authentication required" (sbx's Anthropic OAuth is not used by opencode) | | none (`build`, `plan`) | config option `model` |

  Every message chunk carries a `messageId`. Only devin wrote anything but
  JSON-RPC on stdout (its sign-in prompt). omp and cursor keep running
  after stdin closes, so the client must kill them after a short grace.
  `docker-agent serve acp` with no agent file serves the built-in default
  agent, as the headless command does. droid's documented
  `droid exec --output-format acp` speaks the same protocol as
  `acp-daemon`; the code uses `acp`. A model goes through the config
  option of category `model` when the agent offers one, else
  `session/set_model`; an agent with neither refuses `model` over ACP.
  `acp_checked` is true for omp, agy and copilot (end to end); the other
  six keep their headless command until a signed-in run passes (Phase 4.6).
- [x] **P11** (only if the templates fail; fallback (a) of DL19) The
  adapters on sbx's own claude and codex images: `mise exec npm:...` or a
  download into a `host-mount@1` cache, with `CLAUDE_CODE_EXECUTABLE` and
  `CODEX_PATH` pointing at the image's binaries; sign-in through sbx.
  **Result: not needed.** Both templates passed (P18 to P22), so fallback
  (a) is not built.
- [x] **P12** cursor's current resume flag and `session/load` support.
  **Result:** `cursor-agent` 2026.12.15 in sbx's image has `--resume
  [chatId]`, `--continue`, and `resume` / `ls` subcommands; `cursor-agent
  acp` advertises `loadSession: true`. A real load needs a cursor sign-in,
  which the test host lacks; `follow_up` uses `session/load` only when the
  agent advertises it, and says so when the load fails.
- [x] **P13** kiro `session/load`: the `initialize` capabilities and a real
  load of an earlier session.
  **Result:** kiro-cli 3.11.0 answers `loadSession: false` (and no MCP
  transports), so the registry probe was right and the docs are ahead of
  the CLI. No real load was possible (no kiro sign-in). `follow_up` to a
  kiro run is refused with that reason; a new run starts instead.
- [x] **P14** droid's `acp-daemon` output format: does it speak plain ACP
  over stdio, and is it in the droid version sbx ships?
  **Result:** yes. droid 1.35.0 in sbx's image answers `initialize` over
  stdio with `--output-format acp-daemon` and with `--output-format acp`,
  the value `droid exec --help` lists; `session/new` then asks for a sign-in
  (none on the test host). The `AGENTS` row uses `acp`.

The `claude-acp` and `codex-acp` templates (DL19), in throwaway local
builds:

- [x] **P18** The bundled `claude` runs as a normal interactive TUI in a
  `claude-acp` sandbox (`sbx run claude-acp` through `sbx-tools run`):
  rendering, `/mcp` lists the gateway and the synced servers, skills and
  subagents present. Which Claude Code version the bundled CLI reports.
  **Result (local build of `templates/claude-acp` at adapter 0.118.1,
  arm64, driven on a pseudo-terminal):** the TUI renders, answers "17 x 23"
  with 391, and `/status` shows Claude Code **2.1.347**, cwd the workspace
  and the Claude subscription as the login. Two first runs needed
  `sbx-launch` work: Claude Code asked to trust the folder (now
  `sbx-launch` marks `/` and the start folder trusted in `~/.claude.json`,
  as sbx's own claude image does) and would show onboarding
  (`hasCompletedOnboarding`). `/mcp` and `claude mcp list` list
  `sbx-gateway` (5 tools) and the host servers the CLI merged into
  `~/.claude.json` (rea with 170 tools, context7, and the OAuth ones that
  need a sign-in); the host's skills and subagents are in `~/.claude`.
  Like sbx's claude, it starts in `bypassPermissions` (`sbx-launch` writes
  that `settings.json` only when there is none).
- [x] **P19** The bundled `claude` gets Anthropic access through sbx's
  proxy as omp does, with an OAuth subscription binding and with an API key
  binding (the probe request and `/etc/sbx/agent.env` of
  [templates/omp.md](templates/omp.md#anthropic-access)).
  **Result:** OAuth works: sbx gives the template
  `SBX_CRED_ANTHROPIC_MODE=none` (as for omp), the proxy probe answers 200,
  and `sbx-launch` writes `~/.claude/.credentials.json` with the proxy's
  placeholders (the shape sbx's own claude image uses). Claude Code then
  logs in as the subscription and even refreshes the token through the
  proxy (the file keeps the placeholders). The API key path is the omp
  one (`ANTHROPIC_API_KEY=proxy-managed` from the install hook); the test
  host has no Anthropic API key bound, so it was not run here. That file
  also holds Claude Code's MCP OAuth state, and `sbx-launch` never saves a
  file with placeholders, so MCP sign-ins made in the sandbox end with it
  (as in sbx's claude).
- [x] **P20** `claude-agent-acp` over `sbx exec -i` end to end:
  `initialize`, `session/new`, a prompt, a permission request for a file
  write, the reply and `stopReason`; that it runs the `claude` beside it.
  **Result:** `sbx exec -i -w WS NAME claude-agent-acp` (through the
  `sbx-agent` link, so `sbx-launch` sets up first) answers `initialize`
  (adapter 0.118.1, `loadSession: true`, no auth methods needed) and
  `session/new` in `bypassPermissions` mode (from `settings.json`; modes
  `default`, `acceptEdits`, `plan`, `auto`, `bypassPermissions`); "17 x 23"
  gives `391` and `end_turn`; a write plus `ls` runs with no request. After
  `session/set_mode default` the write asks (`allow-once`, `allow_always`
  and reject options) and the run goes on once allowed. While it works,
  the process it starts is `/usr/local/libexec/sbx-tools/claude
  --output-format stream-json ...`, the binary beside it. Its stderr
  carries timing lines; stdout is JSON-RPC only.
- [x] **P21** The codex-acp bun build: `bundle:linux-x64` and
  `bundle:linux-arm64` from the pinned tag in CI (cross-build or native
  runners), the binary starts with `CODEX_PATH` set to the image's codex and
  never fetches its own, and ACP works end to end as in P20.
  **Result:** the template's build stage runs on the build platform
  (`FROM --platform=$BUILDPLATFORM oven/bun:1.4.5-slim@sha256:…`) and
  cross-compiles with the same targets as upstream's bundle scripts
  (`bun-linux-x64-baseline`, `bun-linux-arm64`), so neither platform needs
  emulation; a two-platform `docker buildx` build took under two minutes.
  Install is `bun install --frozen-lockfile --production --ignore-scripts
  --omit=optional` from upstream's `package-lock.json` (23 packages; no
  `@openai/codex` platform binary is fetched), source fetched at the tag
  and checked against the pinned commit. The binary is 110 MB (Bun
  runtime). **codex itself must be the release's `codex-package-*`
  archive, not the bare binary:** codex 0.178's TUI exits with "this CLI
  has no complete local package" otherwise; the package (bin/codex,
  codex-exec-server, codex-code-mode-host, rg, bwrap) is checked against
  the release's own `codex-package_SHA256SUMS` (same digests as the API).
  With `CODEX_PATH` at the image's codex, `codex-acp` answers `initialize`
  (2.16.1, `loadSession: true`), `session/new` (modes `read-only`,
  `workspace-write`, `agent`, `agent-full-access`, current
  `agent-full-access`; a `models` list) and runs the prompt; the turn ends
  with JSON-RPC error -32003 "You've hit your usage limit" because the test
  account's ChatGPT quota is used up until 2026-12-26, so a model answer
  could not be shown. The codex TUI copies its package (482 MB) into
  `~/.codex/packages/app-server-daemon` on first start to run its
  app-server daemon; that is disk in the sandbox, not the image.
- [x] **P22** codex in a third-party template gets OpenAI or ChatGPT access
  through sbx's proxy (`sbx secret set openai` and `--oauth`), or needs a
  sign-in inside the sandbox kept in a kit-managed auth folder (D6).
  **Result: through the proxy.** sbx asks once to approve the template's
  `openai` credential (the `credential@1` block with OAuth placeholders),
  then gives it `SBX_CRED_OPENAI_MODE=oauth` (unlike Anthropic, which a
  template sees as `none`). `sbx-launch` writes what sbx's own codex image
  has in `config.toml`: a `sandboxd` model provider at
  `https://chatgpt.com/backend-api/codex` with the bearer
  `oai-oat01-proxy-managed`, `forced_login_method = "api"`. The TUI and
  `codex-acp` both reach ChatGPT that way: the answer is the account's
  usage-limit message, which only a signed-in account gets. A sign-in
  made inside the sandbox (`~/.codex/auth.json`) wins and is kept in the
  auth store.
- [x] **P23** Compressed sizes (amd64 and arm64) of both images, to set
  their budgets.
  **Result (zstd 19, as `ci.yml` pushes):** `claude-acp` 225 / 225 MB,
  `codex-acp` 249 / 249 MB. Budgets: 270 MB and 300 MB.
- [x] **P24** The smoke test DL23 needs: can a template image run plain
  commands under `docker run --entrypoint` on amd64 and (with QEMU) arm64
  in CI, and do `claude --version` and `claude-agent-acp --version` print
  their versions there without network or sign-in?
  **Result (local Docker with emulation for the other platform):** yes, on
  both platforms with `--network none`: `claude --version` through
  `sbx-launch` and the real binary both print `2.1.347 (Claude Code)`,
  `claude-agent-acp --version` prints `0.118.1`, `codex --version` prints
  `codex-cli 0.178.0` and `codex-acp --version` prints
  `@agentclientprotocol/codex-acp 2.16.1`. `ci.yml` runs the same commands
  after its two-platform build (3.5); the amd64 run was checked to be
  x86_64 code.

Live paths into open chats (DL22):

- [x] **P15** opencode: with the TUI open on a session in the sandbox
  (`sbx exec -it NAME opencode`), does `sbx exec NAME opencode run
  --session <id> "msg"` show live in that TUI, and is the server shared
  inside sbx's opencode image?
  **Result: yes, with no change to how opencode starts.** opencode 2.5.1
  in sbx's image runs a background service that the TUI (`sbx run`) and
  every `opencode run` share (`--standalone` is the opt-out). With the TUI
  open, `sbx exec -w WS NAME opencode run --session <id> "<msg>"` put the
  message in the open chat at once and the turn ran there (it ended with
  opencode's own sign-in error: no provider on the test host).
  `opencode session list --format json` gives the newest session first.
- [x] **P16** codex: app-server daemon in the sandbox, TUI with `--remote`
  to it, and `codex queue --thread <id> --resume "msg"` from a second
  `sbx exec`: does the turn show live in the TUI?
  **Result: yes, in sbx's codex image and in `codex-acp`, with no
  `--remote`.** codex 0.178 runs its TUI on the local app-server daemon by
  default (`--no-daemon` is the opt-out), so `codex queue --thread <id>
  --message "<msg>" --resume` from another `sbx exec` showed the message
  in the open TUI and started the turn (ending with the account's usage
  limit). The flag is `--message`, not a positional. The open thread's id
  is the newest `~/.codex/sessions/**/rollout-*-<uuid>.jsonl`.
- [x] **P17** claude: a background session started in the sandbox, the user
  attached with `claude attach <id>`, and `sbx exec -t NAME claude --resume
  <id> "msg"` from the broker: does the turn show live, and what happens
  while claude waits on a question?
  **Result: yes, in sbx's claude image (2.1.348) and in `claude-acp`
  (2.1.347).** `claude --bg "<first prompt>"` prints a short id; `claude
  agents --json --all` maps it to the full `sessionId`. With the user in
  `claude attach <id>`, `sbx exec -t -w WS NAME claude --resume
  <sessionId> "<msg>"` joined the running session: the turn showed live in
  the attached TUI ("17 x 23" answered 391 in both). That process stays a
  TUI on the broker's pseudo-terminal, so the broker closes it once the
  message is in (the session keeps running). The short id does not work
  with `--resume`, and `claude --bg --resume <id>` on a running session
  starts a **copy** instead. sbx's claude runs with permissions bypassed,
  so no question was pending to test; the broker treats a refused or
  failed resume as "no live path" and falls back to the relay.

Relay (DL6):

- [x] **P5** Run `sbx run --name X` for every agent (claude, codex,
  copilot, cursor, devin, docker-agent, droid, kiro, opencode, omp, agy)
  under a host pseudo-terminal (a 50-line Rust or `script` prototype).
  Rendering, window resize, Ctrl-C, Ctrl-Z, exit. Does a second
  `sbx run --name X` from another terminal start a second agent process or
  join the first? Is tmux in any of sbx's images?
  **Result (a Python `pty` driver with a terminal emulator, sbx 0.56):**
  all 11 render on the pseudo-terminal and redraw at the new size after a
  window resize (160x50 to 120x40). Ctrl-Z is passed to the agent as a
  key (no agent suspends). Two Ctrl-C end every one: claude, codex,
  copilot, omp and agy from their prompt, cursor, devin, docker-agent,
  kiro and opencode from their sign-in screens; droid exits by itself
  (`FACTORY_API_KEY` placeholder refused). A second `sbx run --name X`
  from another terminal starts **a second agent process** (two `claude`
  processes in one sandbox), not a view of the first, so one relay belongs
  to one terminal's chat. **tmux is in all nine of sbx's images**
  (`/usr/bin/tmux`), contrary to F8's guess for them (ours have none);
  the relay stays the choice (DL6): tmux would still put its key bindings
  in the user's way and need screen reading.
- [x] **P6** Typing: for every agent, does a bracketed paste of a
  multi-line message followed by Enter arrive as one user message? What
  happens when it arrives while the agent works (queued, dropped, or
  interrupts)?
  **Result:** for the five agents signed in on the test host (claude,
  codex, copilot, omp, agy) a two-line bracketed paste plus Enter is **one
  user message**. Sent while the agent works, it is **queued** and handled
  after or alongside the running turn (claude and omp take it into the
  turn, copilot and agy show it queued, agy says "alt+m to send
  immediately"); none dropped it or interrupted the work. The six agents
  without a sign-in here stop at their sign-in screens, so they stay
  `chat: false` until checked. **A hazard the idle rules don't cover:
  modal screens.** A fresh codex showed "Update available" and the
  test's Enter picked "Update now" (it ran codex's installer); agy's
  first-run screens and folder-trust question, and agy's "Allow calling
  this tool?" in the middle of a session, took the Enter the same way.
  Two rules come from this, for 5.3: the relay is **armed** only after the
  user's first Enter in that terminal (first-run screens are behind them),
  and it presses Enter **only when the paste was echoed** (output within
  1.5 s): in both menus measured (agy's tool approval) the paste drew
  nothing, while the prompt box redrew within 0.03 s in 26 of 28 pastes
  (claude missed once, codex once).
  Without an echo the text is left typed, and the ask says the user must
  press Enter in that chat.
- [x] **P7** Idle: does each TUI keep the screen changing while it works
  (spinner, timer) and stop when it waits for input? Measure the longest
  quiet gap while working, to set DL9's 2 seconds.
  **Result:** yes. Longest gap between output bytes while a 30-second
  tool call ran: claude 0.41 s, copilot 0.25 s, omp 0.11 s, agy 0.12 s
  (spinners and timers). Waiting at the prompt, claude, codex, copilot,
  omp, opencode, cursor and docker-agent wrote **nothing** for 20 to 30
  seconds. DL9's 2 seconds stays, five times the longest working gap.
- [x] **P8** Answer tool: with a fake `answer_delegation` server loaded,
  does each agent that loads the gateway call it with the right id after
  the framed message, in 5 tries out of 5? Which wording works best?
  **Result:** with this wording, typed into the open chat:

  ```text
  [sbx-tools] claude-myproject asks (id <32 hex>):
  <question>

  When you have the answer, call the answer_delegation tool with id "<id>"
  and your full answer as answer. The asking agent only sees what you send
  with that tool.
  ```

  claude, copilot and omp called it **5 times out of 5** with the right id
  and answer. agy called it 5 out of 5 too, but agy asks "Allow calling
  this tool?" for MCP tools even in auto mode, so each call waits for the
  user (the docs tell agy users to pick "always allow"). codex could not
  be tried (the test account's quota is used up), nor the six agents
  without a sign-in. The wording names the tool, the id twice (header and
  instruction) and why it matters; no other wording was needed.

Phases 1 and 2 need P1 to P4. Phase 3 needs P18 to P24. Phase 4 needs P10,
P20 and P21 (P12 to P14 only for those agents). Phases 5 and 6 need P3 and
P5 to P8. Phase 7 needs P15 to P17, one agent at a time; for claude and
codex, run them in both sbx's image and the template. Phase 8 needs no probe
of its own: Phases 5 and 6 shipped, and Rex for Mac on the test host. When a
probe fails for one agent, only that agent loses the feature: it keeps the
headless command (`acp_checked: false`), or has no live path, or no chat
(`chat: false`), all fields of the `AGENTS` table in `cli/src/mcp.rs`.

### Phase 1: delegation on by default (DL1 to DL5)

- [x] **1.1** `sbx-tools mcp --caller NAME` (planned hidden, `hide = true`,
  so `check-docs.mjs` skips it; made visible and documented in 1.6, since
  the guide names it). At start the server reads `sbx ls --json`,
  takes the caller's read-write workspaces as roots (DL2) and refuses to
  start if the sandbox is missing. `--allow-root` and `--allow-sandbox`
  still work beside it. Without `workspace`, `delegate` uses the caller's
  primary workspace; `"scratch"` picks the scratch folder. Unit tests: the
  roots from sample `sbx ls` JSON (read-only mount left out, `:TARGET`
  mounts), the default workspace, the scratch keyword, no `--caller`
  unchanged.
  **Done.** Changed by P3: the server doesn't refuse to start; sbx starts
  it while it creates the sandbox, so it reads `sbx ls --json` on a thread
  at start and again on first use, waiting up to 10 seconds for the caller
  to be listed, then answers "sandbox gone" without waiting again. A
  `HOST:TARGET` mount counts as HOST (a delegated sandbox mounts it at
  HOST). A primary workspace that is read-only gives no default: the
  error asks for `workspace` or `"scratch"`. Unit tests in `mcp.rs`, and
  `tests/sbx-tools-mcp.test.sh` (`test_caller_*`) for the default, a
  folder inside it, the read-only mount refused, the scratch keyword, no
  `--caller` unchanged and a bad name refused.
- [x] **1.2** Registration in `run::prepare` (proposed new module
  `cli/src/delegation_reg.rs`): name `sbx-tools-<sandbox>` (cut to P2's
  limit, keeping it unique); `sbx mcp add NAME --command sbx-tools --args
  mcp,--caller,<sandbox>` before `sbx create`, only when the name is not
  registered with those args (F4: never replace a working one); the name
  added to `--static-mcp`, after the user's own list. Skipped for
  `--no-delegate`, `SBX_TOOLS_DELEGATE=0`, a user's `--static-mcp none`,
  `--dry-run` (printed instead), and the `shell` agent. The delegation
  server's own `prepare` call passes `--static-mcp none` and must never get
  it. On re-attach without it: add, then `sbx mcp load`, one stderr line.
  Rust tests: argv for each case, including the delegation path.
  `tests/sbx-tools.test.sh` with the fake `sbx`: create, re-attach, opt-outs,
  `none`, user list kept, no registration for `shell`.
  **Done** in `cli/src/delegation_reg.rs`. No cutting (P2: names up to 73
  characters are fine). The registered command is the stable path to this
  binary (`mcp_refresh::command_path`). A registration of that name that
  isn't `sbx-tools mcp --caller ...` is someone else's: left alone, with
  one line, and the sandbox gets none. Added from P2: a user's
  `--static-mcp sbx-tools` (the old shared registration) also skips it,
  since two loaded copies hide each other's tools. Re-attach reads
  `mcp_servers` from `sbx inspect --json` (P4) and loads only when the
  name is missing. The delegation server's own sandboxes keep
  `--static-mcp none` and `no_delegate`. Tests: unit tests in
  `delegation_reg.rs`; `tests/sbx-tools.test.sh` (`test_run_registers_*`,
  `_keeps_a_registration_*`, `_opt_outs_*`, `_reattach_loads_*`,
  `_dry_run_prints_*`); the existing `dlg-` create lines in
  `tests/sbx-tools-mcp.test.sh` still have no registration.
- [x] **1.3** Cleanup: `sbx-tools mcp refresh` (run by `setup`) also removes
  `sbx-tools-*` registrations whose `--caller` sandbox no longer exists, and
  `--dry-run` lists them. Only registrations whose command is `sbx-tools`
  and whose args start with `mcp,--caller` are touched. Tests in
  `tests/sbx-tools-mcp-refresh.test.sh`.
  **Done.** A registration counts only when its name is also
  `sbx-tools-<caller>`; it is removed with `sbx mcp rm --force` (P2). One
  more step: when refresh registers a stale per-sandbox registration
  again (an upgrade from a versioned path), it also loads it into its
  sandbox, since registering again makes that sandbox refuse the tools
  (F4) and the caller name says which sandbox it is. Tests:
  `test_removes_a_sandboxs_registration_once_the_sandbox_is_gone` (dry run
  lists, the real run removes only the orphan; a `mine` registration with
  the same `--caller` and the manual `sbx-tools` one stay) and
  `test_loads_a_sandboxs_registration_again_after_registering_it_again`,
  plus unit tests in `mcp_refresh.rs`.
- [x] **1.4** Host-wide limits (DL4): running tasks and delegated sandboxes
  counted across processes, from the state file under a lock file in
  `~/.cache/sbx-tools/delegations/`. Test: two server processes against
  one fake `sbx` can't start a fifth task together.
  **Done.** `mcp.rs` `HostLock` (`flock` on `state.lock`) guards
  `delegations.json` and a new `running.json` (sandbox name → pid of the
  server running its task; entries of dead pids don't count). A claim
  refuses a sandbox that runs a task in any server, and a fifth task on the
  host ("4 delegated tasks are already running on this host"); the
  sandbox cap counts every entry in `delegations.json` ("there are already
  12 delegated sandboxes on this host"). The run's thread releases its
  entry. Shell test `test_running_tasks_are_capped_across_servers` (3 + 2
  tasks from two processes: the fifth is refused, never created).
- [x] **1.5** Discoverability (DL5): `instructions` and the `delegate`
  description name the trigger phrases and the caller's workspace;
  `delegate` gains `wait_seconds` (default 30, max 40) and returns the
  answer when the run finishes inside it. Tests: schema text, a fast fake
  agent answered by `delegate` alone, a slow one still returns "Started".
  **Done.** `instructions(caller)` and `tools(allowed, caller)` are built
  per server: trigger phrases, "your own project folder (the workspace of
  sandbox X)" with `--caller`, `"scratch"`. `delegate` starts its run in
  order with the other requests and waits for the answer off the main loop
  (`mcp_common::Reply::Later`, counted with the background calls), so a
  `delegation_result` sent right after it always finds the run;
  `wait_seconds: 0` returns at once. Unit test
  `instructions_and_schema_say_when_and_where_to_delegate`; shell tests
  `test_delegate_answers_a_fast_task_in_one_call`,
  `test_delegate_returns_the_name_when_the_task_takes_longer`. Full
  `tests/sbx-tools-mcp.test.sh`: 52 passed.
- [x] **1.6** Docs in the same change: the delegation guide leads with "it
  just works" and moves `sbx mcp add` to "plain sbx and old sandboxes";
  `reference/cli.md` (`--no-delegate`, `SBX_TOOLS_DELEGATE`),
  `reference/mcp-tools.md` (`wait_seconds`, default workspace),
  `skills/sbx-tools/SKILL.md` delegation section, the README delegation
  section, `website/src/data/site.ts` `delegation.commands` (drop the two
  setup commands), `docs/config-sync.md` if the static MCP set is
  described there. `pnpm check` and `scripts/test` pass. Bump
  `cli/Cargo.toml` to 1.22.0.
  **Done.** Delegation guide: intro and "How it's set up" first, `sbx mcp
  add` under "Plain sbx and old sandboxes", host-wide limits, `scratch`,
  `delegate`'s wait. `reference/cli.md`: `--no-delegate`,
  `SBX_TOOLS_DELEGATE`, the dry run's `mcp add` line, `mcp --caller`
  (no longer hidden: the docs name it, and `check-docs` only knows visible
  flags), `mcp refresh` removing and reloading per-sandbox registrations.
  `reference/mcp-tools.md`: `wait_seconds`, default workspace, the
  host-wide errors. SKILL.md, README (delegation section, setup step 3,
  the two ACP templates in "Supported agents"), `site.ts` (one command:
  `sbx run claude`), `docs/config-sync.md`, `docs/plan.md` Phase 18,
  `cli/Cargo.toml` 1.22.0. `scripts/test` needed one fix unrelated to
  this change: shellcheck now flags `head | grep -q` under pipefail
  (SC2337) in `scripts/test` itself. `scripts/test`: all steps ok
  (`sbx-tools-mcp.test.sh` 52, `sbx-tools.test.sh` 53,
  `sbx-tools-mcp-refresh.test.sh` 15, all 5 kits valid); `pnpm check`: ok.

### Phase 2: end to end for A

- [x] **2.1** With the built binary and the real `sbx`: a new
  `sbx-tools run claude` in a scratch project lists `delegate`; "ask codex
  (or copilot, whichever is signed in) to list the files here" answers from
  the same folder. An existing sandbox gets the load on re-attach. `sbx mcp
  ls` shows one registration per sandbox; `sbx rm` plus `sbx-tools setup`
  removes it. omp as the caller too. Record which callers were tested in the
  supported-agents page.
  **Done** (debug build of 1.22.0, sbx v0.56.0, macOS). `sbx-tools run
  claude --name dlgp-e2e-c` in a scratch project: `sbx mcp add
  sbx-tools-dlgp-e2e-c` ran first, the sandbox came up `mcp_mode: static`
  with `mcp_servers: ["sbx-tools-dlgp-e2e-c"]`; in claude's chat (driven on
  a PTY) "use the delegate tool to ask omp to list the files" returned
  omp's `ls` of the same folder (`MARKER_e2e_alpha.txt`, `notes_beta.md`,
  50 s, two gateway calls); `claude -p` asking copilot answered the same
  list from `dlg-copilot-e2e-proj`. codex wasn't tried: its account's
  quota is exhausted. The delegated sandboxes have `mcp_servers: []`.
  omp as the caller: `sbx-tools run omp --no-delegate --name dlgp-e2e-o`
  made a dynamic sandbox with no registration; re-attach without the flag
  printed "delegation: loaded sbx-tools-dlgp-e2e-o into dlgp-e2e-o ..." and
  `sbx inspect` listed it; `omp -p` asking claude answered the files of
  omp's folder (`OMP_SIDE_gamma.txt`). After `sbx rm dlgp-e2e-o`,
  `sbx-tools mcp refresh` removed `sbx-tools-dlgp-e2e-o` ("its sandbox
  dlgp-e2e-o is gone"), and `sbx-tools setup --no-modify-rc
  --no-sbx-settings --no-skill` removed a registration for a missing
  sandbox the same way; registrations of other servers were left alone.
  `sbx mcp ls` showed one `sbx-tools-<sandbox>` per sandbox. Recorded in
  `reference/agents.md` ("Delegation"), the guide, README and SKILL.md.

### Phase 3: the `claude-acp` and `codex-acp` templates (DL19)

- [x] **3.1** `templates/claude-acp/` (`claude-acp.yaml` +
  `claude-acp.dockerfile`, matching stems, `# syntax=docker/sandbox-kit:3`
  first): the shared base at the omp digest; a build stage downloads the
  claude-agent-acp archive for `TARGETARCH`, checks the `sha256` from the
  descriptor args (`version`, `sha256_amd64`, `sha256_arm64`), and copies
  both files to `/usr/local/libexec/sbx-tools/` (not stripped); `claude`
  and `claude-agent-acp` links to `sbx-agent`; `credential@1` for
  `anthropic` and the network policy (shared host lists in
  `shared/policy/`, plus Anthropic's hosts as omp has them). `sbx-launch`
  learns the agent `claude`: Anthropic access, gateway entry, config sync
  with claude's rows. `scripts/sync-shared` after editing `shared/`.
  **Done.** As planned, pinned to claude-agent-acp 0.118.1 (Agent SDK
  0.3.347, Claude Code 2.1.347; digests from the release API, no checksum
  file upstream); `etc/sbx/auth-files` keeps `.claude/.credentials.json`.
  `sbx-launch`: a subscription binding becomes a credentials file of the
  proxy's sentinels (unless the sandbox has its own sign-in), an API key
  binding comes from `agent.env`; onboarding and trust for `/` and the
  start folder in `~/.claude.json`, `bypassPermissions` in a missing
  `settings.json`, the `sbx-gateway` entry. `sbx kit validate` ok; built
  for both platforms into a local registry; `sbx-tools run claude-acp`
  made a sandbox, and `sbx exec -i dlgp-cacp claude-agent-acp` answered
  ACP `initialize` (0.118.1, `loadSession: true`), `session/new` (mode
  `bypassPermissions`) and a prompt ("PONG", `end_turn`) through the
  proxied subscription. Tests in `tests/sbx-launch.test.sh`
  (`test_claude_gets_the_subscription_placeholder_and_gateway`,
  `test_claude_keeps_an_api_key_or_its_own_sign_in`).
- [x] **3.2** `templates/codex-acp/`: the shared base; the official codex
  release binary for `TARGETARCH`, checked against its published checksum;
  the codex-acp single binary from a CI build stage (`bun build --compile`
  from the pinned tag, P21), with `CODEX_PATH` set in the launcher; `codex`
  and `codex-acp` links to `sbx-agent`; OpenAI's hosts in the network
  policy; sign-in per P22 (proxy, or a kit-managed auth folder, D6).
  **Done.** codex 0.178.0 from `codex-package-<arch>-unknown-linux-musl`
  (codex 0.178 refuses to start from the bare binary; digests from
  `codex-package_SHA256SUMS`); codex-acp 2.16.1 checked out at its pinned
  commit (the tag must point at it) and compiled with `bun build
  --compile` on the build platform (oven/bun 1.4.5 by digest); `CODEX_PATH`
  and `CODEX_HOME` are image `ENV` (a workload's `ENV` reaches the agent;
  only a mixin's doesn't). OpenAI's hosts in `shared/policy/openai.txt`.
  Sign-in per P22: the `openai` binding through sbx's proxy, as sbx's codex
  image does it (`sbx-launch` writes the `sandboxd` model provider with the
  sentinel token, or exports `OPENAI_API_KEY=proxy-managed` for a key),
  approval `never`, `danger-full-access`, the start folder trusted, the
  `sbx-gateway` table. `sbx kit validate` ok; `sbx exec -i dlgp-cxacp
  codex-acp` answered `initialize` and `session/new`; the prompt reached
  ChatGPT and came back with the account's usage-limit error (the test
  account's quota), so sign-in works. Tests
  `test_codex_gets_the_proxy_provider_trust_and_gateway` (the file parses
  as TOML, a second start adds nothing) and
  `test_codex_api_key_binding_uses_the_placeholder_key`.
- [x] **3.3** Size: budgets in `scripts/image-size` and the
  [image-size.md](image-size.md) table from P23 (estimate: `claude-acp`
  about 250 to 270 MB, the base plus the ~200 MB archive; `codex-acp` to be
  measured). Add both to `ci.yml`'s `image` matrix and to `release.yml`'s
  list of templates (F24). `sbx kit validate ./templates/claude-acp` and
  `./templates/codex-acp`.
  **Done.** Measured 225 / 225 MB (claude-acp) and 249 / 249 MB
  (codex-acp), zstd 19; budgets 270 and 300 MB in `scripts/image-size`
  and `docs/image-size.md`; `scripts/image-size` against the local
  registry passes for both. Both in `ci.yml`'s `image` matrix and in
  `release.yml` (choice input, `all`, the changed-templates loop). Both
  kits validate.
- [x] **3.4** CLI bookkeeping (F25): `claude-acp` and `codex-acp` in
  `stage::TEMPLATES`; rows in `agents::AGENTS` that reuse claude's and
  codex's paths (skills, subagents, rules, MCP file); `init`'s agent list;
  `shell-init` routing; `agent_of_sandbox`. Tests: `cargo test` (the
  rows-vs-`TEMPLATES` test, the `shell-init` function under bash and zsh),
  `tests/sbx-tools.test.sh` (`run claude-acp --dry-run` stages claude's
  config and uses the template's image reference), `tests/sbx-launch.test.sh`
  (Anthropic access for `claude`, `CODEX_PATH` for codex).
  **Done.** `stage::TEMPLATES` has four entries; `agents::AGENTS` rows
  `claude-acp` and `codex-acp` (`Entry::Builtin`, claude's and codex's
  paths: the CLI copies config in with `sbx exec` and merges MCP servers
  on the host, as for sbx's agents) with the kit image from
  `run::kit_ref` (`SBX_CLAUDE_ACP_KIT`, `SBX_CODEX_ACP_KIT`); `init` gives
  them the image but no sync lifecycle; `shell-init` routes them (every
  agent but `shell`); `mcp::agent_of_sandbox` maps them to `claude` and
  `codex`. Tests: `cargo test` (rows vs `TEMPLATES`, the agents page,
  `acp_template_gets_its_image_but_no_sync_lifecycle`, shell-init),
  `test_run_claude_acp_uses_the_template_image_and_claudes_config` in
  `tests/sbx-tools.test.sh`, and the four `sbx-launch` tests above.
  `CODEX_PATH` is the image's `ENV`, not the launcher's, so the codex-acp
  check above (the adapter ran the image's codex) covers it.
- [x] **3.5** The watcher (DL23): `.github/workflows/acp-watch.yml` with
  the logic in a script, proposed `scripts/acp-watch` (bash and `jq`),
  tested by `tests/acp-watch.test.sh` with a fake `gh` and fake downloads:
  oldest unseen version picked; drafts, prereleases and versions at or
  below the pin skipped; an open bump PR blocks the next; a closed PR skips
  its version; missing assets give no PR, then a failure after 24 hours; a
  digest mismatch fails; a bad version or digest string is refused before
  any file is written; no change gives no PR. `ci.yml` gains the smoke
  test (P24). `release.yml` gains `claude-acp` and `codex-acp` in its list
  and choice input, and the adapter, Agent SDK and Claude Code versions in
  the release notes. The watcher honours `ACP_WATCH_PAUSED`.
  **Required checks always report.** `ci.yml` runs only on PRs that touch
  `kits/`, `templates/` or `shared/`, and a required check that never runs
  blocks a PR forever. So `ci.yml` drops its `paths:` filter, a first job
  works out which images changed and skips the rest (a job skipped with
  `if:` counts as passed), and a last job, `ci-ok`, always runs and fails
  when any job it needs failed. Test the change on a PR that touches only
  `docs/`. Check end to end on a fork or with `workflow_dispatch` against a
  pin one version back.
  **Progress.** Built: `scripts/acp-watch`, `acp-watch.yml`,
  `tests/acp-watch.test.sh` (15 tests), the `changes`/`ci-ok` jobs in
  `ci.yml`. Checked on GitHub: draft PR #44 (this branch) ran every job
  and `ci-ok` passed, after two Linux-only fixes the first run found
  (`openpty` takes `*const` pointers on Linux; the chat tests used BSD
  `stat` and missed Linux's connection reset); a throwaway PR changing only
  `docs/` (#45, closed) got `ci-ok` passing with `checks` and `build`
  skipped. Left: the end-to-end run. `workflow_dispatch` only runs a
  workflow that is on the default branch, the job checks out `main`, and
  it needs the App from 3.5a, so it runs after 3.5a and the merge:
  `gh workflow run acp-watch.yml -f dry_run=true`, then a real run with
  one pin set one version back.
  **Done.** After 3.5a, PR #44 merged (fb1517e). The merge changed both
  ACP templates, so its push started a real run (50010549514); a
  `workflow_dispatch` dry run followed (50010625951). Both passed: the App
  token, the checkout of `main` and all three checks worked, each saying
  "nothing newer than" its pin (claude-agent-acp 0.118.1, codex 0.178.0,
  codex-acp 2.16.1), and `report` passed with no failure issue opened.
  The owner chose not to set a pin one version back on `main`: that takes
  a PR and a release of an older image, then the watcher's bump and
  another release. The bump-PR path (branch, pins, PR, auto-merge) is
  covered by `tests/acp-watch.test.sh` with a fake `gh`, and its first
  real use is the next upstream release.
- [x] **3.5a** One-time repo setup, done by the owner (DL23):
  1. Settings, General: allow auto-merge.
  2. Branch protection (or a ruleset) on `main`: require a pull request,
     and require the status check `ci-ok` from the CI workflow (it covers
     `checks` and each image's `build`, smoke test and size budget).
  3. Create a GitHub App for this repo only, with Contents and Pull
     requests read and write (Issues write for the failure issue); install
     it on `ricardodantas/sbx-tools`; store its client ID as the repo
     variable `ACP_WATCH_CLIENT_ID` (create-github-app-token v3 deprecates
     the App ID input) and its private key as the secret
     `ACP_WATCH_APP_KEY`.
  4. Optional: the repo variable `ACP_WATCH_PAUSED`, unset (set it to `1`
     to pause).

  **Done.** Auto-merge on; merge commits stay the only merge method, so
  `scripts/acp-watch` auto-merges with `--merge`. A second ruleset on
  `main`, "main: pull request and ci-ok" (pull request, status check
  `ci-ok`, repository admins may bypass), beside the existing one (no
  deletion, no force push). The App `sbx-tools-acp-watch`: no webhook,
  installable on this account only, repository permissions Contents,
  Issues and Pull requests read and write (Metadata read), installed on
  `ricardodantas/sbx-tools` only; its client ID in `ACP_WATCH_CLIENT_ID`,
  its private key in `ACP_WATCH_APP_KEY` (the downloaded file deleted).
  `ACP_WATCH_PAUSED` unset.
- [x] **3.6** Docs in the same change: `docs/templates/claude-acp.md` and
  `docs/templates/codex-acp.md` (design docs, shaped like
  [templates/omp.md](templates/omp.md)); [config-sync.md](config-sync.md)
  for the two new rows; the supported-agents page
  (`reference/agents.md`), `reference/templates.md`, the README's
  "Supported agents" and template list, `docs/README.md`, the plan's
  repo layout, SKILL.md (when to pick `claude-acp` over `claude`);
  [release-workflow.md](release-workflow.md): a fifth workflow,
  `acp-watch.yml` (what it watches, the App token, auto-merge, the failure
  issue, how to skip a version by closing its PR), and `claude-acp` and
  `codex-acp` in the images section;
  `pnpm check` passes. Bump `cli/Cargo.toml` to 1.23.0.
  **Done.** Both design docs; config-sync.md (two rows, the image note);
  `reference/agents.md` (rows from 3.4, `--with-credentials` for
  claude-acp), `reference/templates.md` (which one to use, a table for the
  two), `project/releases.md` (the watcher, `ci-ok`), the docs index, the
  README's component table and "Supported agents", `docs/README.md`, the
  plan's repo layout and Phase 19, SKILL.md (when to pick the ACP
  templates), AGENTS.md (built list, design docs, workflows);
  release-workflow.md: five workflows, the new `ci.yml` jobs, an "ACP
  watch" section (sources, token, auto-merge, skipping, pausing, rollback,
  the failure issue), both images in the images section and release notes.
  `cli/Cargo.toml` 1.23.0. `scripts/test` (run with the system bash): all
  steps ok, `acp-watch.test.sh` 15, `sbx-launch.test.sh` 30,
  `sbx-tools.test.sh` 54, all five kits valid; `pnpm check`: ok.

### Phase 4: ACP client in the broker (DL17, DL18, DL20, DL21)

- [x] **4.1** Proposed module `cli/src/acp.rs` (DL20): a line-delimited
  JSON-RPC client over the `sbx exec -i` child's stdin and stdout, on the
  run's background thread. `initialize` with protocol v1 and no `fs` or
  `terminal` capability; `session/new`; `session/prompt`; `session/cancel`;
  `session/load` when the agent advertises `loadSession`. The update
  projection follows the SDK's rules (F14): chunks append by `messageId`,
  a later snapshot replaces them. Agent-to-client requests other than
  `session/request_permission` get a "method not found" error. Lines over
  4 MiB, invalid JSON and non-JSON-RPC output end the run with an error and
  the end of the raw log. Unit tests: the projection (interleaved message
  ids, replacement, repeated chunks), permission answers for each DL18
  case, refusal of `fs/*` and `terminal/*`, cancel on timeout, a dead
  child.
  **Done.** `acp::Conn` (generic over the child's stdin writer and a
  channel fed by `spawn_reader`), `Raw` (the capped JSON-lines log) and
  the transcript writer. Beyond the list: the approve-all mode or
  copilot's `allow_all` option in a `dlg-` sandbox, `model` through the
  model config option, else `session/set_model`, else refused, and
  `session/load` without the replay in the answer or transcript. 11 unit
  tests (std's `io::pipe` and a scripted agent thread), the cancel grace
  shortened in tests.
- [x] **4.2** `AGENTS` in `cli/src/mcp.rs`: an `acp` command and an
  `acp_checked` flag per row (the table under DL17), set from P10. The
  headless `command` and `task` placement stay for rows with
  `acp_checked: false`. Runs with `acp_checked: true` use ACP; the unit
  test that ties `AGENTS` to `init::BUILTIN_AGENTS` also checks every row
  has an `acp` command.
  **Done.** `acp`, `acp_checked` (true for omp, agy, claude, codex,
  copilot) and `template` (claude, codex); the row test checks each ACP
  command and that a template is in `stage::TEMPLATES`.
- [x] **4.3** claude and codex (DL19): the delegation server creates
  `dlg-claude-*` and `dlg-codex-*` sandboxes from the `claude-acp` and
  `codex-acp` templates (`run::prepare` with that template), and their ACP
  command is `claude-agent-acp` or `codex-acp`. An existing `dlg-` sandbox
  whose `sbx ls` agent column is sbx's own `claude` or `codex` runs the
  headless command, and the transcript says `sbx rm` it to get ACP.
  `agent_of_sandbox` maps the template names and image references to the
  `claude` and `codex` rows, so an `--allow-sandbox` sandbox of either
  template uses ACP too.
  **Done.** `prepare_own` makes them with `Agent::template()`;
  `Agent::carries_acp` reads the agent column (or an image reference);
  an own `dlg-claude-*`/`dlg-codex-*` whose column is sbx's image runs
  headless with the `sbx rm` line first in its log. Tests:
  `test_claude_gets_the_sbx_tools_sandbox`,
  `test_an_old_claude_sandbox_runs_headless`, the `claude-acp` and
  `claude` rows of `test_agent_and_workspace_come_from_the_sandbox`.
- [x] **4.4** Transcript (DL21): the run log rendered from updates,
  `<sandbox>.acp.jsonl` beside it, the Rex pane following the log as
  today. `delegation_result` returns the final message of the turn, plus
  the list of denied permission requests (DL18). `delegate` gets
  `follow_up` (DL17).
  **Done.** `Sink::open` appends (a follow-up continues the log after
  `--- follow-up ---`), the Rex pane code shared by both run kinds
  (`start_pane`/`end_pane`). A finished turn keeps its connection in
  `sessions` for 10 minutes (`KEEP_SESSION`; a generation counter so a
  follow-up's own keep isn't closed early); `follows` holds what a
  follow-up needs, and one after the process ended uses `session/load`.
- [x] **4.5** Tests: `tests/fake-acp-agent` (bash and `jq`, both already
  test dependencies), started by the fake `sbx exec`, scripted by an
  environment variable: a normal answer in chunks, a snapshot that
  replaces chunks, a permission request (approved in a `dlg-` sandbox,
  denied in an allowed user sandbox), an `fs/read_text_file` request
  (refused), an error on `initialize` (sign-in line returned), a hang
  (cancel, then kill), garbage on stdout. `tests/sbx-tools-mcp.test.sh`
  checks the exec argv (`-i`, `-w`, the ACP command, the task never on a
  command line), the transcript text, the answer, `follow_up` reaching the
  same session, and a row with `acp_checked: false` still running headless.
  **Done.** The script comes from `$T/acp-mode` (a file: the fake sbx is
  started by the server, whose environment the tests don't set per run),
  plus an `exit` mode for the headless fallback. New tests:
  `test_acp_agents_get_the_task_over_acp` (argv, prompt, cwd, approve-all
  mode, for the five ACP agents), `test_acp_run_writes_a_transcript_and_a_raw_log`,
  `test_acp_snapshot_replaces_chunks`, `test_acp_permissions_follow_the_sandbox`,
  `test_acp_file_requests_are_refused`,
  `test_acp_initialize_error_says_how_to_sign_in`,
  `test_acp_garbage_ends_the_run_with_the_raw_log`,
  `test_acp_hang_is_cancelled_then_killed` (a debug build's
  `SBX_TOOLS_TEST_TIMEOUT_SECS` sets a 2-second limit),
  `test_missing_acp_command_falls_back_to_headless`,
  `test_follow_up_reaches_the_same_session`; the headless test keeps the
  six `acp_checked: false` rows. `sbx-tools-mcp.test.sh`: 63 passed.
- [x] **4.6** End to end with the real `sbx`, for each agent whose sign-in
  the test host has (at least claude, copilot and omp, as in Phase 10):
  `claude` and `codex` through their templates; the 17 x 23 task answered
  over ACP, the transcript readable, a follow-up answered in the same
  session. Record each in the supported-agents page and flip its
  `acp_checked`.
  **Done** (sbx v0.56.0, the debug build as a stdio server, claude-acp and
  codex-acp from the local template folders). "What is 17 x 23?" then
  "now double it" as a `follow_up`: omp 391 (22 s) / 782 (1 s), claude 391
  (31 s, a new `dlg-claude-claude` from the template) / 782, copilot 391 /
  782 (autopilot mode and `allow_all` set), agy 391 (42 s) / 782 (its
  `auto` mode). codex: `initialize`, `session/new` and the prompt reached
  ChatGPT through the proxy, and the answer was the account's usage-limit
  error, returned with the sign-in line. The transcripts read as planned
  (`> mode: auto`, `task: ...`, the answer, `stop: end_turn`,
  `--- follow-up ---`). Recorded in `reference/agents.md` ("Delegation"
  table). `acp_checked` stays true for those five and false for the other
  six (no sign-ins on the test host).
- [x] **4.7** Docs in the same change: the delegation guide ("How a
  delegated agent runs": ACP, the transcript, permissions, adapters on
  first use, the headless fallback); `reference/mcp-tools.md` (`follow_up`,
  denied requests in the result); `reference/agents.md` (an ACP column; a
  Rust test compares its paths with the rows, so keep them in step);
  SKILL.md; README; `docs/references.md` (the ACP spec, the registry, the
  two adapters, the Rust SDK). Bump `cli/Cargo.toml` to 1.24.0.
  **Done.** The guide's "How a delegated agent runs" and a rewritten
  "Follow a run on the host"; `reference/mcp-tools.md` (`follow_up`, the
  answer's denied list, a table of ACP and headless commands, permission
  answers); `reference/agents.md` (an ACP table in "Delegation", outside
  the two tables the Rust test reads); SKILL.md, README, references.md,
  `docs/plan.md` Phase 20, `cli/Cargo.toml` 1.24.0. Checks after this
  item: see the commit's `scripts/test` and `pnpm check` run.

### Phase 5: the terminal relay (DL6, DL9, DL14, DL15)

- [x] **5.1** Proposed module `cli/src/chat.rs`: when stdin and stdout
  are terminals and the agent's row in `mcp.rs` `AGENTS` allows chat,
  `cmd_run` opens a pseudo-terminal (`libc::openpty`, already a
  dependency), puts the user's terminal in raw mode, runs
  `sbx run --name NAME ...` on it, copies bytes both ways, forwards window
  size changes (SIGWINCH) and restores the terminal on every exit path
  (exit, signal, panic). Exit code is the child's. Without a terminal, or
  with `--no-chat` or `SBX_TOOLS_CHAT=0`, it `exec`s as today.
  **Done.** `chat::run`: `openpty` at the user's size, the child in its
  own session with the terminal as its controlling one, raw mode with the
  old settings restored by a guard, a panic hook and before `exit`;
  SIGWINCH copies the size, SIGTERM/HUP/INT/QUIT hang the child up (killed
  3 s later). Bytes to the agent are written non-blocking from a buffer,
  so a long paste can't deadlock against the agent's output. The `AGENTS`
  rows gain `chat` (true for omp, agy, claude, codex, copilot: P6, P8).
  Checked under a real pseudo-terminal (`/tmp` Python driver, fake sbx):
  the start size (30x100) and a resize (40x120) reached `stty size` in the
  child, keys went through, the exit code (7) came back, and the shell
  after it had `icanon echo` again.
- [x] **5.2** The socket and registry (DL15): created at start, removed at
  exit; a stale pair (dead pid) is replaced. One relay per sandbox: a
  second `sbx-tools run` for the same sandbox runs without a socket and
  says so (or follows P5's answer).
  **Done.** One relay per sandbox through an `flock` on
  `chats/<sandbox>.lock`, held while it runs (a dead relay's lock is
  free, so its files are replaced). The registry file is written
  atomically, `0600`. A socket path longer than a socket takes (macOS's
  `$TMPDIR`, a deep `XDG_CACHE_HOME`) moves to `/tmp/sbx-tools-<uid>`
  (`0700`, used only when it is the user's own), named by a hash of the
  chats folder and sandbox; the registry names the socket. Statuses are
  JSON lines: `queued`, `delivered`, `typed` (no echo, or the user typed:
  Enter left to the user), `busy`, `gone`, and `invalid`.
- [x] **5.3** Delivery (DL9, DL14): the idle tracker (time of last key from
  the user, bytes typed since the last Enter, time of last screen output),
  the queue of at most 3, sanitising and bracketed paste. Unit tests with
  an injected clock: idle, busy, user typing, pending input, queue full,
  child gone; the sanitiser on ESC, CSI, OSC, BEL, C1, DEL and an embedded
  `ESC [201~`.
  **Done.** `chat::Tracker` and `chat::Relay` take the clock as an
  argument. With P6's rules: armed after the user's first Enter, Enter
  300 ms after the paste's echo, `typed` after 1.5 s without one or when
  the user types meanwhile; escape sequences from the terminal (arrows,
  focus and mouse reports) are not pending text; backspace, Ctrl-C and
  Ctrl-U take it back. One ask at a time: the next is typed once the
  server closes the previous one's connection. 9 unit tests.
- [x] **5.4** Tests that need no terminal: a hidden `SBX_TOOLS_CHAT_TEST=1`
  runs the relay with pipes instead of the user's terminal, against a fake
  `sbx run` that records its stdin. Shell tests: a message arrives framed
  and once; nothing arrives while the fake writes output or while test
  input is pending; `gone` after the child exits; socket mode `0600`,
  folder `0700`, and a connection from another uid refused (skipped when
  the test can't switch user).
  **Done.** `tests/sbx-tools-chat.test.sh` (8 tests; the client is a few
  lines of `python3`): framed once with its control characters gone, held
  while the fake draws and while `abc` is pending, `busy` for a fourth
  ask, `gone` to the three queued when the chat ends, a second run of the
  same sandbox, a dead relay's files replaced, `--no-chat`,
  `SBX_TOOLS_CHAT=0` and docker-agent (`chat: false`) without a relay;
  the other-uid test runs with passwordless `sudo` and is skipped here.

### Phase 6: chat mode in delegation (DL7, DL8, DL10, DL12, DL13)

- [x] **6.1** Target choice in `delegate`: `mode` (`auto`, `chat`,
  `headless`). In `auto`, an open chat (registry entry with a live pid) of
  the requested agent or `sandbox`, allowed by DL8, wins; else a headless
  run over ACP. A `sandbox` that has an open chat uses it; one without does
  what Phase 11 does. `list_delegations` lists the chats this caller may
  ask.
  **Done.** `mcp::pick_chat` and `may_ask`: a chat with its own delegation
  server (the registry's `answers`: not `--no-delegate`), not the caller,
  on the caller's primary workspace or named with `--allow-sandbox`,
  which `sbx-tools run --ask NAME` writes into the sandbox's registration
  (`delegation_reg::args_for`; on re-attach a changed list registers the
  server again and reloads it). Found in the real end to end: agents pass
  `workspace: "scratch"` for a question that needs no files, so `scratch`
  and the chat's own folder still go to the chat; `model` or another
  folder skip it (refused with `mode: "chat"`). A headless run in `auto`
  of an agent that has a chat ends with how to open one (DL10).
- [x] **6.2** Ask records and the depth and cycle checks (DL4, DL13): an
  ask from A to B is refused when B is waiting on an ask that leads back to
  A, or when it would be the third hop. The refusal tells the caller to
  answer the waiting ask instead.
  **Done.** `cli/src/asks.rs`: one JSON file per ask under
  `delegations/asks/`, written atomically under `HostLock`; ids from
  `/dev/urandom`; an open ask past its deadline counts as closed, and
  records a day past their deadline are removed. `asks::check` follows who
  waits on whom from the target and refuses a path back to the caller, or
  a depth over 2, naming the question to answer instead.
- [x] **6.3** `answer_delegation {id, answer}` on every `--caller` server:
  accepted only when the ask is addressed to this caller and still open;
  answer capped like headless output (`MAX_OUTPUT`). `delegation_result`
  returns it for chat asks, and on timeout "no answer yet; the question is
  in `<sandbox>`'s chat".
  **Done.** Listed only with `--caller`. The asking side keeps the relay
  connection open until the answer (closing it lets the chat take its next
  question), polls the record, and returns `<agent> answered in its chat
  in <sandbox>:` and the answer; on timeout it says so, adding when Enter
  was left to the user. The answer keeps its first 100,000 characters.
- [x] **6.4** The framed message (DL14) with the wording P8 found best.
  **Done.** `mcp::framed`: P8's text, the header and the id twice; tasks
  that would make it longer than 32 KiB are refused before anything is
  typed.
- [x] **6.5** Tests: Rust unit tests for target choice, record states,
  cycle and depth, and the answer check (wrong caller, unknown id, closed
  ask). `tests/sbx-tools-mcp.test.sh`: two `--caller` servers and a relay
  in test mode; ask delivered, answered by the second server, returned by
  the first; no chat open falls back to ACP with the fake ACP agent;
  `mode: chat` refused without one; an agent with `chat: false`
  (docker-agent) always headless.
  **Done.** Unit tests: `a_chat_is_picked_on_the_same_project_or_when_allowed`,
  `the_framed_message_names_the_tool_and_the_id_twice`, `asks::tests`
  (depth, cycle through a third sandbox, closed and timed-out asks, wrong
  chat, unknown and malformed ids, a second answer), `delegation_reg`
  (`--ask` in the registration). Shell:
  `test_a_question_goes_to_the_open_chat_and_its_answer_comes_back` (a
  real relay in test mode, the asking server kept open on a FIFO, the
  wrong chat refused, the answer returned, `list_delegations` lists the
  chat, no `dlg-` sandbox and no ACP run),
  `test_without_an_open_chat_it_runs_headless_and_says_how_to_follow`
  (ACP fallback with the hint, `mode: chat` refused, docker-agent
  headless without a hint), `test_mode_headless_skips_an_open_chat`
  (plus `scratch` to the chat and `model` refused in chat mode).
- [x] **6.6** End to end with real agents: claude asks codex (or copilot)
  in an open chat; codex asks claude; a cycle is refused; the user typing in
  the target chat holds the message until they stop. Record each agent's
  result in the supported-agents page.
  **Done** (sbx v0.56.0, the debug build; copilot instead of codex, whose
  account is out of quota). Two real chats opened with `sbx-tools run
  copilot` and `sbx-tools run claude` on one project, each under a
  pseudo-terminal of a two-terminal Python driver: (1) claude, asked to
  use its delegate tool, put "17 x 23" in the copilot chat; copilot called
  `answer_delegation` with 391 and claude said "Copilot answered 391";
  (2) copilot asked claude's chat, which answered 42; (3) claude asked
  copilot to ask claude: copilot's `delegate` was refused ("claude-e2e-chat
  is waiting on a question that leads back to you ... Answer the question
  from claude-e2e-chat with answer_delegation (id ...) instead"), and
  copilot passed that back as its answer; (4) with `abc` typed in
  copilot's prompt the next question waited 45 s, and arrived (answer 25)
  once the prompt was cleared with Ctrl-U. Lessons: a server sbx already
  started keeps running the old binary after a rebuild (`sbx mcp load`
  starts a new one; killing it leaves the sandbox without one), and agents
  pass `workspace: "scratch"` for a plain question (6.1). Recorded in
  `reference/agents.md` (a Chat column).
- [x] **6.7** Docs in the same change: a "Follow it in a chat" section in
  the delegation guide (how it looks, busy rules, what the target can
  reach, `--no-chat`, `--ask NAME`); `reference/mcp-tools.md` adds
  `answer_delegation` and `mode`; `reference/cli.md` adds `--no-chat`,
  `--ask`, `SBX_TOOLS_CHAT`; `reference/agents.md` gains a chat column;
  `check-docs.mjs` gets `answer_delegation` in its tool-name pattern
  (`toolLike`); SKILL.md tells a target agent what the framed message means
  and to call `answer_delegation`; README; `site.ts` `delegation.tools`.
  Bump `cli/Cargo.toml` to 1.25.0 (Phases 5 and 6 ship together).
  **Done.** All of the above, plus `--ask` and `mode` in the MCP tool
  schema and the server's instructions (a `--caller` server tells its
  agent what the framed message means), and `docs/plan.md` Phase 21.

### Phase 7: per-agent live paths, opt-in with `--live` (DL22)

One task per agent, each only after its probe passed. Without `--live`
nothing in this phase changes how an agent starts.

- [x] **7.0** `sbx-tools run --live` and `SBX_TOOLS_LIVE=1`, parsed in
  `run.rs` beside `--no-chat`; the registry entry (DL15) records which path
  the chat uses. For an agent without a live path, one line and the relay.
  Tests: `tests/sbx-tools.test.sh` (flag parsed, not passed to `sbx
  create`, the line for an agent without one).
  **Done.** `RunArgs::live`; `live::path_for` maps claude/claude-acp,
  codex/codex-acp and opencode to a path; the registry's `path` and
  `session`. Another agent gets "--live: AGENT has no live path; questions
  from other agents are typed into its chat"; with no terminal (no chat)
  "--live needs the chat ...; starting as usual". opencode, whose chat is
  off (`chat: false`), gets the relay with `--live` only.
  `test_live_is_parsed_and_explained` (omp's line, `SBX_TOOLS_LIVE=1`,
  `--live` never in `sbx create`, the usual `sbx run`).
- [x] **7.1** opencode (P15): with `--live`, `sbx-tools run opencode` keeps
  opencode's shared server; the registry records the session id; delivery
  runs `sbx exec NAME opencode run --session <id> <message>` instead of the
  relay.
  **Done**, changed by P15: the session is read at delivery
  (`opencode session list --format json`, newest first), since the user
  makes it after the chat starts; nothing changes at start. The `sbx exec`
  runs on while the turn does and is ended once answered. End to end
  (sbx's opencode image, no provider key): the question showed in the
  chat and its turn ended with opencode's "Missing Authentication header".
  Found there: a turn's own error makes `opencode run` exit at once, so
  only an error about the session counts as a failed delivery
  (`live::opencode_refused`); the first try typed the question a second
  time.
- [x] **7.2** codex (P16): with `--live`, `sbx-tools run codex` (and
  `codex-acp`) starts the app-server daemon in the sandbox and the TUI with
  `--remote` to it; delivery runs `codex queue --thread <id> --resume`.
  **Done**, changed by P16: no change at start (the TUI already runs on
  the daemon); delivery reads the open thread from the newest
  `~/.codex/sessions/*/*/*/rollout-*.jsonl` (`live::codex_thread`) and runs
  `codex queue --thread ID --message MESSAGE --resume`. End to end in sbx's
  image and in `codex-acp` (local kit): the question showed in the open
  TUI and its turn hit the account's usage limit; the ask timed out after
  its 1 minute.
- [x] **7.3** claude (P17): with `--live`, `sbx-tools run claude` (and
  `claude-acp`) starts a background session and attaches; delivery runs
  `sbx exec -t NAME claude --resume <id> <message>`, and waits while
  `claude agents --json` reports it is waiting on a question.
  **Done.** `live::claude_start`: `claude --bg` with a first prompt (P17:
  a session starts with one), its short id from the output, the session
  id from `claude agents --json --all` (shape probed:
  `{id, sessionId, status, state, kind, ...}`); the chat runs
  `sbx run --name NAME -- attach <id>`. Delivery waits while the status or
  state names waiting, input, a permission or a question, then runs
  `claude --resume` on a host pseudo-terminal and closes it once its
  output is quiet for 3 s. End to end, from a `--caller copilot-e2e-chat`
  server with `mode: "chat"`: "7 x 8" showed in the attached TUI and claude
  answered 56 with `answer_delegation`, in sbx's image (9 s) and in
  `claude-acp` (local kit). A detached chat leaves the background session
  in the sandbox (`claude agents` lists it).
- [x] **7.4** Tests: the fake `sbx` records each delivery argv; the message
  is one argument, framed and sanitised as DL14; a failed delivery falls
  back to the relay; without `--live` the start command is unchanged. Each
  runs against sbx's image and the template for claude and codex. Docs:
  `reference/cli.md` (`--live`, `SBX_TOOLS_LIVE`), the chat section of the
  guide (what `--live` changes per agent, and that it is optional),
  `reference/agents.md` live-path column, SKILL.md, README. Bump
  `cli/Cargo.toml` to 1.26.0.
  **Done.** `test_live_codex_queues_the_question_on_its_thread` (the
  thread from a rollout file, `[codex][queue][--thread][ID][--message]`
  with the framed message as one argument, ESC and BEL gone, nothing
  typed), `test_a_failed_live_delivery_falls_back_to_the_relay` (`codex
  queue` fails: the relay types it, the log says why),
  `test_live_claude_attaches_to_a_background_session` (`claude --bg`, the
  registry's session, `sbx run ... -- attach ID`,
  `[exec][-t][-w]...[claude][--resume][SESSION][MESSAGE]`), unit tests for
  the id parsers and `opencode_refused`, and
  `test_live_is_parsed_and_explained` for the unchanged start. The end to
  end runs are under 7.1 to 7.3. Docs as listed, plus the `run` help
  text; `docs/plan.md` Phase 22.

### Phase 8: open a chat for the user on a Mac (DL11)

**Superseded (2026-12-26) by [rex-kit-plan.md](rex-kit-plan.md).** Shipped in
CLI 1.27.0 and removed in 1.34.0, with `rex_allowed`, the panes and their
tests. What follows is history.

Mac only, and last. On Linux, or a Mac without Rex for Mac, nothing
changes: `mode: chat` with no open chat falls back as DL10.

- [x] **8.1** With `--rex` on the caller's registration (or a setting),
  `mode: chat` with no open chat opens a Rex tab in the `sbx-tools` session
  running `sbx-tools run <agent> <caller's workspace>`, waits for its
  registry entry, then delivers through the relay socket. The agent comes
  from the `AGENTS` allowlist and the workspace from the caller's
  registration; the caller supplies neither as text. On Linux, or with no
  Rex app, it falls back as DL10.
  **Done.** `sbx-tools run --rex` writes `--rex` into the sandbox's
  registration (`delegation_reg::extra_args`, beside `--ask`). In
  `try_chat`, `mode: "chat"` with no open chat, on macOS (`cfg!`), with
  `--rex` and an agent whose row has `chat`, starts the ask on a
  `ChatTarget::Opening`: its thread opens the tab (`sbx-tools run AGENT
  <caller's primary workspace>`, label the sandbox name `sbx-tools run`
  will use), waits up to 3 minutes for that chat's registry entry, then
  goes on as for an open chat. The question waits for the user's first
  Enter in the new chat, as every chat does (P6). Elsewhere `mode: "chat"`
  is refused as before. End to end with real Rex for Mac: a
  `--caller copilot-e2e-chat --rex` server opened a claude chat in a tab
  of the `sbx-tools` session (registry in 10 s), the test pressed Enter in
  it as the user (`rex send-key` from the test, not the server), and
  claude answered 81 with `answer_delegation`.
- [x] **8.2** Enforce the boundary in code (DL11): every `rex` call goes
  through one function that accepts only `window new -s <session> ...`,
  `new sbx-tools --window ...` and `ls --json`, with the command after `--`
  being either the log pane or `sbx-tools run`; anything else is refused
  before `rex` runs. Unit test over every argv the server can build.
  Tests with a fake `rex`.
  **Done.** `rex_allowed` in `mcp.rs`: `ls --json`, `window new -s
  sbx-tools|session:<id> --focus=false --shell=none LABEL -- CMD` and
  `new sbx-tools --window LABEL --shell=none -- CMD`, where CMD is the log
  pane (`REX_PANE`, a `.log` view, its `.done`, this process's pid) or
  `<this sbx-tools> run AGENT /FOLDER` (an agent with `chat`, an absolute
  folder without `:`); `rex()` refuses anything else before spawning.
  `only_the_rex_commands_the_server_builds_are_allowed` builds every pane
  and tab argv (both session forms and the first-tab form) and checks
  `send`, `send-key`, `capture`, another script, another session, `shell`,
  a relative or `:` folder, another binary and a missing `--focus=false`
  are refused. `test_mode_chat_opens_a_chat_in_a_rex_tab_on_a_mac`: a fake
  `rex` records its argv and runs the tab's command (the relay in test
  mode); the question is answered through it; on Linux it checks the
  refusal and that `rex` never ran. Found while running the suite: the
  Rex pane tests failed now and then (1 in 6) because on macOS a pipe's
  close-on-exec flag is set after the pipe is made, so a kept ACP session
  started by another thread could hold `rex`'s stdout open and `rex()`
  waited for it; `rex()` now writes rex's output to files (0 in 15 after).
- [x] **8.3** Docs in the same change: the delegation guide's chat section
  (a new chat opens in a Rex tab on a Mac; what the tab runs; nothing
  changes elsewhere); `reference/cli.md` and `reference/mcp-tools.md` for
  `--rex`; the security boundary from DL11 in the guide; and the Rex
  session name `sbx-tools` documented as **reserved** for sbx-tools (it
  only adds tabs there, and when two sessions share the name it uses the
  oldest, so users should not name their own session `sbx-tools`); SKILL.md;
  README. Bump `cli/Cargo.toml` to 1.27.0.
  **Done.** As listed: "A new chat in Rex, on a Mac" in the chat section,
  a Rex item first in "How it stays contained", the reserved session name
  beside the panes, `--rex` for `run` and `mcp` in `reference/cli.md`,
  `mode` in `reference/mcp-tools.md`, SKILL.md, README, the `run` help
  text, `docs/plan.md` Phase 23.

**Check of today's `--rex` code** (`cli/src/mcp.rs`, CLI 1.21.0): it only
runs fixed commands. Every call goes through `rex()` (lines 1315 to 1380),
which runs the `rex` binary with no shell and stdin from `/dev/null`. The
only argument lists are built by `RexPane`: `window new -s sbx-tools
--focus=false --shell=none <sandbox> -- /bin/sh -c REX_PANE sh <view>
<done> <pid>` (`window_in`, 1248 to 1257, and `command`, 1269 to 1278),
`new sbx-tools --window <sandbox> --shell=none -- ...` (`new_session`, 1259
to 1267) and `ls --json` (1241). `REX_PANE` (1201 to 1203) is a constant
script that `tail -f`s a log view; the view holds agent output with
control characters removed (`TerminalSafe`), so it is shown, never run.
The tab label is the sandbox name (`dlg-<agent>-<folder>` from
`run::sanitize_name`, or a name the user allowed with `--allow-sandbox`,
which `allowed_sandbox_names`, lines 280 to 300, limits to letters,
digits, `.`, `_` and `-`, starting with a letter or digit, so it can't
become a flag). `rex send`, `send-key` and `capture` are never called. The
pane is opened on a thread beside the run (1071 to 1088), and a unit test
checks the pane's argv (1720). Gaps: (1) the boundary is held by code
review and one test, not enforced: the host server could call any `rex`
subcommand, so 8.2 adds the allowlist; (2) when two sessions are labelled
`sbx-tools`, the oldest is used, which may be one the user made; that only
adds a tab there, but the docs should say the label is reserved.

## Edge and failure cases

| Case | What happens |
| --- | --- |
| Caller sandbox removed while its server runs | Next tool call fails with "sandbox gone"; `mcp refresh` removes the registration |
| Workspace renamed or moved | Roots are read at server start; the caller re-attaches (new server) to pick up changes. `delegate` refuses a missing folder with today's single message |
| Agent's ACP command missing (older image or agent version) | `initialize` fails or the exec exits at once: the run retries once with the headless command and says so in the transcript |
| `dlg-claude-*` or `dlg-codex-*` made earlier from sbx's own image | Runs the headless command; the transcript says `sbx rm` it to get the template and ACP |
| User's open chat is sbx's own claude or codex | The relay or the live path delivers into it (DL6, DL22); ACP is only for headless runs |
| Agent asks for a host file through ACP | Refused: the broker advertises no `fs` capability (DL17) |
| Permission request in a user sandbox | Denied and listed in the result (DL18) |
| Target chat closed mid-ask | Relay answers `gone`; the ask is marked failed; `delegation_result` says the chat closed |
| Target agent never calls `answer_delegation` | Timeout message points at the chat; the answer is still visible there |
| Upstream yanks a release (deleted, or marked prerelease) | Before merge: the watcher closes its open PR with a comment. After release: nothing is unpublished; the failure issue says so, and the next upstream version supersedes it, or a human reverts the pin (a new image release) |
| Upstream release without Linux assets yet | No PR; retried each poll; a failure (the issue) after 24 hours |
| Downloaded archive doesn't match the API digest | The run fails before any file changes; the issue names the version and asset |
| New version over the size budget | CI fails on its PR, so it doesn't merge, and the watcher opens no later PR. A human raises the budget in that PR with the reason (image-size.md) or closes it to skip the version |
| Two terminals on one sandbox | One relay (5.2); the other terminal works without delivery |
| User passes `--static-mcp none` | No registration, no delegation, as asked |
| Old manual `sbx-tools` registration | Keeps working unchanged (no `--caller`, today's defaults); docs say it is no longer needed |
| `sbx env run` (`sbxenv.yaml`) | Not covered: it doesn't go through `sbx-tools run`. Docs say so; a later change can add the registration to `lifecycle.initialize` |

## Risks

- **On by default widens what a prompt-injected agent can do.** It can now
  start other agents on the user's quotas and, in chat mode, have a sibling
  chat use that sandbox's MCP servers and sign-ins. Mitigations: no new
  folders (DL2), same-project chats only (DL8), host-wide limits (DL4), a
  visible framed message the user can interrupt (DL14), opt-outs (DL3).
  The docs' "what it can reach" section must say this plainly.
- **ACP support is young in places.** copilot's ACP is a public preview,
  droid's mode is in the registry only, kiro's `session/load` is unclear,
  and ACP v2 is in progress. Mitigation: per-agent `acp_checked`, the
  headless fallback, and protocol v1 only until v2 is stable.
- **Adapter cadence vs Claude Code security fixes.** `claude-acp` ships
  the Claude CLI the adapter bundles, so a Claude Code fix reaches users
  only when the adapter releases and our bump PR merges. Mitigation: the
  weekly bump workflow; if the adapter lags a security fix, build the
  template with the standalone Claude CLI release and point
  `CLAUDE_CODE_EXECUTABLE` at it instead of the bundled one (still one
  claude, rule 11).
- **The bundled claude lags the latest** Claude Code, and sbx's own
  `claude` image, by days to weeks. Features may differ between the two.
- **Two claudes and two codexes to choose from.** Users see `claude` and
  `claude-acp` (and `codex`, `codex-acp`). The docs must say which to use:
  sbx's own for everyday chats, the templates when they want ACP and a
  chat that delegation can also drive headless.
- **Third-party sign-in for codex** (P22). sbx's proxy may not serve
  OpenAI sign-in to a template that isn't sbx's codex; then each codex-acp
  sandbox signs in once, kept in a kit-managed auth folder.
- **We build and ship codex-acp ourselves** from source with bun; a broken
  build or a bun change lands on us. The bump PR runs P20-style checks in
  CI before merge.
- **Image size.** About 200 MB per adapter archive; budgets from P23.
- **Auto-merge ships upstream changes unreviewed** (DL23, decided). An
  upstream release that breaks the adapter, or a compromised release,
  reaches users within hours. CI catches build, size and start-up failures,
  not behaviour. Mitigations: the smoke test and size budget gate every
  merge; `ACP_WATCH_PAUSED=1` (or disabling the workflow) stops new bumps
  at once; reverting the bump commit ships the previous adapter as the next
  image version.
- **Path-filtered CI and required checks.** With `ci-ok` required, a CI
  run that doesn't report blocks every PR; 3.5 makes it always report, and
  a PR touching only `docs/` checks that.
- **The watcher can stall.** One PR at a time means a stuck PR (size,
  flaky CI) holds back every later version until someone acts; the failure
  issue makes that visible. Upstream released about every 1 to 5 days in
  December 2026.
- **Scheduled workflows can be disabled** by GitHub after 60 days without
  repo activity on public repos; bump merges count as activity while they
  happen.
- **A new secret** (the App's private key or a PAT) with write access to
  the repo. Keep it to this repo and these permissions.
- **The relay sits in every interactive session.** A bug there breaks
  `sbx run` for everyone. Mitigations: falls back to `exec` without a
  terminal; `--no-chat`; on by default only once Phase 0 P5 to P8 pass for
  every agent (DL6).
- **Live paths change how `sbx run` starts claude, codex and opencode**
  (DL22). Contained by making them opt-in (`--live`): a user who doesn't
  pass it gets today's start-up and the relay.
- **Idle detection is a heuristic.** A message may arrive while the user is
  about to type. The 3-second and pending-input rules reduce this; P7 sets
  the numbers.
- **Registration clutter.** `sbx mcp ls` shows one `sbx-tools-*` per
  sandbox. Pruning in `mcp refresh` keeps it bounded.
- **sbx changes** (gateway tool naming, `--static-mcp` defaults, process
  model) can break DL1. P1 to P4 record today's behaviour for comparison.
- **Concurrent writes.** The delegated agent works in the caller's folder
  by default, as the caller may too. Same as today with `workspace`; the
  guide should say so.

## Open questions

1. Should chat mode also be offered to a chat on a **different** project
   when the user names it ("ask codex-otherproject ...")? This plan says
   only with `--ask NAME`.
2. Is 30 seconds the right first wait in `delegate` (DL5), given the
   gateway's ~50-second cut-off and a first sandbox creation of about a
   minute?
3. Once every agent passes ACP, should headless commands be deleted from
   `AGENTS` in one release, or kept one more release as a fallback?

## References

Checked 2026-12-16. The vendor CLIs were not run for this plan; Phase 0
runs them.

- Agent Client Protocol: <https://agentclientprotocol.com> (spec: methods,
  `session/update`, `session/request_permission`, `session/load`) and its
  agent registry.
- ACP Rust SDK, `agent-client-protocol` crate:
  <https://github.com/agentclientprotocol/rust-sdk> (read through Context7:
  v5 client API, `process` feature, v1 and unstable v2).
- claude-agent-acp: <https://github.com/agentclientprotocol/claude-agent-acp>
  (README and release v0.118.1: standalone archives, `CLAUDE_CODE_EXECUTABLE`,
  `--cli auth login`; asset digests from GitHub's release API).
- claude-agent-acp's release list through the GitHub API (8 latest
  releases on 2026-12-16: all stable, 8 assets each, 1 to 5 days apart),
  its `CHANGELOG.md` and release-please config.
- This repo: [release-workflow.md](release-workflow.md), `release.yml`,
  `ci.yml`; repo settings read with `gh api` (auto-merge off, `main` not
  protected).
- codex-acp: <https://github.com/agentclientprotocol/codex-acp> (v2.16.1:
  `package.json` bundle scripts, `CODEX_PATH`; npm
  `@agentclientprotocol/codex-acp`).
- Vendor docs for each agent's ACP mode: GitHub Copilot CLI (`--acp
  --stdio`), Cursor CLI, Devin CLI, docker-agent (`serve acp`, `serve
  a2a`), Factory droid (registry entry), Kiro CLI, opencode, Antigravity
  (`agy acp`, Remote Control), omp.
- Live paths: opencode v2 server and `run --session`; Codex app-server,
  `codex queue` and `--remote`; Claude Code background sessions
  (`--bg`, `attach`, `agents --json`, `--resume <id> "msg"`) and channels.
- A2A: the `a2aproject` organisation on GitHub, including `a2a-serve`.
- Local help (sbx v0.56.0, Rex for Mac, Claude Code 2.1.348, opencode
  2.5.1): `sbx create`, `sbx exec`, `sbx attach`, `sbx mcp add|load`,
  `rex send|send-key|capture`, `claude --help`, `opencode --help`.
