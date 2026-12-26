# AGENTS.md

sbx-tools: Docker Sandboxes (`sbx`) kits for AI agents (the `mise` and `rex`
mixins and the `omp`, `agy`, `claude-acp` and `codex-acp` workload templates,
published to GHCR) and the `sbx-tools` CLI. **Public repo**
`ricardodantas/sbx-tools`.

## Status and source of truth

Built: the `mise` and `rex` kits, the `omp`, `agy`, `claude-acp` and `codex-acp`
templates, the `sbx-tools` CLI
(`cli/`), CI and automatic releases. [docs/plan.md](docs/plan.md) holds the
decisions (D1 to D14) and each phase's result; the code wins over any doc.
Before changing something, read the design doc for the part you touch:

- a kit or template: [docs/kits/mise.md](docs/kits/mise.md),
  [docs/kits/rex.md](docs/kits/rex.md) (read its security section first; the
  user guide, `guides/rex-kit.md`, opens with the same facts),
  [docs/templates/omp.md](docs/templates/omp.md),
  [docs/templates/agy.md](docs/templates/agy.md),
  [docs/templates/claude-acp.md](docs/templates/claude-acp.md),
  [docs/templates/codex-acp.md](docs/templates/codex-acp.md)
- anything that moves host config or credentials into a sandbox (allowlist
  in `cli/src/agents.rs`, `stage.rs`, `host_mcp.rs`, `shared/bin/`):
  [docs/config-sync.md](docs/config-sync.md). `agents::AGENTS` has one row
  per agent `sbx-tools run` takes (`stage::TEMPLATES` plus
  `init::BUILTIN_AGENTS`): its skills, subagents, rules and MCP file. The
  templates copy the staged config in `sbx-launch`; for sbx's own agents
  `run::sync_into` runs the same `sbx-config-sync` with `sbx exec` and
  merges MCP servers on the host. A new agent needs a row, a row on the
  supported-agents page (`reference/agents.md`; a Rust test compares its
  paths with the rows) and a name in the README's "Supported agents"
- the CLI (`cli/`): `scripts/test` builds it and runs its Rust and shell
  tests; `tests/sbx-tools*.test.sh` run the built binary (`SBX_TOOLS`), with a
  fake `sbx` where they need one
- install and setup: `install.sh` only downloads, checks and calls
  `sbx-tools setup` (`cli/src/setup.rs`), which owns the shell rc,
  `kit.allowedSources`, MCP refresh (`cli/src/mcp_refresh.rs`: register
  `sbx-tools mcp` servers that run an old binary again) and skill
  (`npx skills add`) steps; Homebrew's caveats and mise's `--postinstall`
  point at the same command. Tests: `tests/install.test.sh`,
  `tests/sbx-tools-setup.test.sh`
- [skills/sbx-tools/SKILL.md](skills/sbx-tools/SKILL.md), the agent skill:
  update it in the same change as any CLI command, flag or MCP tool it names
- the MCP delegation server (`cli/src/mcp.rs`): plan D11, Phases 6, 10 and 11.
  sbx's MCP gateway drops a tool call after about 50 seconds, so every tool
  returns fast; long work runs in the background and the caller polls. Each
  agent it can delegate to is one row of `AGENTS` (headless command, where
  the task goes, sign-in line), checked in a sandbox of that agent; a new
  sbx agent needs a row or a refusal (a unit test compares the table with
  `init::BUILTIN_AGENTS`). A sandbox the user allowed with
  `--allow-sandbox` is only ever run in (`sbx exec`): never created,
  stopped or removed, and never written to the state file of sandboxes the
  server made
- the terminal relay (`cli/src/chat.rs`: `sbx-tools run` owns the
  pseudo-terminal of `sbx run`, so another agent's question can be typed
  into an open chat) and the ask records (`cli/src/asks.rs`,
  `answer_delegation`): [docs/delegation-plan.md](docs/delegation-plan.md),
  Phases 5 and 6. The relay types only printable text, only while the
  user and the agent are quiet; its socket stays on the host, never in a
  folder `sbx-tools run` mounts. `tests/sbx-tools-chat.test.sh` runs it
  with pipes (`SBX_TOOLS_CHAT_TEST=1`)
