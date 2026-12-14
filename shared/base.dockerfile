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
