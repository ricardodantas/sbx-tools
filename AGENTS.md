# AGENTS.md

Docker Sandboxes (`sbx`) kits for AI agents: a `mise` mixin and two workload
templates, `omp` and `agy`, published to GHCR. **Public repo.**

## Status and source of truth

The repo is in the planning stage. [docs/plan.md](docs/plan.md) is the source
of truth for scope, layout, open decisions (D1 to D8) and phases. Before
building anything, read the plan and the design doc for the part you touch:

- a kit or template: [docs/kits/mise.md](docs/kits/mise.md),
  [docs/templates/omp.md](docs/templates/omp.md),
  [docs/templates/agy.md](docs/templates/agy.md)
- anything that moves host config or credentials into a sandbox:
  [docs/config-sync.md](docs/config-sync.md)
- any Dockerfile or base image change: [docs/image-size.md](docs/image-size.md)
- CI, tags, versions, releases: [docs/release-workflow.md](docs/release-workflow.md)

When work lands, update the plan in the same change: mark the phase done,
record phase 0 findings, replace size budgets with measured ones. A doc that
describes something not built yet says so.

Words: a **template** is a workload kit (one per sandbox, owns the
entrypoint); a **kit** is a mixin kit (added with `--kit`). Neither is
`sbx template save`.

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
both templates on one base pinned by digest, agents as single downloaded and
checksummed binaries, nothing baked that most sessions don't use. A PR that
grows an image past its budget raises the budget in the same PR and gives the
reason.

## Public-repo guardrails

- Keep committed files free of personal data: host home paths, usernames,
  emails, tokens, account IDs, private hostnames. Host-specific values come
  from the environment at run time (`$HOME`, `SBX_HOST_HOME`).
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
  Bump that version in the change you want shipped.
- `ci.yml`: pull requests that change `kits/`, `templates/` or `shared/`.
