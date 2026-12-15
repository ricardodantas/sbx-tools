# Plan: every sbx agent, with your host skills, agents and MCP servers

Status: implemented (2026-12-15): steps 0–10 done on branch
`docs/agent-agnostic-plan`, not yet merged or released. Open questions decided below (recommended answers adopted). Target: sbx-tools CLI 1.20.0,
plus the next minor `omp` and `agy` image releases (a `shared/` change).
Step 0 (the sandbox checks) is done: phase 15.0 in [plan.md](plan.md). Findings marked **verified** were checked in the
code, on the owner's host or in an existing sandbox; findings marked
**assumption** still need the check named next to them.

## Goal

Two things, one release:

- **A. Docs.** The README, the website, the user docs, the agent skill and
  the CLI help present sbx-tools as a tool for any sbx agent. omp and agy
  are the two extra templates sbx-tools ships, not the product.
- **B. Host config for every agent.** `sbx-tools run <agent>` brings the
  user's own skills, subagents and MCP servers for that agent into the
  sandbox, for every agent it accepts. Rules and instructions come too when
  that is cheap and safe.

Done when:

- `sbx-tools run claude` opens Claude Code with the user's user-level
  skills (`~/.claude/skills`), subagents (`~/.claude/agents`) and every MCP
  server the sandbox can run, local (stdio) ones included;
- `sbx-tools run codex` (and each other agent with a row in the adapter
  table, step 1) does the same with that agent's own folders and MCP file;
- a skill or subagent removed on the host is gone from the sandbox after
  the next `sbx-tools run`;
- no token, sign-in, session or agent database reaches the sandbox without
  `--with-credentials`, and nothing writes back to the host;
- a sandbox that already exists picks up host changes on the next run, or
  sbx-tools says in one line why it can't and what to do;
- one "supported agents" table exists, and `pnpm check` fails when it
  disagrees with `init::BUILTIN_AGENTS` and `stage::TEMPLATES`;
- `scripts/test` and `pnpm check` (in `website/`) pass.

## Problem

1. **The docs read as an omp, agy and claude tool.** `sbx-tools run` has
   started every sbx agent since CLI 1.18.0 (`stage::TEMPLATES` plus
   `init::BUILTIN_AGENTS`, plan phase 14). The README, the site and the
   skill still lead with omp, agy and claude, and treat every other agent
   as a footnote ("any other sbx agent, plus the mise kit").
2. **Host skills, subagents and MCP servers don't reach most sandboxes.**
   Only omp and agy get a real config sync. claude gets remote MCP servers
   and nothing else. The other eight agents get nothing. The owner reports
   that skills and agents are missing in claude sandboxes too.

## Findings

### Why claude sandboxes have no skills or subagents

All verified.

| # | Finding | Evidence |
| --- | --- | --- |
| F1 | **claude has no allowlist.** `allow_list("claude")` falls through to `_ => &[]`, so `fill` copies no file for claude. The only claude step is `stage_claude_mcp`, which writes `.claude/mcp-servers.json`. | `cli/src/stage.rs:28-55` (`_ => &[]` at line 53), `cli/src/stage.rs:643-679` |
| F2 | **Nothing in a claude sandbox copies the staging folder into `$HOME`.** `sbx-config-sync` runs only from `sbx-launch`, the entrypoint of the omp and agy templates. claude starts from sbx's own entrypoint. The one in-sandbox step for claude is `CLAUDE_MCP_SYNC`, which touches only `mcpServers` in `~/.claude.json`. | `shared/bin/sbx-launch:141-143`, `docs/config-sync.md:208-212`, `cli/src/run.rs:317-367`, `cli/src/run.rs:641-643` |
| F3 | **What actually arrived.** The staging folder of the owner's existing claude sandbox holds only `.claude/mcp-servers.json`, `.gitignore` and `.sbx-meta`. Inside the sandbox, `~/.claude/skills` is empty, `~/.claude/agents` and `~/.agents` don't exist, and `~/.claude.json` lists sbx's `mcp-gateway` plus the six remote servers. | `~/.cache/sbx-tools/<name>/config` on the host; `sbx exec <name> -- ls ~/.claude ~/.claude/skills ~/.agents` |
| F4 | **Local (stdio) MCP servers are dropped for claude**, even though the mise kit puts `npx`, `uvx` and `node` shims in the sandbox. The host has two stdio servers in `~/.claude.json` (one runs `npx`, one runs `/bin/sh` with a host script). omp keeps its stdio servers; claude doesn't. | `cli/src/stage.rs:774` (skips entries without `url`); `bash -c 'command -v npx'` in the sandbox returns `/usr/local/share/mise/shims/npx`; plain `sh -c` does not find it (no `BASH_ENV`) |
| F5 | **sbx's own shared skills don't help yet.** The sbx skills store is empty on this host (`sbx skills ls`: "No skills found"). sbx links store entries into the agent's skills folder at sandbox start, so an empty store gives an empty `~/.claude/skills`. (Step 0: for claude, codex, cursor and opencode sbx mounts the whole store read-only over that folder instead of linking; see the per-agent table.) | `sbx skills --help`, `sbx skills ls` (sbx v0.56.0) |
| F6 | **Delegated claude sandboxes never get the MCP merge.** The delegation server creates claude sandboxes with `run::prepare`, which stages, but `sync_claude_mcp` is only called from `cmd_run`. | `cli/src/mcp.rs:992`, `cli/src/run.rs:641-643`; no call in `mcp.rs` |
| F7 | **`sbxenv.yaml` for claude carries no config at all.** `init` writes only the kits for built-in agents. | `cli/src/init.rs:55-58` (`render`), `docs/config-sync.md:363-364` |

### The other built-in agents

All verified.

| # | Finding | Evidence |
| --- | --- | --- |
| F8 | `syncs_config` is true only for omp, agy and claude. For the rest, `prepare` stages nothing, mounts no `/run/host-config` or `/run/host-auth`, and refuses `--with-credentials`. | `cli/src/run.rs:51-56`, `cli/src/run.rs:528-531`, `cli/src/run.rs:557-561`, `cli/src/run.rs:579-582` |
| F9 | The delegation server makes non-claude built-in sandboxes with its own plain `sbx create AGENT WS`, so they skip `run::prepare` entirely. | `cli/src/mcp.rs:1003-1013`, `cli/src/mcp.rs:1017-1033` |
| F10 | `shell-init` sends only `sbx run omp`, `agy` and `claude` to sbx-tools. `sbx run codex` stays plain sbx. | `cli/src/main.rs:164-171` |
| F11 | **sbx owns each agent's main instructions file** (`sbx kit inspect docker.io/sbx/<agent>:latest`, "AI File"): claude `~/.claude/CLAUDE.md`, codex `~/.codex/AGENTS.md`, opencode `~/.config/opencode/AGENTS.md`, devin and docker-agent `~/AGENTS.md`, cursor `~/workspace/AGENTS.md`. copilot, droid, kiro and shell list none. In the claude sandbox, `~/.claude/CLAUDE.md` starts with `<!-- sbx:guidance start -->`, and `~/.claude/settings.json` is sbx's (hooks, status line, permissions, model). Copying the host's files over them would remove sbx's guidance and hooks. | `sbx kit inspect` output; `sbx exec` in the claude sandbox |
| F12 | **MCP config formats differ per agent.** On this host: Claude Code keeps servers in `~/.claude.json` (`mcpServers`, JSON); Codex in `~/.codex/config.toml` (`[mcp_servers.NAME]`, TOML, 8 servers); opencode in `opencode.json` (`mcp`, with `type: local` or `remote`); Cursor in `~/.cursor/mcp.json`. The CLI has no TOML parser (`cli/Cargo.toml`: anyhow, clap, dialoguer, libc, serde_json). | host files, read for server names and transports only |

### Symlinks on the owner's host

Checked as a possible cause. It is **not** the cause for claude: nothing is
copied for claude, so no link is ever followed (F1). It matters for the
design.

