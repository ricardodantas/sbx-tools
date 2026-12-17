# Build for the claude-acp template (templates/claude-acp/claude-acp.yaml):
# the claude-agent-acp release archive, which holds the adapter and the
# Claude Code CLI it runs, on the shared base. One copy of claude: the
# adapter runs the `claude` beside it. See docs/templates/claude-acp.md and
# docs/image-size.md.

# --- begin shared/base.dockerfile ---
# Shared base for every template. scripts/sync-shared copies this file into
# each template Dockerfile; edit it here, never in the copies.
# The sbx@1 floor (bash, an `agent` user with uid 1000, git, CA certs) plus
# what the sbx runtime and our scripts use: sudo, curl, jq, procps, and
# libatomic1 for node (mise kit). Docs, man pages and locales are dropped.
ARG BASE_IMAGE=docker.io/library/debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0
FROM ${BASE_IMAGE} AS base
ARG DEBIAN_FRONTEND=noninteractive
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      bash ca-certificates curl git jq less libatomic1 procps sudo \
 && apt-get clean \
 && rm -rf /var/lib/apt/lists/* /var/cache/apt/* /var/log/apt /var/log/dpkg.log \
      /usr/share/doc/* /usr/share/man/* /usr/share/info/* /usr/share/lintian \
 && find /usr/share/locale -mindepth 1 -maxdepth 1 ! -name 'en*' -exec rm -rf {} + \
 && useradd --create-home --uid 1000 --shell /bin/bash agent \
 && echo 'agent ALL=(ALL) NOPASSWD:ALL' > /etc/sudoers.d/agent \
 && chmod 0440 /etc/sudoers.d/agent \
 && touch /etc/sandbox-persistent.sh \
 && chown agent:agent /etc/sandbox-persistent.sh \
 && printf '%s\n' '[ -f /etc/sandbox-persistent.sh ] && . /etc/sandbox-persistent.sh' >> /etc/bash.bashrc \
 && mkdir -p /home/agent/workspace /home/agent/.local/bin /home/agent/.local/share \
      /home/agent/.local/state /home/agent/.config \
 && chown -R agent:agent /home/agent
ENV BASH_ENV=/etc/sandbox-persistent.sh \
    PATH=/home/agent/.local/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
    LANG=C.UTF-8
# --- end shared ---

FROM base AS fetch
ARG TARGETARCH
# The adapter pin, from the descriptor args (adapter_version and the two
# digests), bumped together by the acp-watch workflow. Releases publish no
# checksum file; the digests come from GitHub's release API.
ARG ADAPTER_VERSION
ARG ADAPTER_SHA256_AMD64
ARG ADAPTER_SHA256_ARM64
USER root
RUN set -eux; \
    case "$TARGETARCH" in \
      amd64) a=x64;   sum=$ADAPTER_SHA256_AMD64 ;; \
      arm64) a=arm64; sum=$ADAPTER_SHA256_ARM64 ;; \
      *) echo "unsupported TARGETARCH: $TARGETARCH" >&2; exit 1 ;; \
    esac; \
    mkdir -p /out/libexec/sbx-tools /out/bin; \
    curl -fsSL -o /tmp/caa.tgz "https://github.com/agentclientprotocol/claude-agent-acp/releases/download/v${ADAPTER_VERSION}/claude-agent-acp-linux-${a}.tar.gz"; \
    echo "${sum}  /tmp/caa.tgz" | sha256sum -c -; \
    tar -xzf /tmp/caa.tgz -C /out/libexec/sbx-tools claude-agent-acp claude; \
    rm -f /tmp/caa.tgz; \
    chmod 0755 /out/libexec/sbx-tools/*; \
    ln -s sbx-agent /out/bin/claude; \
    ln -s sbx-agent /out/bin/claude-agent-acp

FROM base
ARG KIT_VERSION
ARG ADAPTER_VERSION
ARG AGENT_SDK_VERSION
LABEL dev.sbxtools.claude-agent-acp.version="${ADAPTER_VERSION}" \
      dev.sbxtools.claude-agent-sdk.version="${AGENT_SDK_VERSION}"
# Both are Bun single-file builds: stripping them would break them. They
# stay in one folder, so the adapter finds the real `claude` beside it;
# /usr/local/bin/claude and claude-agent-acp link to sbx-agent, which runs
# them through sbx-launch (`sbx exec SANDBOX claude-agent-acp`).
COPY --from=fetch /out/ /usr/local/
COPY --chmod=0755 bin/ /usr/local/bin/
# No --chmod here: buildkit applies it to the parent folders it creates too,
# which made /etc/sbx unreadable. Files keep their checked-in mode (0644).
COPY etc/ /etc/
# No auto-update (the version is the image's) and no traffic beyond the API.
ENV DISABLE_AUTOUPDATER=1 \
    CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1
USER agent
WORKDIR /home/agent/workspace
ENTRYPOINT ["sbx-launch", "claude"]
