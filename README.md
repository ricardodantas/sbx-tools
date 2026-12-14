# sbx kits

Small, ready-to-run [Docker Sandboxes](https://docs.docker.com/ai/sandboxes/)
(`sbx`) kits for running AI coding agents in an isolated microVM, with the
agent config you already set up on your machine.

> **Status: planning.** Nothing is built or published yet. This repo holds the
> [plan](docs/plan.md) and the tool list for the mise kit. The commands below
> show the intended use once the first release is out.

## What's planned

| Name | Type | What it does |
| --- | --- | --- |
| [`mise`](docs/kits/mise.md) | kit (mixin) | Adds [mise](https://mise.jdx.dev) and a small baked toolchain to any sandbox. Writes a `.mise.toml` into projects that have none, and installs what the project asks for. Extra tools are cached once per machine, not baked into the image. |
| [`omp`](docs/templates/omp.md) | template (workload) | Runs [Oh My Pi](https://github.com/can1357/oh-my-pi) as the agent, with `claude` and `agy` installed so omp can start them. Your host omp, Claude and agy config (MCP servers, skills, agents, settings) is brought in, so nothing needs setting up again. |
| [`agy`](docs/templates/agy.md) | template (workload) | Runs the Google Antigravity CLI as the agent, with your host agy config brought in the same way. |

In `sbx`, a *template* here is a **workload kit** (it decides which agent
starts) and a *kit* is a **mixin** (an overlay you add with `--kit`). The
[plan](docs/plan.md#words-used-in-these-docs) explains the difference from
`sbx template`.

Design goals:

- **Small images.** Overlays built `FROM scratch`, single-binary agents, one
  shared base, size budgets enforced in CI. See [image size](docs/image-size.md).
- **Your config, safely.** Host config is staged, filtered and mounted
  read-only. Tokens stay on the host unless you opt in. See
  [config sync](docs/config-sync.md).
- **Composable.** The `mise` kit works with these templates and with Docker's
  built-in agents.

## Planned usage

Requires the `sbx` CLI, v0.45 or later (the kits use the v3 kit format), on
macOS with Apple silicon or Linux with KVM.

`sbx` only installs remote kits from Docker Hub by default, so allow this
registry once. The setting replaces the whole list, so keep `docker.io/`:

```console
$ sbx settings set kit.allowedSources '["docker.io/","ghcr.io/ricardodantas/"]'
```

Then, from a project folder:

```console
# Docker's built-in Claude, plus the mise toolchain
$ sbx run claude --kit ghcr.io/ricardodantas/sbx-mise:1

# omp with your host config, through the wrapper script
$ bin/sbx-omp --kit ghcr.io/ricardodantas/sbx-mise:1

# agy, the same way
$ bin/sbx-agy
```

Running a template straight with `sbx run ghcr.io/ricardodantas/sbx-omp:1`
also works, but without your host config: the wrapper is what stages it and
adds the read-only mount.

## Repo layout

Today:

```text
docs/              the plan and its design docs (start at docs/plan.md)
kits/mise/mise.toml  tool list for the mise kit
AGENTS.md          notes for coding agents working on this repo
```

The full target layout (`kits/`, `templates/`, `shared/`, `bin/`, the
workflows) is in the [plan](docs/plan.md#repo-layout-target).

## Docs

- [Plan](docs/plan.md): goals, decisions to confirm, phases
- [Image size](docs/image-size.md): size rules and budgets
- [Config sync](docs/config-sync.md): how host agent config reaches the sandbox
- [mise kit](docs/kits/mise.md), [omp template](docs/templates/omp.md),
  [agy template](docs/templates/agy.md)
- [Release workflow](docs/release-workflow.md): manual publish to GHCR and
  GitHub releases
- [References](docs/references.md): the sbx docs and spec these rely on

## Releases

Each image is versioned on its own and released by hand through a GitHub
Actions workflow: pick the image, enter the version. It publishes
`ghcr.io/ricardodantas/sbx-<image>:<version>` and creates a GitHub release
tagged `<image>-v<version>`. Details in the
[release workflow](docs/release-workflow.md).

## License

[Apache-2.0](LICENSE). The images also contain third-party software (Debian, mise and its tools, omp, agy) under their own licenses.