- macOS VMs (`cli/src/macos/`, `macos/provision.sh` and
  `macos/agents.mise.toml`, copied into the CLI by `scripts/sync-shared`):
  [docs/macos-vm-plan.md](docs/macos-vm-plan.md). Tart, not sbx: only VMs
  in the state file (`~/.cache/sbx-tools/macos/vms.json`) are ever
  stopped or removed. Probes and real checks name their VMs `sbx-probe-*`
  and delete them afterwards. `tests/sbx-tools-macos.test.sh` runs the CLI
  against a fake `tart`
- API keys and secrets for agents: sbx custom secrets
  (`sbx secret set-custom`), which keep each key on the host and give the
  sandbox a placeholder: [docs/secrets.md](docs/secrets.md), plan D13 and
  phase 16. sbx-tools passes no secrets of its own: never add
  `OP_SERVICE_ACCOUNT_TOKEN` (or any token) to `sbx create`, and don't
  bring `op` or the 1Password hosts back into the kits. `--no-op-token` is
  kept only as an ignored flag that prints a note
- any Dockerfile or base image change: [docs/image-size.md](docs/image-size.md)
- CI, tags, versions, releases: [docs/release-workflow.md](docs/release-workflow.md)
- the website (`website/`, Astro and Tailwind, deployed to https://sbxtools.dev
  by `website.yml`): [docs/website-plan.md](docs/website-plan.md). Copy and
  commands live in `website/src/data/site.ts`; `pnpm check` in `website/`
  compares them with `README.md`, `install.sh`, `sbxenv.yaml` and
  `cli/src/mcp.rs`, so change both in one PR
- the user docs at https://sbxtools.dev/docs/ (Starlight, Markdown pages in
  `website/src/content/docs/docs/`, sidebar in `website/src/data/docs-nav.ts`,
  theme from the sbx-tools design system in `website/src/styles/docs-tokens.css`
  and `docs.css`): plan D-W18 to D-W28. `scripts/check-docs.mjs` fails when a
  page names an `sbx-tools` command or flag that `cli/src/main.rs` or
  `run.rs` lacks, or an MCP tool `mcp.rs` lacks, or when the
  CLI and MCP reference pages miss one, or when the agents page or the
  README's agent list disagrees with `BUILTIN_AGENTS` and `TEMPLATES`.
  Update the pages in the same change as the CLI

`shared/` is the source for `templates/*/bin/` and the generated blocks in
the template files; edit it, then run `scripts/sync-shared`.

When behaviour changes, update the matching doc in the same change. Record
new findings in the plan as phase results, and keep image budgets in step
with `scripts/image-size`.

Words: a **template** is a workload kit (one per sandbox, owns the
entrypoint); a **kit** is a mixin kit (added with `--kit`). Neither is
`sbx template save`.

## Work in a git worktree

Several agents work in this repo at the same time, so the main checkout
stays on `main` with a clean tree. Do every task in its own worktree, next
to the main checkout:

```console
$ git worktree add ../sbx-wt-<topic> -b <branch> main
$ cd ../sbx-wt-<topic>
```

- Never switch the main checkout's branch or leave changes in it. Another
  agent may be working there.
- Each worktree installs its own dependencies (`pnpm install` in
  `website/`, `cargo` builds in `cli/`). `node_modules/`, `dist/` and
  `target/` are never shared.
- The stash stack is shared by every worktree. Set work aside with a WIP
  commit, not a bare `git stash`.