- 229 of the 297 entries in `~/.claude/skills` are relative links into
  `~/.agents/skills`; `~/.agents` is itself a link into a dotfiles repo.
  `~/.claude/agents` and `~/.codex/agents` are links to provider folders of
  an agents repo inside the projects folder. `~/.codex/config.toml`,
  `~/.claude/settings.json` and `~/.config/opencode` are links into the
  dotfiles repo. (verified: `readlink`, `find -type l`)
- No link inside those skill or agent folders points elsewhere, and none
  dangles. (verified: `find -type l`, `find -L -type l`)
- The existing copier already handles this layout. In the agent's own
  folder every link is followed; in a folder a link leads to, only links
  that stay inside it are followed (`Scope`, `cli/src/stage.rs:396-424`,
  `455-503`; tests `copy_skips_links_out_of_a_linked_folder_and_loops` and
  `tests/sbx-tools.test.sh: test_stage_dereferences_symlinks`). So F1 is a
  missing allowlist, not a link problem. (verified)
- `sbx skills import` follows top-level links but skips links inside a
  skill (its `--help`). The sbx FAQ says a sandboxed agent can't follow
  links to host paths. Both rule out mounting these folders as they are.
- The agents repo sits under a folder that is the workspace of other
  sandboxes (`sbx ls`). A sandbox working there can edit subagent files that
  later get staged into other sandboxes. The host's own agents read the
  same files, so this adds no new reader, but it is a path from one sandbox
  to another. Noted under Risks.

### Size on the owner's host

Verified with `find -L | wc -l` and `du -shL`:

| Folder | Files | Size |
| --- | --- | --- |
| `~/.claude/skills` | 3,171 | 70 MB |
| `~/.agents/skills` | 2,911 | 63 MB |
| `~/.codex/skills` | 1,946 | 38 MB |
| `~/.claude/agents`, `~/.codex/agents` | 17 each | 140 KB |
| `~/.config/opencode` (with `node_modules`) | 3,685 | 62 MB |

One stage may copy 20,000 entries and 256 MiB (`MAX_ENTRIES`,
`MAX_BYTES`, `cli/src/stage.rs:87-88`). One agent fits. Most of the owner's
Claude skills are links into `~/.agents/skills`, so a careless stage for an
agent that reads both folders would copy them twice (133 MB) and list them
twice. Design 3 stages each skill once.

### What sbx itself offers

Verified with `sbx --help`, `sbx skills --help`, `sbx skills import
--help`, `sbx create --help`, `sbx mcp add --help`, `sbx cp --help`,
`sbx exec --help` and `sbx settings ls` (v0.56.0).

