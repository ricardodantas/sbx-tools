# References

The sources these docs rely on, checked on 2026-12-14. Docker Sandboxes and
its kit spec are still experimental (a final spec is planned for Q4 2026), so
check the page again before relying on a detail.

## Docker Sandboxes (`sbx`)

- Overview: <https://docs.docker.com/ai/sandboxes/>
- Running sandboxes, extra workspaces (`PATH[:TARGET][:ro]`):
  <https://docs.docker.com/ai/sandboxes/usage/>
- Why user-level agent config is not imported (FAQ):
  <https://docs.docker.com/ai/sandboxes/faq/>
- Kits overview and the v3 requirement (sbx v0.45 or later):
  <https://docs.docker.com/ai/sandboxes/customize/>
- Using kits: `--kit`, `--mount`, `kit.allowedSources`, tags and digests:
  <https://docs.docker.com/ai/sandboxes/customize/use-kits/>
- Credentials (`credential@1`, `sbx secret set`):
  <https://docs.docker.com/ai/sandboxes/configuration/credentials/>
- Environment files (`sbxenv.yaml`, `mounts:`):
  <https://docs.docker.com/ai/sandboxes/configuration/environment-files/>
- Settings (`kit.allowedSources`, `kit.allowLocalKits`):
  <https://docs.docker.com/ai/sandboxes/configuration/settings/>
- Shared skills (`sbx skills`, the store mounted over an agent's skills
  folder): <https://docs.docker.com/ai/sandboxes/workflows/agent-skills/>
- Agents sbx ships: <https://docs.docker.com/ai/sandboxes/agents/>
- MCP gateway (`sbx mcp add`, which agents load it):
  <https://docs.docker.com/ai/sandboxes/mcp-gateway/>
- CLI reference: `sbx run` <https://docs.docker.com/reference/cli/sbx/run/>,
  `sbx kit` <https://docs.docker.com/reference/cli/sbx/kit/>,
  `sbx template` <https://docs.docker.com/reference/cli/sbx/template/>

## Kit spec (v3)

- Repo and README: <https://github.com/docker/sandbox-kit-spec>
- Spec: `docs/spec/SPEC-v3.md` in that repo
- Capabilities used here, under `docs/spec/capabilities/com.docker.sandbox/`:
  `sbx@1`, `lifecycle@1`, `host-mount@1`, `network-policy@1`,
  `credential@1`, `agent-context@2`
- Examples this plan copies from, under `examples/`:
  - `claude/` (workload: credential, lifecycle seeds, network policy)
  - `claude-mixin/` (a `FROM scratch` overlay)
  - `dev-tools/` (a binaries-only mixin)
  - `shared-cache/` (a `host-mount@1` cache)
  - `shell/` (the smallest workload)

## Agent config locations

Where each agent keeps skills, subagents, MCP servers and rules on the host
(`cli/src/agents.rs`, and the
[supported agents page](../website/src/content/docs/docs/reference/agents.md)).
Checked on 2026-12-15; step 0 of
[agent-agnostic-plan.md](agent-agnostic-plan.md) records what was seen in
sbx 0.56 sandboxes.

- Claude Code: skills <https://code.claude.com/docs/en/skills>, subagents
  <https://code.claude.com/docs/en/sub-agents>, MCP
  <https://code.claude.com/docs/en/mcp>
- Codex: skills <https://developers.openai.com/codex/skills>, MCP
  <https://developers.openai.com/codex/mcp>, `AGENTS.md`
  <https://developers.openai.com/codex/guides/agents-md>
- GitHub Copilot CLI:
  <https://docs.github.com/en/copilot/how-tos/copilot-cli/use-copilot-cli/overview>
- Cursor CLI: MCP <https://cursor.com/docs/cli/mcp>
- Devin CLI: <https://docs.devin.ai/cli>, subagents
  <https://docs.devin.ai/cli/subagents>
- Docker Agent (`docker-agent`): <https://github.com/docker/docker-agent>
- Factory Droid: MCP <https://docs.factory.ai/cli/configuration/mcp>,
  custom droids <https://docs.factory.ai/cli/configuration/custom-droids>
- Kiro CLI: MCP <https://kiro.dev/docs/cli/mcp/>
- opencode: skills <https://opencode.ai/docs/skills/>, agents
  <https://opencode.ai/docs/agents/>, MCP
  <https://opencode.ai/docs/mcp-servers/>

## Agent Client Protocol (delegation)

- The protocol (JSON-RPC over stdio, `initialize`, sessions, prompts,
  `session/update`, permission requests): <https://agentclientprotocol.com>
- The agent registry (each agent's ACP command):
  <https://agentclientprotocol.com/get-started/registry>
- claude-agent-acp (the `claude-acp` template's adapter; release
  archives, no checksum file): <https://github.com/agentclientprotocol/claude-agent-acp>
- codex-acp (built from source in the `codex-acp` template):
  <https://github.com/agentclientprotocol/codex-acp>
- Codex CLI releases (`codex-package-<arch>-unknown-linux-musl.tar.gz`,
  `codex-package_SHA256SUMS`): <https://github.com/openai/codex/releases>
- The Rust SDK (`agent-client-protocol`), the alternative to the
  hand-written client in `cli/src/acp.rs`:
  <https://crates.io/crates/agent-client-protocol>

## Tools

- mise system installs for Docker images (`mise install --system`):
  <https://mise.jdx.dev/mise-cookbook/docker.html>,
  <https://mise.jdx.dev/dev-tools/system-installs.html>
- Oh My Pi releases (`omp-linux-<arch>`, `SHA256SUMS.txt`):
  <https://github.com/can1357/oh-my-pi/releases>
- Rex docs: <https://www.superlogical.com/rex/docs>; stable releases with
  their commits and digests:
  <https://blob.superlogical.com/api/releases/rex/stable>
- The kit the `rex` kit is adapted from (MIT):
  <https://github.com/dirien/rex-sandbox-kit>
- `docker/metadata-action` (`type=semver` with `value`):
  <https://github.com/docker/metadata-action>
- `docker/build-push-action`: <https://github.com/docker/build-push-action>

## Local facts

Checked on the author's Mac on 2026-12-14: `sbx` v0.56.0 is installed. The
config layouts in [config-sync.md](config-sync.md) come from listing (not
reading) `~/.omp/agent`, `~/.claude` and `~/.gemini`.