- Once the branch is merged, clean up what the task made: remove the
  worktree (`git worktree remove`) and delete the branch, local and remote;
  `sbx rm` each throwaway sandbox it created, with its staging folder in
  `~/.cache/sbx-tools/<name>`; delete its scratch and `/tmp` files (logs,
  separate `CARGO_TARGET_DIR`s, throwaway `MISE_DATA_DIR`s). Done when
  `git worktree list` shows only the main checkout. Leave sandboxes and
  files the task didn't create.

## Kit authoring gotchas

Check details against the v3 spec and the sbx docs listed in
[docs/references.md](docs/references.md); both are experimental and change
between `sbx` releases.

- The descriptor's first line, `# syntax=docker/sandbox-kit:3`, selects the
  build frontend. Keep it first. Descriptor and Dockerfile stems match
  (`omp.yaml` + `omp.dockerfile`).
- Build args use the **descriptor arg name** (`version`, `base_image`), not
  the Dockerfile `buildArg` name. A wrong name is silently ignored.
- A workload does not inherit a base kit's network policy. Declare every host.
  Shared host lists live in `shared/policy/`.
- `lifecycle@1` `startup` hooks run alongside the live agent session. Work the
  agent needs before it starts (config sync) goes in the entrypoint launcher
  (`sbx-launch`), not a startup hook.
- A mixin is a file overlay: Dockerfile `ENV` in it never reaches the sandbox.
  Ship a file sourced through `BASH_ENV` instead.
- Existing sandboxes keep the kit config they were created with. Test a change
  in a new sandbox (new `--name`, or `sbx rm` first).
- `sbx kit validate ./<kit-dir>` before every PR that touches a kit.

## Image size

Size is a hard requirement. Every Dockerfile follows the rules in
[docs/image-size.md](docs/image-size.md): mixin final stages `FROM scratch`,
all templates on one base pinned by digest, agents as single downloaded and
checksummed binaries, nothing baked that most sessions don't use. A PR that
grows an image past its budget raises the budget in the same PR and gives the
reason.

## Public-repo guardrails

- Keep committed files free of personal data: host home paths, usernames,
  emails, tokens, account IDs, private hostnames. Host-specific values come
  from the environment at run time (`$HOME`; the staged `.sbx-meta` carries
  the host home path into the sandbox).
- Config sync copies an allowlist. Secrets and agent state (token files, OAuth
  caches, SQLite databases, sessions, history) stay on the host unless the
  user passes `--with-credentials`. Add new paths to the allowlist; the
  exclusions in [docs/config-sync.md](docs/config-sync.md#what-gets-copied)
  stay excluded.
- Never write back to host config from inside a sandbox.

## Releases

Releases are automatic; see [docs/release-workflow.md](docs/release-workflow.md).
Leave tags, GHCR pushes, the tap and crates.io to the workflows.

- `release.yml`: a push to `main` that changes `kits/` or `templates/`
  releases each changed image with the next minor version
  (`<image>-v<version>`). Merging a template change ships it, so the change
  must pass CI first.
- `cli-release.yml`: a push to `main` that changes `cli/` tests it and
  releases the `cli/Cargo.toml` version when its `cli-v<version>` tag is new.
  Bump that version in the change you want shipped. CLI releases are
  GitHub's "Latest" (`--latest`) and image releases never are: mise
  resolves `latest` through that marker
- `ci.yml`: every pull request; a `changes` job picks the checks and the
  image builds to run, and `ci-ok` always reports (the required check).
- `acp-watch.yml` (`scripts/acp-watch`): one PR per new upstream release
  of claude-agent-acp, Codex and codex-acp, merged by auto-merge once
  `ci-ok` passes, which releases the image. Bump those pins through it, not
  by hand, unless it is paused (`ACP_WATCH_PAUSED=1`).
- `website.yml`: builds the site on pull requests and pushes that change
  `website/` or a file its checks read (`README.md`, `install.sh`,
  `sbxenv.yaml`, `cli/src/main.rs`, `run.rs`, `mcp.rs`, `init.rs`,
  `stage.rs`, `agents.rs`, `macos/mod.rs`), and
  deploys it to GitHub Pages from `main`. It releases nothing else.
