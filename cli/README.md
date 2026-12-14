# sbx-tools

Run AI coding agents in [Docker Sandboxes](https://docs.docker.com/ai/sandboxes/)
with the config you already have. `sbx run omp` starts the agent in an isolated
microVM and brings in your MCP servers, skills and settings, without your secrets.

## Quick start

```console
# 1. Install
cargo install sbx-tools          # or: cargo binstall sbx-tools
                                 # or: brew install ricardodantas/tap/sbx-tools

# 2. Add this to your shell rc (~/.zshrc or ~/.bashrc), then open a new shell
eval "$(sbx-tools shell-init)"

# 3. From any project folder
sbx run omp
```

The first run creates the sandbox. Later runs re-attach to it.

You also need the [`sbx` CLI](https://docs.docker.com/ai/sandboxes/), and to
allow the kit images once:

```console
sbx settings set kit.allowedSources '["docker.io/","dhi.io/","ghcr.io/ricardodantas/sbx-tools/"]'
```

Everything else is in the repo: <https://github.com/ricardodantas/sbx-tools>.
It covers `sbx-tools init` (a per-project `sbxenv.yaml`), the `agy` template and
`sbx-tools mcp` (one sandboxed agent hands a task to another).
