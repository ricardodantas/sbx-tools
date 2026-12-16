---
title: Supported agents
description: Every agent sbx-tools runs, and where it finds your skills, subagents, MCP servers and rules for each.
---

`sbx-tools run AGENT`, and `sbx run AGENT` after
[setup](/docs/install/#what-setup-does), takes any agent sbx ships and the
four templates this project adds. Every agent but `shell` starts with your
own host config for that agent: its skills, subagents and MCP servers by
default, its rules file with `--sync rules`. An agent gets its own config,
never another agent's: Codex gets what is in `~/.codex` and
`~/.agents/skills`, not what Claude Code has.

Every agent also gets the [mise kit](/docs/guides/mise-kit/). API keys
reach any agent as [sbx custom secrets](/docs/guides/secrets/).
[Config sync](/docs/guides/config-sync/) explains how the copy works and
what never leaves the host.

## Where each agent's config comes from

Paths are in your home folder on the host, and the same in the sandbox.
`~/.agents/skills` is a skills folder many agents share; a skill that is
also a link from the agent's own folder is copied once, so it isn't
listed twice.

| Agent | Comes from | Skills | Subagents | MCP servers | Rules (`--sync rules`) |
| --- | --- | --- | --- | --- | --- |
| `claude` | sbx | `~/.claude/skills` | `~/.claude/agents` | `~/.claude.json`, `mcpServers` (JSON) | `~/.claude/CLAUDE.md`, as the side file `~/.claude/rules/sbx-tools-host.md` (not checked) |
| `codex` | sbx | `~/.agents/skills`, `~/.codex/skills` | `~/.codex/agents` | `~/.codex/config.toml`, `mcp_servers` (TOML) | `~/.codex/AGENTS.md`, as a marked block in sbx's own `~/.codex/AGENTS.md` (not checked) |
| `copilot` | sbx | `~/.copilot/skills`, `~/.agents/skills` | `~/.copilot/agents` (not checked) | `~/.copilot/mcp-config.json`, `mcpServers` (JSON) | none yet |
| `cursor` | sbx | `~/.cursor/skills` (not checked) | none: cursor-agent reads no subagents | `~/.cursor/mcp.json`, `mcpServers` (JSON) | none: cursor-agent has no user-level rules file |
| `devin` | sbx | `~/.agents/skills`, `~/.config/devin/skills` (not checked) | `~/.config/devin/agents` (not checked) | `~/.config/devin/mcp_config.json`, `mcpServers` (JSON; not checked) | `~/.config/devin/AGENTS.md` (not checked) |
| `docker-agent` | sbx | `~/.agents/skills` | none: subagents live in agent YAML files | none: MCP servers are toolsets in agent YAML files | none |
| `droid` | sbx | `~/.factory/skills`, `~/.agents/skills` (not checked) | `~/.factory/droids` (not checked) | `~/.factory/mcp.json`, `mcpServers` (JSON) | `~/.factory/AGENTS.md` (not checked) |
| `kiro` | sbx | `~/.kiro/skills`, `~/.agents/skills` (not checked) | `~/.kiro/agents` (not checked) | `~/.kiro/settings/mcp.json`, `mcpServers` (JSON; not checked) | none yet |
| `opencode` | sbx | `~/.config/opencode/skills`, `~/.claude/skills`, `~/.agents/skills` | `~/.config/opencode/agents` | `~/.config/opencode/opencode.json`, `mcp` (JSON) | `~/.config/opencode/AGENTS.md`, as a marked block in sbx's own `~/.config/opencode/AGENTS.md` (not checked) |
| `shell` | sbx | none: a plain shell has no agent config | none | none | none |
| `omp` | sbx-tools template | `~/.omp/agent/skills`, `~/.agents/skills` | `~/.omp/agent/agents` | `~/.omp/agent/mcp.json`, `mcpServers` (JSON) | always copied, with the rest of its config |
| `agy` | sbx-tools template | `~/.gemini/skills`, `~/.gemini/config/skills`, `~/.agents/skills` | `~/.gemini/config/agents` | `~/.gemini/config/mcp_config.json`, `mcpServers` (JSON); `~/.gemini/antigravity/mcp_config.json`, `mcpServers` (JSON) | always copied, with the rest of its config |
| `claude-acp` | sbx-tools image: Claude Code with its ACP adapter, copied in as for `claude` | `~/.claude/skills` | `~/.claude/agents` | `~/.claude.json`, `mcpServers` (JSON) | `~/.claude/CLAUDE.md`, as the side file `~/.claude/rules/sbx-tools-host.md` (not checked) |
| `codex-acp` | sbx-tools image: Codex with its ACP adapter, copied in as for `codex` | `~/.agents/skills`, `~/.codex/skills` | `~/.codex/agents` | `~/.codex/config.toml`, `mcp_servers` (TOML) | `~/.codex/AGENTS.md`, as a marked block in `~/.codex/AGENTS.md` (not checked) |

How far each path was checked:

- **No mark:** checked in a throwaway sandbox of that agent on sbx
  v0.56.0. A file at the path survived the sandbox's start and the agent's
  launch, and the agent's own command listed it (`codex mcp list`,
  `copilot skill list`, `opencode debug agents` and the like). claude's
  skills and subagents were checked with a real `sbx-tools run claude`:
  the agents and skills lists claude prints when it starts
  (`claude -p --output-format stream-json --verbose`) name the host's.
