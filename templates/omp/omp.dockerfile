# Build for the omp template (templates/omp/omp.yaml): Oh My Pi as the
# agent, with the Antigravity CLI beside it. No Claude Code: omp calls
# Anthropic's API itself and runs its own subagents.
# Every agent is one downloaded, checksummed binary on the shared base, in
# its own layer. See docs/templates/omp.md and docs/image-size.md.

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
# Pinned agent releases. Bump the version and both checksums together.
ARG OMP_VERSION=19.6.1
ARG OMP_SHA256_AMD64=ce184ced5af38482d20be7ae5dabe8080ef175e30c1befe7cd6667887bd255a3
ARG OMP_SHA256_ARM64=c0c5c4c24bbfb9134e600f4514e52ed91bd5e86d2f45cb225aeac5272dc544a7
ARG AGY_VERSION=1.5.30
ARG AGY_SHA256_AMD64=716f4af3c71492cb6b42a71bce39cce7f861c301f6919ba5348c295adb036060
ARG AGY_SHA256_ARM64=7e03cd5ba796e4ee2c961e3085a1fe6561e7bb554e5f27f4c7535171c33ed192
USER root
RUN set -eux; \
    case "$TARGETARCH" in \
      amd64) a=x64;   omp_sum=$OMP_SHA256_AMD64; agy_sum=$AGY_SHA256_AMD64 ;; \
      arm64) a=arm64; omp_sum=$OMP_SHA256_ARM64; agy_sum=$AGY_SHA256_ARM64 ;; \
      *) echo "unsupported TARGETARCH: $TARGETARCH" >&2; exit 1 ;; \
    esac; \
    for t in omp agy; do mkdir -p "/out/$t/libexec/sbx-tools" "/out/$t/bin"; done; \
    curl -fsSL -o /out/omp/libexec/sbx-tools/omp "https://github.com/can1357/oh-my-pi/releases/download/v${OMP_VERSION}/omp-linux-${a}"; \
    echo "${omp_sum}  /out/omp/libexec/sbx-tools/omp" | sha256sum -c -; \
    curl -fsSL -o /tmp/agy.tgz "https://github.com/google-antigravity/antigravity-cli/releases/download/${AGY_VERSION}/agy_cli_linux_${a}.tar.gz"; \
    echo "${agy_sum}  /tmp/agy.tgz" | sha256sum -c -; \
    tar -xzf /tmp/agy.tgz -C /tmp antigravity; \
    mv /tmp/antigravity /out/agy/libexec/sbx-tools/agy; \
    rm -f /tmp/agy.tgz; \
    chmod 0755 /out/*/libexec/sbx-tools/*; \
    ln -s sbx-agent /out/omp/bin/omp; \
    ln -s sbx-agent /out/agy/bin/agy

FROM base
ARG KIT_VERSION
# One layer per agent, least often changed first. These are single-file
# builds (omp is Bun): stripping them would break them. The binaries go in
# /usr/local/libexec/sbx-tools; /usr/local/bin/omp and agy link to
# sbx-agent, which runs them through sbx-launch (`sbx exec SANDBOX omp`).
COPY --from=fetch /out/agy/ /usr/local/
COPY --from=fetch /out/omp/ /usr/local/
COPY --chmod=0755 bin/ /usr/local/bin/
# No --chmod here: buildkit applies it to the parent folders it creates too,
# which made /etc/sbx unreadable. Files keep their checked-in mode (0644).
COPY etc/ /etc/
USER agent
WORKDIR /home/agent/workspace
ENTRYPOINT ["sbx-launch", "omp"]
