# Template: `omp`

A workload kit that runs [Oh My Pi](https://github.com/can1357/oh-my-pi)
(`omp`) as the sandbox agent. `claude` and `agy` are installed beside it, so
omp can start them as sub-agents. Your host config for all three comes in
through [config sync](../config-sync.md).

```console
$ sbx-omp                                   # wrapper: stage config, then run
$ sbx-omp --kit ghcr.io/ricardodantas/sbx-mise:1
$ sbx run ghcr.io/ricardodantas/sbx-omp:1   # no wrapper: works, but no host config
```

## Files

```text
templates/omp/
  omp.yaml          descriptor: kind workload
  omp.dockerfile    base + one overlay stage with the three binaries
shared/
  sbx-config-sync   copied into the image at build time
  sbx-launch        entrypoint: sync config, then exec the agent
```

The kit build context is the kit folder, so `shared/` has to reach it some
other way. Phase 2 tries buildx named contexts (`--build-context
shared=./shared`) first. If the kit frontend doesn't pass them through, the
workflow copies `shared/` into the kit folder before building, and
`.gitignore` keeps the copy out of git.

## Image

```dockerfile
# templates/omp/omp.dockerfile (sketch)
FROM <base>@sha256:... AS fetch
ARG TARGETARCH OMP_VERSION CLAUDE_VERSION AGY_VERSION
RUN set -eux; \
    case "$TARGETARCH" in amd64) a=x64 ;; arm64) a=arm64 ;; esac; \
    mkdir -p /out/usr/local/bin; \
    # omp: GitHub release asset omp-linux-<arch>, checked against SHA256SUMS.txt
    url="https://github.com/can1357/oh-my-pi/releases/download/v${OMP_VERSION}"; \
    cd /tmp; \
    curl -fsSLO "$url/omp-linux-${a}" -O "$url/SHA256SUMS.txt"; \
    grep " omp-linux-${a}\$" SHA256SUMS.txt | sha256sum -c -; \
    install -m0755 "omp-linux-${a}" /out/usr/local/bin/omp; \
    # claude: the native binary, the same way Docker's claude kit fetches it
    curl -fsSLo /out/usr/local/bin/claude \
      "https://downloads.claude.ai/claude-code-releases/${CLAUDE_VERSION}/linux-${a}/claude"; \
    chmod 0755 /out/usr/local/bin/claude; \
    # agy: release binary for linux-<arch> (source and checksum confirmed in phase 2)
    ...; \
    rm -rf /tmp/*
COPY --chmod=0755 shared/sbx-config-sync shared/sbx-launch /out/usr/local/bin/

FROM <base>@sha256:...
COPY --from=fetch /out /
USER agent
WORKDIR /home/agent/workspace
ENV BASH_ENV=/etc/profile.d/sbx.sh
ENTRYPOINT ["sbx-launch", "omp"]
```

Size notes, on top of [image-size.md](../image-size.md):

- One extra layer over the shared base, holding three binaries and two
  scripts.
- No Node runtime. Docker's claude kit adds Node and the Agent SDK only for
  the `agent-sessions` session list. Leave that out at first; add it only if
  the desktop app's session list is wanted.
- The download stage is thrown away, so `curl` and the checksum files never
  reach the final image.

## Descriptor (sketch)

```yaml
# syntax=docker/sandbox-kit:3
schemaVersion: "3"
kind: workload
displayName: Oh My Pi
description: omp agent with claude and agy, using your host config
sourceUrl: https://github.com/ricardodantas/sbx
version: "${{ kit.args.version }}"
provides:
  - "omp@${{ kit.args.ompVersion }}"
  - "claude@${{ kit.args.claudeVersion }}"
  - "agy@${{ kit.args.agyVersion }}"

args:
  version:       { default: "1.0.0" }
  ompVersion:    { default: "19.6.1", pattern: '^[0-9]+\.[0-9]+\.[0-9]+$', buildArg: OMP_VERSION }
  claudeVersion: { default: "<pinned>", pattern: '^[0-9]+\.[0-9]+\.[0-9]+$', buildArg: CLAUDE_VERSION }
  agyVersion:    { default: "<pinned>", buildArg: AGY_VERSION }

capabilities:
  - type: com.docker.sandbox/sbx@1
  - type: com.docker.sandbox/network-policy@1      # see "Network" below
  - type: com.docker.sandbox/credential@1          # anthropic: copied from Docker's claude kit
  - type: com.docker.sandbox/credential@1          # one optional entry per omp API-key provider
  - type: com.docker.sandbox/host-mount@1
    config: { path: /home/agent/.sbx-auth, mode: "0700" }
  - type: com.docker.sandbox/lifecycle@1
    config:
      install: []      # seed ~/.claude.json and ~/.claude/settings.json, as Docker's claude kit does
      interactive: []  # omp's TUI needs no extra args
  - type: com.docker.sandbox/agent-context@2
    optional: true     # AGENTS.md note: what is installed, how to start claude and agy
```

`provides` names `claude`. That makes sbx refuse to compose this template with
Docker's `claude-mixin`, which would put a second `claude` on `PATH`. That
refusal is what we want.

## Claude inside omp

Docker's claude kit does three things in its `lifecycle@1` `install` hooks
that `claude` needs to start without prompts. The omp template copies them:

1. Write `~/.claude.json` with onboarding done, bypass mode accepted, and the
   workspace trusted.
2. Write `~/.claude/settings.json` with `permissions.defaultMode:
   bypassPermissions`, plus `apiKeyHelper` when the `anthropic` credential is
   bound, so the proxy-managed key or OAuth token is used.
3. Register the sbx MCP gateway when `MCP_GATEWAY_URL` is set.

`sbx-config-sync` then merges the host's Claude settings and MCP servers on
top, following the rules in [config-sync.md](../config-sync.md).

## Network

The policy is the union of:

- **Claude**, copied from Docker's kit: `api.anthropic.com`,
  `platform.claude.com`, `downloads.claude.ai`, `claude.com`,
  `mcp-proxy.anthropic.com`, `bridge.claudeusercontent.com`.
- **agy**: `accounts.google.com`, `oauth2.googleapis.com`,
  `www.googleapis.com`, `cloudcode-pa.googleapis.com`,
  `aiplatform.googleapis.com`, `antigravity.google.com`.
- **omp providers**: `api.openai.com`, `auth.openai.com`, `openrouter.ai`,
  `generativelanguage.googleapis.com`, `api.deepseek.com`, `api.z.ai`,
  `api.githubcopilot.com`, `gateway.ai.cloudflare.com`, `omp.sh`.

These lists come from `sandbox-dev`'s kit (agy's hosts were read from its
binary). They live in `shared/policy/` so both templates use the same lists.
Anything else, such as a remote MCP server, is allowed per sandbox by the
wrapper, or by hand with `sbx policy allow network "<host>:443"`. A per-sandbox
rule can narrow an organization's policy but never widen it.

## Done when

- `sbx-omp` in a project opens omp with the host's MCP servers, skills, models
  and settings, and prints a sync report.
- From omp, a Claude sub-agent and an agy sub-agent both answer a prompt.
- No host token file exists in the sandbox unless `--with-credentials` was
  passed.
- After `sbx rm` and a new `sbx-omp`, omp, agy and Claude are still logged in
  (auth folder).
- The image is under its budget.
