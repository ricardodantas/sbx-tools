# Build for the codex-acp template (templates/codex-acp/codex-acp.yaml):
# OpenAI's codex release binary, and the codex-acp adapter compiled here
# with `bun build --compile` from a pinned commit. One codex: the adapter
# runs the image's codex (CODEX_PATH), never the one its npm package names.
# See docs/templates/codex-acp.md and docs/image-size.md.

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
# The codex pin, from the descriptor args (codex_version and the two
# digests, as the release's codex-package_SHA256SUMS lists them). The
# package, not the bare binary: codex 0.178's TUI refuses to start without
# its complete local package (codex-package.json, codex-exec-server, rg).
ARG CODEX_VERSION
ARG CODEX_SHA256_AMD64
ARG CODEX_SHA256_ARM64
USER root
RUN set -eux; \
    case "$TARGETARCH" in \
      amd64) a=x86_64;  sum=$CODEX_SHA256_AMD64 ;; \
      arm64) a=aarch64; sum=$CODEX_SHA256_ARM64 ;; \
      *) echo "unsupported TARGETARCH: $TARGETARCH" >&2; exit 1 ;; \
    esac; \
    mkdir -p /out/libexec/sbx-tools/codex-package /out/bin; \
    curl -fsSL -o /tmp/codex.tgz "https://github.com/openai/codex/releases/download/rust-v${CODEX_VERSION}/codex-package-${a}-unknown-linux-musl.tar.gz"; \
    echo "${sum}  /tmp/codex.tgz" | sha256sum -c -; \
    tar -xzf /tmp/codex.tgz -C /out/libexec/sbx-tools/codex-package; \
    rm -f /tmp/codex.tgz; \
    test -x /out/libexec/sbx-tools/codex-package/bin/codex; \
    ln -s codex-package/bin/codex /out/libexec/sbx-tools/codex; \
    ln -s sbx-agent /out/bin/codex; \
    ln -s sbx-agent /out/bin/codex-acp

# The adapter source at the pinned commit (the tag is checked to point at it).
FROM base AS source
ARG ADAPTER_VERSION
ARG ADAPTER_COMMIT
USER root
RUN set -eux; \
    git init -q /src; \
    git -C /src fetch -q --depth 1 https://github.com/agentclientprotocol/codex-acp.git "refs/tags/v${ADAPTER_VERSION}"; \
    test "$(git -C /src rev-parse FETCH_HEAD^{commit})" = "${ADAPTER_COMMIT}"; \
    git -C /src checkout -q "${ADAPTER_COMMIT}"; \
    rm -rf /src/.git

# Compiled on the build machine for the target (bun cross-compiles), so an
# arm64 image needs no emulation. Only the runtime dependencies, from the
# upstream lockfile, without install scripts or optional packages (those
# are @openai/codex's platform binaries).
FROM --platform=$BUILDPLATFORM docker.io/oven/bun:1.4.5-slim@sha256:b780593f3e10918cbdaec3d5a08d52224b9198069a65eb47812085c2ec007643 AS adapter
ARG TARGETARCH
COPY --from=source /src /src
WORKDIR /src
RUN set -eux; \
    case "$TARGETARCH" in \
      amd64) t=bun-linux-x64-baseline ;; \
      arm64) t=bun-linux-arm64 ;; \
      *) echo "unsupported TARGETARCH: $TARGETARCH" >&2; exit 1 ;; \
    esac; \
    bun install --frozen-lockfile --production --ignore-scripts --omit=optional; \
    bun build src/index.ts --minify --compile --target="$t" --outfile /out/codex-acp; \
    rm -rf node_modules ~/.bun/install/cache

FROM base
ARG KIT_VERSION
ARG CODEX_VERSION
ARG ADAPTER_VERSION
LABEL dev.sbxtools.codex.version="${CODEX_VERSION}" \
      dev.sbxtools.codex-acp.version="${ADAPTER_VERSION}"
# codex first (larger, changes about as often), then the adapter. The
# adapter is a Bun single-file build: stripping it would break it. The
# binaries go in /usr/local/libexec/sbx-tools; /usr/local/bin/codex and
# codex-acp link to sbx-agent, which runs them through sbx-launch.
COPY --from=fetch /out/ /usr/local/
COPY --from=adapter --chmod=0755 /out/codex-acp /usr/local/libexec/sbx-tools/codex-acp
COPY --chmod=0755 bin/ /usr/local/bin/
# No --chmod here: buildkit applies it to the parent folders it creates too,
# which made /etc/sbx unreadable. Files keep their checked-in mode (0644).
COPY etc/ /etc/
# The adapter runs the image's codex, never a copy of its own.
ENV CODEX_PATH=/usr/local/libexec/sbx-tools/codex \
    CODEX_HOME=/home/agent/.codex
USER agent
WORKDIR /home/agent/workspace
ENTRYPOINT ["sbx-launch", "codex"]