| Mechanism | Can | Can't |
| --- | --- | --- |
| `sbx skills import` / `add` and the skills store | Copies skills from `~/.agents/skills`, `~/.claude/skills`, `~/.config/opencode/skills`, `~/.copilot/skills`, `~/.cursor/skills`, `~/.factory/skills` (first copy of a name wins) into one store; links the store into "the agent's skills directory" at every sandbox start, read-only (`--skills` mode, default `readonly`, setting `skills.defaultMode`). Step 0: in `readonly` mode claude, codex, cursor and opencode get the store mounted read-only over that folder (the folder itself is read-only); copilot, devin and droid get per-entry links. | Per-agent or per-project sets: one store for every sandbox. Refresh on its own: the user re-runs `import`. Links inside a skill. Subagents, MCP servers, rules. Agents without a store folder: docker-agent, kiro, shell and the third-party templates (Docker's agent-skills page lists one folder per agent; see the per-agent table). Experimental. |
| `sbx mcp add` and the MCP gateway | Registers a remote server (OAuth handled on the host, tokens never enter the sandbox) or a stdio server that **runs on the host**; the sandbox reaches it through `MCP_GATEWAY_URL`. | Reach a sandbox without `--static-mcp` at create or `sbx mcp load` later. Isolation for stdio servers: they run with the user's full host permissions. |
| Extra workspace `PATH:TARGET:ro` on `sbx create` | A read-only mount of the staging folder (what sbx-tools uses today). | Change after create. |
| `sbx exec [-i] NAME CMD` | Runs a command in the sandbox, starting it if stopped; `-i` keeps stdin open. | Run before sbx's own entrypoint. |
| `sbx cp` | Copies files between host and sandbox. | Keep ownership right: files keep the host's numeric UID and GID. |
| `kit.shortcuts.<agent>` | Points a built-in agent name at another kit. | Hook a config copy into sbx's own entrypoint. |

## Design options

**A. Use only sbx's native mechanisms.** `sbx skills import` for skills,
`sbx mcp add` for every MCP server. Rejected as the default:

- the skills store is one global set, refreshed by hand, experimental, and
  carries no subagents or rules;
- registering every stdio server with `sbx mcp add --command` runs it on
  the host with full permissions, which undoes the sandbox for that tool;
- gateway servers reach a sandbox only through `--static-mcp` or
  `sbx mcp load`, and the delegation server already uses
  `--static-mcp none` to stop loops.

Kept: sbx-tools stays compatible with the store (store links win over
staged copies, step 4), the docs point to `sbx skills import` for people
who want one shared set, and `sbx mcp add` stays the documented route for
a stdio server that needs a host-only program.

**B. Bind the host folders into the sandbox** (`~/.claude/skills` at
`/home/agent/.claude/skills`, read-only or read-write). Rejected, as in
`docs/config-sync.md` option A: links into the dotfiles and agents repos
don't resolve in the VM, a read-write bind lets the sandbox change host
config, and a bind over the skills folder fights sbx's own store links.

**C. One adapter per agent on the existing pipeline (D5).** Chosen.
Stage an allowlist per agent on the host, mount it read-only at
`/run/host-config`, and copy it into `$HOME` in the sandbox. Templates
keep doing the copy in `sbx-launch`. Built-in agents, whose entrypoint is
sbx's, get the copy through `sbx exec` before every attach, the way claude
gets its MCP merge today. It reuses the allowlist, the secret scrubbing,
the symlink rules and the host-allow check that already passed review, and
it gives every agent the same behaviour.

Inside C, one more choice: **how files get into a built-in sandbox.**

| Way | For | Against |
| --- | --- | --- |
| Read-only mount + `sbx exec` copy (chosen) | Proven for claude in phase 9; same mount as templates and the delegation server; files are owned by the agent user. | A sandbox made without the mount (plain `sbx run claude`, or sbx-tools 1.18 and 1.19 for codex and the rest) needs `sbx rm` once. |
| Tar stream over `sbx exec -i` | Works for any existing sandbox; no mount. | Streams up to 70 MB on every attach; needs `tar` in every image and care with macOS extended attributes. Deferred (open question 4). |
| `sbx cp` | No mount. | Files keep the host UID and GID, so the agent user may not read them. |

## Design

### 1. One adapter table

A new module, `cli/src/agents.rs`, holds one row per agent that
`sbx-tools run` accepts (`stage::TEMPLATES` and `init::BUILTIN_AGENTS`).
It replaces `allow_list` and `agents_for` in `stage.rs`. A row says, for
that agent:

- `skills`: host folder(s) and the sandbox folder, relative to `$HOME`;
- `subagents`: host folder and sandbox folder, and the file pattern;
- `rules`: the host file and how it reaches the sandbox (step 6);
- `mcp`: the host file, its format (`ClaudeJson`, `McpServersJson`,
  `CodexToml`, `OpencodeJson`, ...), and the sandbox file and key;
- `extra`: other allowlisted paths (the omp and agy rows keep today's
  lists unchanged);
- `credentials`: host sign-in files, staged only with `--with-credentials`;
- `entry`: `Template` (copy runs in `sbx-launch`) or `Builtin` (copy runs
  through `sbx exec`);
- `none_reason`: set when the agent has nothing to bring (`shell`).

A unit test fails when a name in `BUILTIN_AGENTS` or `TEMPLATES` has no
row, the same way `mcp.rs` checks its `AGENTS` table today.

The rows come from the per-agent table below. Fields marked **verified**
there go in as they are. Fields step 0 could not list (sign-in, no
listing command) go in from the docs, and the reference page marks them
"not checked"; nothing in them is claimed as verified.

### Per-agent locations

Sources: each agent's official docs or source, collected for this plan
(step 8 adds each agent's pages to `docs/references.md`), then checked in
step 0 (phase 15.0 in [plan.md](plan.md)) in one throwaway sandbox per
agent on sbx v0.56.0. Paths are relative to `$HOME` (`/home/agent` in every
image), the same on host and sandbox.

Marks used in the table:

- **verified**: a probe file at that path survived sbx's container start
  and the agent's launch, and the agent's own command listed it (the
  command is named).
- **kept, not listed**: the probe file survived sbx's start and the
  agent's launch, but no listing was possible: the agent needs sign-in
  (devin, kiro, droid, cursor) or has no listing short of sending a prompt
  (claude skills and subagents, copilot subagents). The location rests on
  the docs or source only; these fields are **removed from the verified
  claims**, and the reference page must say "not checked".
- **not tested**: not probed in step 0; removed from the verified claims.

| Agent | Skills | Subagents | MCP file, key, format | Rules (where host rules go) | sbx in that sandbox | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| claude (2.1.347) | `.claude/skills` (docs; kept, not listed). Does not read `.agents/skills` (not in docs) | `.claude/agents/*.md`, frontmatter (docs; kept, not listed) | `.claude.json` `mcpServers`, JSON; stdio `command/args/env`, remote `type` + `url` + `headers`; `${VAR}` expanded (docs). **verified** (`claude mcp list`) | `.claude/rules/sbx-tools-host.md` (docs; kept, not listed); sbx owns `.claude/CLAUDE.md` | **Store mounted read-only over `.claude/skills`** (not linked: the folder itself is read-only unless the sandbox is made with `--skills off`). Gateway `mcp-gateway` in `.claude.json` (`type: http`). Writes `.claude.json`, `settings.json`, `CLAUDE.md` | `CLAUDE_CONFIG_DIR` moves both; credentials `.claude/.credentials.json` (sbx seeds placeholders, seen) |
| codex (0.177.4) | `.agents/skills` **verified**; deprecated `.codex/skills` **verified** (both in `codex debug prompt-input`) | `.codex/agents/*.toml` **verified** (`codex debug prompt-input`) | `.codex/config.toml` `[mcp_servers.NAME]`, TOML; stdio `command/args/env/env_vars/cwd`, HTTP `url`, `bearer_token_env_var`, `http_headers`, `env_http_headers`; no `${VAR}` (docs). **verified** (`codex mcp list`) | sbx owns `.codex/AGENTS.md` (seen); marked block not tested | **Store mounted read-only over `.agents/skills`.** Gateway `[mcp_servers.mcp-gateway]` (`url`, `required = true`, `http_headers`). `config.toml` is plain TOML with comments, written by sbx (also `model_provider = "sandboxd"`, `notify`, project trust) | `CODEX_HOME`; credentials `auth.json`, `.credentials.json` |
| copilot (1.0.126) | `.copilot/skills` **verified** (Personal), `.agents/skills` **verified** (Inherited) (`copilot skill list`, run from the workspace) | `.copilot/agents/*.agent.md` (docs; kept, not listed) | `.copilot/mcp-config.json` `mcpServers`, JSON; `type: local/stdio/http/sse`; `${VAR}` expanded (docs). **verified** (`copilot mcp list`) | `.copilot/instructions/sbx-tools-host.instructions.md` **verified** (`copilot instruction list`) | Store **linked**: one symlink per entry in `.copilot/skills` to `/run/sbx/skills-shared/NAME`; folder writable. Gateway **wired**: `mcp-gateway` (`type: http`, `tools: ["*"]`) | `COPILOT_HOME`; `config.json` may hold a plain token, `mcp-oauth-config/`, `mcp-secrets/`, `providers.json`: never staged |
| cursor (cursor-agent 2026.12.14) | `.cursor/skills` (in cursor-agent's code with `.claude/skills`, `.codex/skills`, `.agents/skills`, `.grok/skills`; kept, not listed: sign-in) | not read by `cursor-agent` (docs): none | `.cursor/mcp.json` `mcpServers`, JSON; `${env:NAME}`, `${userHome}` (docs). **verified** read (`cursor-agent mcp list`), but each server shows "not loaded (needs approval)" until `cursor-agent mcp enable NAME` or `--approve-mcps` | none at user level: skip | **Store mounted read-only over `.cursor/skills`.** No MCP file: gateway not wired. Writes `.cursor/cli-config.json`, `~/workspace/AGENTS.md` | The merge creates `.cursor/mcp.json`; approval is the user's (docs say so) |
| devin (3000.17.20) | `.agents/skills`, `.config/devin/skills` (docs; kept, not listed: sign-in) | `.config/devin/agents/` (docs; kept, not listed: sign-in) | `.config/devin/mcp_config.json` `mcpServers`, JSON (docs). **sbx rewrites this file at every container start**, dropping other servers; a server written after the start survives the agent's launch. Not listed: sign-in | `.config/devin/AGENTS.md` (docs; not tested; sbx's file is `~/AGENTS.md`) | Store **linked** in `.agents/skills` (writable). Gateway `mcp-gateway` (`transport: http`) | Every `devin` subcommand (`mcp`, `skills`, `rules`) starts a login. Credentials `.local/share/devin/credentials.toml` |
| docker-agent (v1.171.0) | `.agents/skills` **verified** (`docker-agent debug skills AGENT.yaml`, agent with `skills: true`); `.codex/skills`, `.claude/skills` and the symlink rule not tested (source) | none at user level (agents live in agent YAML files) | none at user level: MCP servers are toolsets in agent YAML | sbx owns `~/AGENTS.md` (seen) | No skills store, no MCP file, gateway not wired | Row: skills only |
| droid (1.33.0) | `.factory/skills`, `.agents/skills` (docs; kept, not listed: sign-in) | `.factory/droids/*.md` (docs; kept, not listed: sign-in) | `.factory/mcp.json` `mcpServers`, JSON; `${NAME}` expanded (docs). **verified** (`droid mcp list`, source `user`) | `.factory/AGENTS.md` (docs; not tested; no sbx file) | Store **linked** in `.factory/skills` (writable). No MCP file: gateway not wired | Launch fails without sign-in (sbx's placeholder `FACTORY_API_KEY` is rejected). `settings.json`, `settings.local.json` never staged |
| kiro (kiro-cli 3.10.3) | `.kiro/skills`, `.agents/skills` (docs; kept, not listed: sign-in) | `.kiro/agents/` JSON or Markdown (docs; kept, not listed: `kiro-cli agent list` needs sign-in) | `.kiro/settings/mcp.json` `mcpServers`, JSON; `${VAR}` (docs). **sbx rewrites this file at every container start**, as for devin. Not listed: sign-in | `.kiro/steering/sbx-tools-host.md` (docs; kept, not listed) | No skills store. Gateway `mcp-gateway` | `KIRO_HOME`; credentials in `.local/share/kiro-cli/data.sqlite3` (excluded by `*.sqlite*`) |
| opencode (v2.5.1) | `.config/opencode/skills`, `.claude/skills`, `.agents/skills` **verified** (`opencode api GET /api/skill`) | `.config/opencode/agents/*.md` **verified** (`opencode debug agents`) | `.config/opencode/opencode.json`: both `mcp.NAME` and `mcp.servers.NAME` **verified** accepted (`opencode mcp list`; `opencode debug config` turns `mcp.NAME` into `servers`); `type: local` with `command` as one array, `remote` with `url`; `{env:VAR}` (docs) | sbx owns `.config/opencode/AGENTS.md` (seen); marked block not tested | **Store mounted read-only over `.config/opencode/skills`.** Gateway `mcp.mcp-gateway` (the `mcp.NAME` form; `type: remote`, `enabled: true`) | `OPENCODE_CONFIG_DIR`; host folder has `node_modules` (excluded). A running background service caches the config: `opencode service restart` after a merge into a running sandbox |
| shell | none | none | none | none | none | `none_reason`: no agent |
| omp (template) | `.omp/agent/skills`, `.agents/skills` (docs) | `.omp/agent/agents/*.md` | `.omp/agent/mcp.json` `mcpServers` | `.omp/agent/AGENTS.md`, `RULES.md`; also `~/.agents/AGENTS.md` | `sbx-launch` copies; gateway added by `sbx-launch` | Today's list stays; add `.agents/skills` (step 2). Not in step 0's scope |
| agy (template) | `.gemini/config/skills`, `.agents/skills`; legacy `.gemini/skills` | `.gemini/config/agents/` | `.gemini/config/mcp_config.json` `mcpServers` (`serverUrl`) | `.gemini/GEMINI.md`, `.gemini/config/rules/` | as omp | Today's list stays; add `.agents/skills`. Not in step 0's scope |

Every built-in image (Docker Hardened Images, Debian 13, user `agent`) has
`sh` (dash), `bash`, `find`, `cp`, `sed`, `mkdir`, `jq`, `mv`, `cat` and
`readlink`. sbx names its gateway entry `mcp-gateway` in every MCP file it
writes (claude, codex, copilot, devin, kiro, opencode); cursor, droid and
docker-agent get no MCP file.

What this means for the design:

- **`~/.agents/skills` is the shared folder** that codex, copilot, devin,
  docker-agent, droid, kiro, opencode, omp and agy all read (cursor-agent
  too, per its code). Stage it for every one of them. For codex and devin
  it is the *only* user skills folder besides the deprecated one, which is
  why codex sandboxes would have none of the owner's skills without it.
- An agent that reads both `.agents/skills` and its own folder would list
  a skill twice when both hold it. When an entry in the agent's own folder
  resolves to the same real folder as an `.agents/skills` entry (the
  owner's `~/.claude/skills` links do), stage it once, in `.agents/skills`
  (design 3). claude doesn't read `.agents/skills`, so its own folder gets
  the real copy.
- **sbx's skills store comes in two ways, and one blocks the copy**
  (step 0 finding; this changes design 4 and steps 5 and 6):
  - *Mounted*: claude, codex, cursor and opencode get the store mounted
    read-only **over** the skills folder in their row (`.claude/skills`,
    `.agents/skills`, `.cursor/skills`, `.config/opencode/skills`), empty
    store or not. Nothing can be written there. With `--skills off` at
    `sbx create` the folder is a plain writable one (checked for all
    four).
  - *Linked*: copilot, devin and droid get one read-only symlink per store
    entry into a writable folder (`/run/sbx/skills-shared/NAME`), so the
    "never write through a link" rule covers them and store entries win by
    name.
  - docker-agent and kiro get no store.

  So `sbx-tools run` must create claude, codex, cursor and opencode
  sandboxes with `--skills off` when it stages host skills for them (the
  host skills replace sbx's store there; the owner's store is empty, so
  nothing is lost today), unless the user passes their own `--skills`, in
  which case skills for that folder are skipped with one line. An existing
  sandbox made without `--skills off` keeps the read-only mount: skills for
  that folder are skipped with the "sbx rm once" note. For codex, copilot
  and opencode a second folder they read (`.codex/skills`,
  `.claude/skills`) is writable even with the store mounted, but using it
  would put a skill under the wrong agent's folder; not recommended.
- **devin and kiro lose merged MCP servers on every container start**:
  sbx rewrites their MCP file then. `sbx exec` starts the container before
  the merge and `sbx run` attaches to the running container, so the
  planned order (start, merge, attach) works; a later `sbx stop` and plain
  `sbx run` drops them until the next `sbx-tools run`. claude, codex,
  copilot and opencode keep merged servers across restarts.
- The gateway is wired for claude, codex, copilot, devin, kiro and
  opencode (copilot too, unlike Docker's MCP gateway page). That only
  matters for delegation (the caller side) and needs no change here.

### 2. What is staged, and what never is

- The rules in `docs/config-sync.md` stay: allowlist only, `EXCLUDES`
  apply inside every folder, config files lose their secrets unless
  `--with-credentials`, no write-back.
- Never staged for built-in agents, whatever the row says: the agent's
  `settings.json` or other settings file (sbx writes its own, F11), plugin
  folders (gigabytes, host binaries), history, sessions, caches, logs,
  SQLite files, auth files.
- Skills and subagents are copied as they are, as for omp today. A key
  written into a skill reaches the sandbox; the docs already say so.
- Staging layout is unchanged: the staging folder mirrors `$HOME`, plus
  `.sbx-meta` and `.gitignore`.

### 3. Symlinks and size

- Keep the copier's `Scope` rules ([Symlinks](#symlinks-on-the-owners-host)).
  They already follow the
  owner's links into the dotfiles and agents repos and refuse links that
  leave a linked folder.
- **Copy each skill once.** For an agent that reads `.agents/skills`, an
  entry in its own skills folder that resolves to the same real folder as
  an `.agents/skills` entry is not staged again (the agent would list it
  twice). For claude, which doesn't read `.agents/skills`, its own folder
  gets real copies. The owner's `~/.claude/skills` (70 MB, mostly links
  into `~/.agents/skills`) is then staged once for claude, and
  `~/.agents/skills` (63 MB) once for codex.
- Keep `MAX_ENTRIES` and `MAX_BYTES`. Report the staged totals with
  `--dry-run`, so a user near the limit can see why.

### 4. Copying into a built-in sandbox

- `shared/bin/sbx-config-sync` becomes POSIX `sh` (today it is bash).
  Step 0 found `bash` and `jq` in every built-in image, so POSIX `sh` is
  no longer required for them: step 4 may keep bash and run it as
  `sbx exec NAME bash -c SCRIPT` (decide in step 4; dash is `/bin/sh`).
  The CLI embeds it with `include_str!` and runs it before `sbx run`, for
  built-in agents. The
  templates keep running it from `sbx-launch`. One script, two callers.
- New behaviour in the script, for both callers:
  - **Prune what it put there last time.** It records the files it copied
    in `~/.sbx-tools/managed` (one path per line, relative to `$HOME`).
    On the next run it removes listed files that are no longer staged, and
    then empty folders it created. Files it did not create are never
    removed.
  - **Never write through a link.** If the target path is a symlink (sbx's
    skills store links its entries in read-only for copilot, devin and
    droid), the staged copy is skipped with one line naming the skill: the
    store copy wins.
  - **Skip a read-only folder.** claude, codex, cursor and opencode
    sandboxes made without `--skills off` have the store mounted read-only
    over their skills folder (step 0); the script skips that folder with
    one line instead of failing the whole copy.
  - **Rewrite the host home path** in text files, as today.
- Exit codes: 0 done, 3 no `/run/host-config` (the sandbox was made
  without it). On 3, `sbx-tools run` prints the existing one-line note:
  "NAME was not made by sbx-tools, so your config can't reach it; to fix:
  sbx rm NAME, then sbx-tools run AGENT". Any other failure logs one line
  and the agent still starts.

### 5. MCP servers

- **Read** each agent's own host MCP file into one internal shape:
  `name`, and either `Stdio { command, args, env, cwd }` or
  `Remote { url, transport, headers }`. Parsers per format: JSON
  (`serde_json`, already a dependency) and TOML for Codex (`toml_edit`, a
  new dependency, so sbx's own `config.toml` keeps its comments and
  layout when the CLI merges into it).
- **Like for like.** An agent gets the servers from its own host config,
  never another agent's. Copying Claude's servers into Codex is a separate
  feature (open question 2).
- **Filter**, with one log line per server left out, by name and reason:
  - sbx's gateway entry: `mcp-gateway` in every file sbx writes (claude,
    codex, copilot, devin, kiro, opencode; verified in step 0);
  - any server whose command is `sbx-tools` (the delegation server; a
    sandbox must not reach it this way, plan D11);
  - remote servers: the same URL and header scrubbing as today
    (`scrub_json`, `scrub_url`);
  - stdio servers: kept when `command` is a bare name the sandbox can
    run (a list: `npx`, `uvx`, `bunx`, `node`, `python3`, `uv`, `bun`,
    `docker` excluded), or a path under the host home that the stage also
    copies. Left out when it is an absolute host path (`/bin/sh` with a
    host script, `/opt/homebrew/...`, `/Applications/...`): the log names
    the server and says `sbx mcp add NAME --command ...` runs it on the
    host instead, with the trade-off in one sentence.
  - `env` values: scrubbed as today (references kept, literal secrets
    dropped).
- **Stage** the filtered servers as `.sbx-tools/mcp/<agent>.json` in the
  staging folder, in the internal shape. The full entries go to the
  `auth/` folder only with `--with-credentials`, as for claude today.
- **Allow hosts.** `allow-mcp-hosts` reads the new staged files, and
  `own_mcp_hosts` reads every adapter's host MCP file (TOML included), so
  the "your own config names it too" check covers every agent.
- **Merge on the host, write in the sandbox.** For a built-in agent,
  before `sbx run`:
  1. `sbx exec NAME cat FILE` reads the sandbox's MCP file (at most
     16 MiB, like `read_config`); missing is fine.
  2. The CLI merges in Rust: it removes the servers it added last time
     (names kept in `~/.sbx-tools/mcp-<agent>.json` in the sandbox, read
     in the same `exec`), adds the staged ones, and keeps every other
     entry, sbx's gateway included. A host name that clashes with an sbx
     entry is skipped and logged.
  3. `sbx exec -i NAME sh -c 'cat > FILE.sbx-tmp && mv FILE.sbx-tmp
     FILE'` writes it back, with the new name list.

  This replaces `CLAUDE_MCP_SYNC` (which needs `jq` in the image; only the
  claude image is known to have it). The file read from the sandbox is
  untrusted: it is parsed with size limits and never executed.
- **Write in the form the sandbox file uses.** opencode has two forms
  (`mcp.servers.NAME`, and the deprecated `mcp.NAME` the owner's host
  uses); the writer keeps whichever the sandbox file already has, and the
  reader accepts both. opencode's `command` is one array; the internal
  shape splits it into `command` and `args`.
- Templates keep their own MCP files (`.omp/agent/mcp.json`,
  `.gemini/...`), copied by `sbx-config-sync`, as today.

### 6. Rules and instructions

Cheap, but not free: sbx writes its own guidance into the same file (F11),
and host rules often name host-only tools. So:

- **Off by default for built-in agents** in this release; on with
  `--sync rules` (step 7). omp and agy keep copying their rules files as
  today.
- Never replace sbx's file. Where the agent loads a rules folder, the host
  file goes to a side file there: `~/.claude/rules/sbx-tools-host.md`
  (Claude Code loads `~/.claude/rules/*.md`, verified in its memory docs),
  `~/.copilot/instructions/sbx-tools-host.instructions.md`,
  `~/.kiro/steering/sbx-tools-host.md`. Where sbx owns the only file
  (codex `~/.codex/AGENTS.md`, opencode `~/.config/opencode/AGENTS.md`),
  the CLI appends a block between `<!-- sbx-tools:host-rules start -->`
  and `<!-- sbx-tools:host-rules end -->` and replaces it on each run.
  Where neither sbx nor a folder is involved (devin, droid), the host file
  is copied to its own path. cursor has no user-level rules file: skipped.
- Imports in the host file (`@FILE` in `CLAUDE.md`) are followed only when
  the target is inside the agent's own config folder, and are staged with
  it.

### 7. Flags and defaults

- New: `--sync LIST`, a comma list of `skills`, `agents`, `mcp`, `rules`,
  or `none`. Default for every agent: `skills,agents,mcp`. omp and agy
  keep copying everything on their allowlist whatever the list says
  (their configs mix these in one tree); `--sync none` still turns their
  copy off.
- `--no-sync` stays and means `--sync none`.
- `SBX_TOOLS_SYNC` sets the default list.
- `--with-credentials` works for an agent whose row lists credential
  files. In this release only omp, agy and claude have them (unchanged);
  it stays refused for the rest (open question 5).
- `run.rs` parses `--sync` by hand like its other flags, so
  `website/scripts/check-docs.mjs` finds it (`"--sync" =>` arm).

### 8. Existing sandboxes

- Every `sbx-tools run` restages and re-copies, so host changes reach a
  sandbox on its next run, as they do for omp today.
- A sandbox made without `/run/host-config` gets the one-line `sbx rm`
  note (step 4) and starts as it is. This hits codex and the other agents'
  sandboxes made by CLI 1.18 and 1.19, and any made by plain `sbx run`.
  The release notes say so.
- Create-time things (mounts, kits) stay create-time, as today.

### 9. Delegation server

- `Create::Builtin` goes away: every delegated sandbox is made with
  `run::prepare` and gets the same copy and MCP merge as `sbx-tools run`
  (fixes F6 and F9). The copy and merge move from `cmd_run` into a
  function both call (`run::sync_into(name, agent, &RunArgs)`).
- Delegated sandboxes keep `--static-mcp none`, and the filter in step 5
  drops any server that runs `sbx-tools`, so a delegated agent still
  can't start more sandboxes.
- The delegate tool's description (`cli/src/mcp.rs:448`) changes from
  "omp, agy and claude start with the user's host config" to every agent.

### 10. `shell-init`

Recommended: route `sbx run AGENT` to sbx-tools for every agent with an
adapter row except `shell`, so `sbx run codex` behaves like
`sbx run claude`. Plain sbx stays one word away: `command sbx run codex`.
This changes what `sbx run codex` does for users who ran `sbx-tools
setup`, so it needs the owner's yes (open question 1). Until then the
docs say `sbx-tools run codex`.

### 11. `sbxenv.yaml`

Not in this release. `sbx env run` has a host hook before start
(`initialize`) but no known host hook after the sandbox starts and before
the agent attaches, which built-in agents need for the copy. `init` keeps
writing only the kits for built-in agents, and the docs say so plainly.
Open question 6.

## Part A: docs inventory

Each row is a claim that ties sbx-tools to omp, agy and claude. "Change"
says what replaces it. The lead framing everywhere: *sbx-tools runs any
sbx agent with your skills, subagents, MCP servers and toolchain; it also
ships two extra agents, omp and agy, as templates.*

| File | Section and claim today | Change |
| --- | --- | --- |
| `README.md:25-37` | Intro bullets: "More agents. Templates for agents sbx doesn't ship yet (Oh My Pi, Google Antigravity), plus sbx's own Claude Code with your MCP servers." "Your config comes along. MCP servers, skills, agents and settings" (true today for omp and agy only). | First bullet: "Any sbx agent, your setup. Claude Code, Codex, Copilot and every other agent sbx ships start with your skills, subagents and MCP servers." Templates become one bullet: "Two more agents: Oh My Pi and Google Antigravity, as templates." |
| `README.md:44-51` | Console block: claude ("with your MCP servers"), omp, agy, then "`sbx-tools run codex # any other sbx agent`". | Lead with `sbx run claude` and `sbx run codex` (or `sbx-tools run codex` until open question 1), both "with your skills, agents and MCP servers"; omp and agy after. Keep each `commandIndex` row's `base arg` identical in `site.ts`. |
| `README.md:57-59` | "`claude`, `omp` and `agy` get your host config". | "Every agent gets your host config." |
| `README.md:62-68` | "A Claude subscription works in omp through the `sbx` credential proxy" in a generic "Secrets" bullet. | Move to the omp section; the bullet speaks of all agents. |
| `README.md:89` | Quick start: `sbx run claude     # or omp, agy`. | `# or codex, copilot, omp, any sbx agent`. |
| `README.md:96-104` | "What's included": `sbx-tools` CLI row "Starts `claude`, `omp` and `agy` with your host config". | "Starts any sbx agent, and the omp and agy templates, with your host config". Add a link to the supported-agents page. |
| `README.md:238-258` | "Start an agent": per-agent comments; "Only omp, agy and claude get your host config; `sbx run codex` and the other sbx agents stay plain sbx". | One example per kind (built-in agent, template); the sentence becomes the `--sync` defaults and a link to the agents page. |
| `README.md:260-267` | Options table: `--with-credentials` "(omp, agy, claude)"; no `--sync`. | Add `--sync LIST`; keep the credentials note but say "agents with credential files (omp, agy, claude)". |
| `README.md:272-297` | "Claude Code with your MCP servers": "Local servers are skipped". | Retitle "MCP servers"; for every agent; stdio servers that run with `npx`, `uvx` and the like now come along, host-only programs don't, with the `sbx mcp add` pointer. |
| `README.md:329-332` | `init`: "For `omp` and `agy`, the file copies your host config ... For built-in agents ... only adds the kits". | Keep the fact, say why (no post-start host hook), link to open question 6 being decided. |
| `cli/README.md:17-31, 75, 93-102` | Same intro, console block and table as the README; "routes `sbx run omp`, `sbx run agy` and `sbx run claude`"; "`sbx run claude` ... plus your remote MCP servers". | Same changes as the README. |
| `skills/sbx-tools/SKILL.md:3` | Frontmatter `description` leads with "omp, agy, claude". | "Run any Docker Sandboxes agent (claude, codex, copilot, ... or the omp and agy templates) with the user's skills, subagents and MCP servers". |
| `skills/sbx-tools/SKILL.md:8-12` | "`sbx-tools` starts the `omp` ... and `agy` ... templates". | "`sbx-tools` starts any sbx agent, plus two templates (omp, agy), with the user's host config". |
| `skills/sbx-tools/SKILL.md:30-44` | "Start an agent": omp first; claude gets remote MCP only; other agents "get the mise kit and the 1Password token but no host config". | Generic first; `--sync`; what each agent gets comes from the agents page. |
| `website/src/data/site.ts:99-102` | `commandIndex` rows: claude "with your remote MCP servers", omp "with your skills and settings", codex "Any other sbx agent, plus the toolchain and your 1Password token". | claude and codex "with your skills, agents and MCP servers"; omp and agy last. `base`/`arg` stay equal to the README lines. |
| `website/src/data/site.ts:112-121` | Before/after diff is `sbx run omp`: "an empty ~/.omp and ~/.gemini". | `sbx run <agent>`: "an empty ~/.claude, ~/.codex, ..." |
| `website/src/data/site.ts:132-146` | Config sync block: "A Claude subscription reaches omp through the sbx credential proxy"; diagram `~/.omp   ~/.gemini`. | Diagram `~/.claude  ~/.codex  ~/.omp  ...`; the proxy line moves to the templates page. |
| `website/src/content/docs/docs/index.md:10-23, 28-41, 56-58` | Same intro bullets; console block without codex; "Use `claude` ..., `omp` ..., and `agy`"; table: CLI "runs two host-side MCP servers" and line 49 "the two MCP servers" (stale since 1.18.0 removed op-mcp). | Same framing as the README; **fix the stale "two MCP servers"** to one (`sbx-tools mcp`). |
| `website/src/content/docs/docs/quick-start.md:23-50` | "Pick `claude` ..., `omp` ..., or `agy`"; "copies in your host config" for claude (it doesn't, F1); "What came along": omp and agy get everything, claude remote MCP only. | "Pick any agent"; "What came along" per kind, generated from the agents page wording. |
| `website/src/content/docs/docs/guides/running-agents.md:3, 6-33, 44-48, 208-240` | Description "Start claude, omp, agy or any sbx agent"; "All three add the mise kit ... and copy in your host config"; other agents "no host config, so `--with-credentials` is refused"; "Claude and MCP servers" section, "Local servers are skipped". | "Start any sbx agent with your host config"; one paragraph for every agent; `--sync`; "MCP servers" section for every agent. |
| `website/src/content/docs/docs/guides/config-sync.md:6-8, 18-21, 32-38, 87-107, 131-143` | "a fresh sandbox starts with an empty `~/.omp` and `~/.gemini`"; "The template's launcher copies it"; examples use `sbx run omp`; "What gets copied" has omp and agy rows only; MCP gateway "added to omp and agy". | Every agent: the launcher or `sbx exec` copies it; "What gets copied" links to or embeds the agents page table; store links; pruning; `--sync`. |
| `website/src/content/docs/docs/guides/projects.md:24, 62-70, 118` | Built-in agents get kits only in `sbxenv.yaml`. | Keep (true), add the reason and the `sbx-tools run` alternative. |
| `website/src/content/docs/docs/reference/templates.md:3, 16-24, 30` | "Which one to use" lists `claude` as the alternative. | Retitle "Templates (omp, agy)"; point to the agents page for every other agent. |
| `website/src/content/docs/docs/reference/cli.md:12, 41, 59-72, 87, 202, 243, 258` | `run` "omp, agy and claude also get your host config"; `stage` "for TEMPLATE (`omp`, ...)"; `shell-init` text. | Every agent; document `--sync` (check-docs requires it); `stage AGENT DIR` for any agent with a row. |
| `website/src/content/docs/docs/reference/sbxenv.md:71-75` | "For a built-in agent" kits only. | Keep, with the reason. |
| `cli/src/main.rs:1, 29-47, 63, 88, 164-165` | Crate doc "run the omp and agy Docker Sandboxes templates"; `run` help "omp, agy and claude get your host config"; `shell-init` help and comment. | Every agent; `--sync`; the `shell-init` text follows open question 1. |
| `cli/src/mcp.rs:448` | delegate description: "omp, agy and claude start with the user's host config for that agent; the others start as sbx ships them". | "Every agent starts with the user's host config for that agent". |
| `docs/config-sync.md` | Title line and "Claude Code: `sbx run claude`" section. | See Docs to update. |
| `docs/README.md:10` | "Bringing host omp, Claude and agy config into a sandbox". | "Bringing host agent config into a sandbox, for every agent". |
| `AGENTS.md` (config-sync bullet) | "stages config only for omp, agy and claude ... the other agents get the mise kit and the 1Password token, nothing mounted". | Describe the adapter table and the built-in copy path. |

Left as they are: `docs/plan.md` history rows (they record what was true
then), `docs/templates/omp.md`, `docs/templates/agy.md` (they are about
those templates).

### One supported-agents table

Yes, have one, and check it:

- **Where.** A new Starlight page, `reference/agents.md`, with one row per
  agent: name, where it comes from (sbx or an sbx-tools template), skills,
  subagents, MCP servers, rules, `--with-credentials`, sign-in line. The
  README gets a short version (names and a link), and the skill links to
  the page.
- **How it stays true.** `website/scripts/check-docs.mjs` already parses
  `cli/src/main.rs`, `run.rs` and `mcp.rs` with regexes. Add:
  - read the string array `BUILTIN_AGENTS` from `cli/src/init.rs` and
    `TEMPLATES` from `cli/src/stage.rs`;
  - fail when `reference/agents.md` has no row for one of them, or a row
    for a name in neither;
  - fail when the README's agents list misses one.

  It checks names only. The per-agent paths live in `agents.rs`; a Rust
  unit test renders the table's path columns from the adapter rows and
  compares them with the page (`cargo test` reads
  `website/src/content/docs/docs/reference/agents.md`), so the paths
  can't drift either without a second regex parser.
- `website.yml` already runs on changes to `cli/src/main.rs`, `run.rs` and
  `mcp.rs`; add `cli/src/init.rs`, `cli/src/stage.rs` and
  `cli/src/agents.rs` to its paths, and to the list in
  `docs/release-workflow.md` and `AGENTS.md`.

### Keeping `pnpm check` green

- `check-content.mjs` compares `commandText(row)` (`base` + `arg`) of each
  `commandIndex` row and each `delegation.commands` entry with
  `README.md`. Change a row's `base` or `arg` and the README console block
  in the same commit. Changing only a row's `what` text needs no README
  change.
- `check-docs.mjs` fails on any `sbx-tools` flag a page names that
  `run.rs` lacks, and when `reference/cli.md` misses one. Land `--sync` in
  `run.rs` and `reference/cli.md` together (step 8).
- Run `pnpm install && pnpm check` in `website/` of the worktree before
  every push.

## Steps

Each step lists what changes, what it needs first, and how to know it's
done. Steps 1 to 6 are code; 7 to 9 docs; 10 release. Step 0 blocks the
rows it names, not the whole plan.

- [x] 0. **Check the assumptions** in a throwaway sandbox per agent
     (`sbx create --name probe-<agent> <agent> <empty-dir>`, `sbx rm` after).
     For each built-in agent: does the image have `sh`, `find`, `cp`,
     `sed`, `mkdir`, `bash`, `jq`? Do sbx's store links land where Docker's
     agent-skills page says? Which MCP file does sbx write at start, and does
     a server added before attach survive the agent's start (as phase 9
     found for claude)? What does sbx name its gateway entry in each file?
     Does the agent load the skills, subagents, servers and rules side file
     from the paths in its row (`claude mcp list`, `/agents`; `codex mcp
     list`; each agent's own listing)? Which opencode version is in the
     image, and does it take `mcp.servers` or only `mcp.NAME`? Does
     `cursor-agent` read `~/.cursor/skills`? Record results as a phase
     result in
     `docs/plan.md` and mark each row field verified or dropped.
     *Done when* every row field is verified or removed. *Result:*
     phase 15.0 in `docs/plan.md`; the table above marks each field.
- [x] 1. **Adapter table.** Add `cli/src/agents.rs` with the rows; move
     `allow_list`, `agents_for` and `CREDENTIAL_FILES` into it; `stage.rs`
     and `run.rs` read rows. omp and agy rows reproduce today's lists
     exactly. *Done when* `cargo test` passes, including a test that every
     `BUILTIN_AGENTS` and `TEMPLATES` name has a row, and
     `tests/sbx-tools.test.sh` passes unchanged for omp and agy.
     *Result:* phase 15.1 in `docs/plan.md`.
- [x] 2. **Staging per row.** `fill` stages skills, subagents and (with `rules`)
     rules for every row; copy-once links (design 3); `--dry-run` prints
     totals. Needs 1. *Done when* `sbx-tools stage claude DIR` holds
     `.claude/skills/*/SKILL.md` and `.claude/agents/*.md` from a test home
     whose skills are relative links into `.agents/skills`, and no
     `settings.json`, `plugins/`, `*.db` or `.credentials.json`.
     *Result:* phase 15.2 in `docs/plan.md`. Rows for copilot and kiro have
     no `rules` yet: the table gives where their rules go in the sandbox,
     not which host file they come from. cursor stages only
     `.cursor/skills` (its `.agents/skills` read is from its code, not
     its docs; decision 2). `@FILE` imports in a rules file are not
     followed yet (design 6).
- [x] 3. **MCP model, filters and TOML.** Parsers per format, the filter rules,
     `.sbx-tools/mcp/<agent>.json` staging, `own_mcp_hosts` over every row.
     Add `toml_edit`. Needs 1. *Done when* unit tests cover: stdio `npx`
     kept, `/bin/sh` and `/opt/homebrew/...` dropped with a reason, a server
     running `sbx-tools` dropped, `mcp-gateway` dropped, headers and URL
     secrets dropped, TOML round trip keeps comments.
     *Result:* phase 15.3 in `docs/plan.md`. Differences from the design:
     claude's staged file moved from `.claude/mcp-servers.json` to
     `.sbx-tools/mcp/claude.json` (the jq merge reads it there), so a
     claude sandbox now also gets local `npx`/`uvx`/... servers, and
     `headers` that only name a variable are kept instead of always
     dropped. A local server whose program is in a path the same stage
     copies is kept, but until step 5 copies skills into built-in
     sandboxes that path doesn't exist there yet, and its host-home prefix
     still needs rewriting (step 5). Servers are written in name order
     (`serde_json`'s map), not the host file's order.
- [x] 4. **One sync script.** Make `shared/bin/sbx-config-sync` POSIX `sh` with
     the managed-file list, pruning and the no-write-through-links rule; run
     `scripts/sync-shared`; embed it in the CLI. Needs 0 (tools present).
     *Done when* `tests/sbx-config-sync.test.sh` covers pruning, a skill
     that is a symlink in the target (skipped), and path rewriting, and runs
     under `sh` (dash on Linux CI) as well as bash.
     *Result:* phase 15.4 in `docs/plan.md`. Chose POSIX `sh` over keeping
     bash: every image has both, but `sh` cost only dropping `local` and
     `pipefail`, lets the CLI run it as
     `sbx exec NAME sh -c` with no assumption about bash, and the suite now
     runs it under both. The CLI copy is `cli/src/sbx-config-sync.sh`,
     written by `scripts/sync-shared` (an `include_str!` of a path outside
     `cli/` would break `cargo publish`); the `include_str!` itself lands
     with its first caller in step 5. Exit 3 for "no staging folder" also
     made `sbx-launch` treat 3 as normal (it used to be exit 0).
- [x] 5. **Apply for built-in agents.** `run::sync_into`: `sbx exec` the script,
     then the host-side MCP merge (read, merge, write), for every built-in
     row; replace `CLAUDE_MCP_SYNC`; mount `/run/host-config` and
     `/run/host-auth` for every built-in agent with a row; exit 3 note.
     `--sync` and `SBX_TOOLS_SYNC` parsing. Needs 2, 3, 4. *Done when*
     `tests/sbx-tools.test.sh` (fake `sbx`) checks: `run codex` mounts the
     staging folder, calls `sbx exec` for the copy and the merge, and allows
     the staged hosts; `run codex --sync none` mounts it empty and makes no
     `exec` call; a fake sandbox without the mount gives the note; the merge
     keeps a fake sbx gateway entry and replaces last run's servers.
     *Result:* phase 15.5 in `docs/plan.md`. Deviations, following the
     code: the merge runs in Rust on the host (`host_mcp::merge`), reading
     and writing through two `sbx exec` calls, so the sandbox needs only
     `sh`, `head` and `mv` (no `jq`); the managed names move to
     `~/.sbx-tools/mcp-<agent>.json` (claude's old
     `~/.claude/.sbx-tools-mcp.json` is read once). `--sync none` makes no
     `exec` call, so a sbx agent's sandbox keeps what earlier runs copied
     (the templates prune it); the docs say so. The parsed shape now keeps
     the agent's own `type`/`transport` key, so an agent gets its own form
     back. opencode's `opencode service restart` is documented, not run
     (`opencode service` was not tested in step 0); cursor's approval is a
     log line plus docs. `shell-init` (decision 1) is generated from the
     table and landed here, with its tests.
- [x] 6. **Delegation.** Route every delegated agent through `run::prepare` and
     `run::sync_into`; drop `Create::Builtin`; update the delegate tool
     description and `INSTRUCTIONS`. Needs 5. *Done when*
     `tests/sbx-tools-mcp.test.sh` shows a delegated codex sandbox created
     with the staging mounts and synced, and the existing loop guard tests
     still pass.
     *Result:* phase 15.6 in `docs/plan.md`. Deviation: delegated sbx
     agents now also get the mise kit (they went through plain
     `sbx create` before), since `run::prepare` adds it for every agent;
     `--static-mcp none` stays. Reading a sandbox's agent column as an
     image reference still only accepts omp, agy and claude.
- [x] 7. **Supported agents page and checks.** Add `reference/agents.md`, the
     sidebar entry in `website/src/data/docs-nav.ts`, the `check-docs.mjs`
     name check, the Rust test that compares path columns, and the
     `website.yml` path list. Needs 1. *Done when* `pnpm check` fails after
     adding a fake name to `BUILTIN_AGENTS` in a scratch copy, and passes on
     the real tree.
     *Result:* phase 15.7 in `docs/plan.md`. The page has two tables (paths;
     how each sandbox is made), so check-docs checks every table whose first
     column is "Agent", and the README's list is a "Supported agents"
     section. The Rust test also checks the "comes from", `--skills off`
     and `--with-credentials` columns. It reads the page at run time, not
     with `include_str!`, so a packaged crate skips it.
- [x] 8. **Rewrite the docs** in the inventory above, in one commit with the
     code they describe. Needs 5 for behaviour claims. *Done when*
     `pnpm check` passes and `grep -rn "omp, agy and claude"` over the
     inventory files returns only the history rows in `docs/plan.md`.
     *Result:* phase 15.8 in `docs/plan.md`. The grep also finds this plan's
     own problem statement and inventory (they describe the old docs), and
     `cli/src/agents.rs`, whose test pins the `--with-credentials` refusal
     message (the names in `AGENTS` order); neither is user documentation.
- [x] 9. **Real sandboxes.** On the host: `sbx-tools run claude` in a new
     sandbox lists the host skills and subagents (`/agents`) and the stdio
     `npx` server in `claude mcp list`; remove a skill on the host, run
     again, it is gone; `sbx-tools run codex` lists the host's Codex skills
     and servers. Record the result as a phase result in `docs/plan.md`.
     *Done when* all three pass, or a failing agent's row is trimmed to what
     works and the page says so.
     *Result:* phase 15.9 in `docs/plan.md`. All three passed, and opencode
     too; no row was trimmed. claude's skills and subagents are now marked
     checked on the agents page.
- [x] 10. **Release.** Bump `cli/Cargo.toml` from 1.19.0 to **1.20.0** (new
      behaviour and a new flag: a minor bump, per
      `docs/release-workflow.md`). The `shared/` change releases the `omp`
      and `agy` images with their next minor version on merge; no budget
      change expected (a shell script). The mise kit is untouched. Release
      notes name the `sbx rm` once for sandboxes made by 1.18 and 1.19.
    Pushing, merging and so releasing wait for the owner; this step is
    done when the version is bumped and the notes are written.
    *Result:* phase 15.10 in `docs/plan.md`, with the release notes draft
    (CLI release notes come from `git log`, so the draft is for the PR
    body).

## Tests

- **Rust unit (`cargo test`).** Every agent has a row; omp and agy rows
  equal today's lists; MCP parsers per format; filters and their reasons;
  TOML merge keeps comments; merge keeps foreign entries and replaces only
  managed names; `--sync` parsing (`none`, unknown word refused, env
  default); copy-once links; the docs path-column test.
- **Shell (`tests/sbx-config-sync.test.sh`).** POSIX run; pruning only of
  managed files; symlink target skipped; home path rewrite; never fails the
  launch.
- **Shell (`tests/sbx-tools.test.sh`, fake `sbx`).** `stage claude` copies
  skills (through relative links) and subagents and no settings, plugins
  or credentials; `run codex` mounts, execs and allows; `--sync none`;
  exit 3 note; `--with-credentials` still refused for codex.
- **Shell (`tests/sbx-launch.test.sh`).** Templates still sync and prune.
- **Shell (`tests/sbx-tools-mcp.test.sh`).** Delegated built-in agents go
  through `run::prepare`; a server running `sbx-tools` is never staged.
- **Website (`pnpm check`).** Name check against `BUILTIN_AGENTS` and
  `TEMPLATES`; flags; content.
- **Manual (step 9).** claude and codex in real sandboxes.

## Docs to update

In the same change as the code (AGENTS.md rule):

- `docs/config-sync.md`: per-agent adapters, the built-in copy through
  `sbx exec`, MCP filters and the host-side merge, pruning, store links,
  `--sync`; replace "Claude Code: `sbx run claude`" with "Built-in agents".
- `docs/plan.md`: a decision row (D14: host config for every agent,
  options A, B, C) and a phase 15 with step results.
- `docs/README.md`: describe `config-sync.md` as "for every agent"; this
  plan's row (added now).
- `AGENTS.md`: the config-sync bullet ("stages config only for omp, agy
  and claude") and the `website.yml` paths.
- `README.md`, `cli/README.md`, `skills/sbx-tools/SKILL.md`,
  `website/src/data/site.ts`, the Starlight pages: the inventory above.
- `cli/src/main.rs` help text for `run`, `init` and `shell-init`.
- `cli/src/mcp.rs` delegate description and `INSTRUCTIONS`.
- `docs/references.md`: each agent's config docs (skills, subagents, MCP,
  rules pages) and Docker's agent-skills and MCP gateway pages, as the
  sources of the adapter rows.

## Risks

| Risk | Mitigation |
| --- | --- |
| sbx rewrites an agent's MCP file or skills folder when the agent starts, undoing the merge | Step 0: merged servers survive the agent's launch for every agent; devin's and kiro's files are rewritten at each container start, so the merge runs after the start on every `sbx-tools run`. The skills folder is a read-only store mount for claude, codex, cursor and opencode unless created with `--skills off`. |
| A running agent writes its MCP file while the CLI merges it (re-attach to a live session) | Same window as today's `CLAUDE_MCP_SYNC`. Write with a temp file and `mv`; only the `mcpServers` (or `mcp_servers`) key changes. Note it in the docs. |
| A skill or subagent file holds a literal key | Folders are copied as they are, as for omp today; the docs say so. `EXCLUDES` still keep `.env`, `*.pem`, `*credentials*` and the like out. |
| A sandbox edits subagent files in an agents repo under its workspace, and they reach other sandboxes | The host already loads the same files. Document it in config-sync.md; users who keep agent repos in a shared workspace can use `--sync skills,mcp`. |
| More MCP servers in delegated sandboxes give delegated agents more reach | Same servers the user gave that agent on the host; `sbx-tools` servers always dropped; `--static-mcp none` kept. |
| Host rules name host-only tools and confuse the agent | Rules are opt-in for built-in agents (`--sync rules`). |
| A new dependency (`toml_edit`) | Small, widely used; only for Codex's file. |
| Changing `sbx run codex` through `shell-init` surprises users | Behind open question 1. |
| An agent's config location changes upstream | Rows are verified per agent in step 0 and the docs page shows what is covered; the Rust test keeps docs and rows equal. |

## Decisions (were open questions)

Decided 2026-12-15 by taking each recommended answer, so the build could
go ahead. Each one can be reversed in a later release.

1. **`sbx run <any agent>` goes through sbx-tools** for every agent with
   an adapter row except `shell` (design 10). Plain sbx stays
   `command sbx run AGENT`.
2. **Like for like only.** Each agent gets its own host skills, subagents
   and MCP servers. `~/.agents/skills` counts as the agent's own for the
   agents whose docs say they read it.
3. **Rules are off by default** for built-in agents and turned on with
   `--sync rules`. omp and agy keep copying theirs.
4. **"`sbx rm` once"** for sandboxes made without the mount. No
   tar-over-`exec` fallback.
5. **`--with-credentials`** stays limited to omp, agy and claude.
6. **`sbxenv.yaml`** stays kits-only for built-in agents, and the docs
   say why.
7. **sbx-tools keeps staging skills itself.** Entries from sbx's skills
   store win by name.
8. **Stdio servers that need a host-only program** are logged with a
   pointer to `sbx mcp add`. There is no opt-in flag.
9. **sbx's skills store versus host skills** (found in step 0). For
   claude, codex, cursor and opencode, sbx mounts its store read-only over
   the agent's skills folder. When `skills` is in `--sync`, sbx-tools
   creates their sandboxes with `--skills off`, so host skills can be
   copied in. In those sandboxes the host skills replace sbx's store.
   With `--sync` without `skills`, sbx's store stays. The sync script
   skips a read-only folder with one log line.