- **not checked:** the path comes from the agent's docs or source. A file
  there survived the sandbox's start, but the agent could not list it
  without a sign-in (cursor, devin, droid, kiro) or without being sent a
  prompt (claude's rules, copilot's subagents).
- **none yet** (copilot, kiro rules): the agent loads a rules folder in the
  sandbox, but it isn't settled which host file goes there, so nothing is
  copied.
- **omp and agy** are this project's templates. Their launcher has copied
  these folders since the first release; `~/.agents/skills` is new in
  1.20.
- **claude-acp and codex-acp** are this project's images of Claude Code
  and Codex with their [ACP](https://agentclientprotocol.com) adapters,
  which delegation drives. They read the same paths as sbx's `claude` and
  `codex`, and `sbx-tools run` copies the config in the same way; checked
  with a real `sbx-tools run claude-acp` and `codex-acp` (1.23).

The omp template also gets agy's config, since it ships both agents. omp
and agy copy more than this table shows (models, hooks, commands,
settings): [Config sync](/docs/guides/config-sync/#what-gets-copied) lists
every file.

## How each sandbox is made

| Agent | sbx's skills store | `--with-credentials` | Notes |
| --- | --- | --- | --- |
| `claude` | Made with `--skills off` when skills sync | Yes: your MCP servers with their headers | |
| `codex` | Made with `--skills off` when skills sync | No | sbx writes `~/.codex/config.toml`; the merge keeps its comments and its entries |
| `copilot` | Linked into its skills folder; a store skill wins over yours of the same name | No | |
| `cursor` | Made with `--skills off` when skills sync | No | cursor-agent loads a new MCP server only once you approve it: run `cursor-agent mcp enable NAME` in the sandbox, or start it with `--approve-mcps` |
| `devin` | Linked into its skills folder; a store skill wins over yours of the same name | No | sbx rewrites its MCP file each time the sandbox starts; `sbx-tools run` adds your servers back after the start, a later plain `sbx run` doesn't |
| `docker-agent` | None | No | |
| `droid` | Linked into its skills folder; a store skill wins over yours of the same name | No | |
| `kiro` | None | No | sbx rewrites its MCP file each time the sandbox starts, as for devin |
| `opencode` | Made with `--skills off` when skills sync | No | opencode's background service caches its config: after a run that changed your servers, `sbx exec NAME opencode service restart`. Right after the service starts, `opencode mcp list` can say "No MCP servers configured" for a few seconds while it connects them |
| `shell` | Not changed | No | `sbx run shell` stays plain sbx; `sbx-tools run shell` adds the mise kit and the token |
| `omp` | Not used | Yes: omp's and agy's sign-ins | |
| `agy` | Not used | Yes: agy's sign-ins | |
| `claude-acp` | Made with `--skills off` when skills sync | Yes: your MCP servers with their headers | Signs in through sbx's `anthropic` binding, as sbx's claude does |
| `codex-acp` | Made with `--skills off` when skills sync | No | Signs in through sbx's `openai` binding; sbx asks once to approve it for this image |

**sbx's skills store** (`sbx skills import`) is one set of skills for every
sandbox. For claude, codex, cursor and opencode, sbx mounts it read-only
over the agent's skills folder, so nothing else can be copied there. When
`skills` is in `--sync` (the default), sbx-tools makes their sandboxes with
`--skills off`, and your host skills take the store's place. Pass your own
`--skills` to keep the store; your skills for that folder are then left out
with a log line. A sandbox made before sbx-tools 1.20 keeps the read-only
mount: `sbx rm` it once to get your skills in.

**`--with-credentials`** works for claude, claude-acp, omp and agy. For every other
agent it is refused: sign in inside the sandbox, or store a key in `sbx`
([sign-in per agent](/docs/guides/delegation/#agents-that-do-the-task)).

## Delegation

Every sandbox `sbx-tools run` makes, for every agent but `shell`, gets its
own [delegation server](/docs/guides/delegation/#how-its-set-up). Which
agents were tested asking for a task through it (sbx-tools 1.22, sbx
v0.56.0):

- **claude:** end to end. A new `sbx-tools run claude` listed `delegate`;
  asked in its chat to "ask omp to list the files", and headless
  (`claude -p`) to ask copilot, it got the files of its own project folder
  back.
- **omp:** end to end, in a sandbox made with `--no-delegate` that got the
  server on re-attach. Headless (`omp -p`), it asked claude and got its
  project folder's files back.
- **agy, codex, copilot, devin, kiro and opencode** load sbx's MCP gateway,
  so they should get the tools; not tested as the asking agent yet.
- **cursor, docker-agent and droid** get no gateway entry from sbx: they
  can't ask.

How each agent runs a delegated task (sbx-tools 1.24,
[how it works](/docs/guides/delegation/#how-a-delegated-agent-runs)), and
whether its chat takes questions from other agents (1.25,
[Follow it in a chat](/docs/guides/delegation/#follow-it-in-a-chat)), and
its live path with `--live` (1.26,
[Live paths](/docs/guides/delegation/#live-paths-with---live)):

| `agent` | ACP command | Runs over | Checked end to end | Chat | Live path (`--live`) |
| --- | --- | --- | --- | --- | --- |
| `omp` | `sbx-launch omp acp` | ACP | Answered, and answered a follow-up in the same session | Yes: a typed question arrives as one message, and omp answered with `answer_delegation` 5 times out of 5 | None: typed |
| `agy` | `sbx-launch agy acp` | ACP | Answered, and answered a follow-up | Yes, as omp; agy asks before it calls an MCP tool even in auto mode, so pick "always allow" for `answer_delegation` | None: typed |
| `claude` | `claude-agent-acp`, in a `claude-acp` sandbox | ACP | Answered, and answered a follow-up | Yes: asked copilot's chat and got its answer; answered copilot's question in its own chat | `claude --resume` into the background session the chat attaches to: answered, in sbx's image and in `claude-acp` |
| `codex` | `codex-acp`, in a `codex-acp` sandbox | ACP | Session opened and the prompt reached ChatGPT; the test account's usage limit answered | Yes: a typed question arrives as one message; answering not checked (usage limit) | `codex queue` on the open thread: the question showed in the chat, in sbx's image and in `codex-acp`; answering not checked (usage limit) |
| `copilot` | `copilot --acp --stdio` | ACP | Answered, and answered a follow-up | Yes: answered claude's questions in its chat and asked claude's chat; a question waited while the user typed, and arrived after they cleared the prompt | None: typed |
| `cursor` | `cursor-agent acp` | headless | ACP answers `initialize`; not signed in | No: starts as before | None |
| `devin` | `devin acp` | headless | Not signed in: prints a sign-in prompt instead of ACP | No: starts as before | None |
| `docker-agent` | `docker-agent serve acp` | headless | ACP session opens; no model provider key | No: starts as before | None |
| `droid` | `droid exec --output-format acp` | headless | ACP answers `initialize`; not signed in | No: starts as before | None |
| `kiro` | `kiro-cli acp --trust-all-tools` | headless | ACP answers `initialize`; not signed in | No: starts as before | None |
| `opencode` | `opencode acp` | headless | ACP session opens; no model provider key | Only with `--live` | `opencode run --session` on the newest session: the question showed in the chat; no model provider key to answer |

## A sandbox made without sbx-tools

`sbx-tools run` mounts your staged config into the sandbox when it creates
it. A sandbox made by plain `sbx run AGENT`, or by sbx-tools 1.18 and 1.19
for any agent but claude, omp and agy, has no such mount, and a mount
can't be added later. sbx-tools says so in one line; remove the sandbox
once and start it again:

```console
$ sbx rm codex-myproject
$ sbx run codex
```

## sbxenv.yaml

An [`sbxenv.yaml`](/docs/reference/sbxenv/) for omp or agy copies your
config before each start. For sbx's own agents it only adds the kits: your
config has to be copied after the sandbox starts and before the agent
attaches, and `sbx env run` has no host step at that point. Use
`sbx run AGENT` for those agents when you want your config.
