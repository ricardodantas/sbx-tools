# Build for the sbx mise kit (kits/mise/mise.yaml).
#
# The build stage installs the baked toolchain with `mise install --system`
# into /usr/local/share/mise, at the same path it is used from, so nothing
# that embeds its install path breaks. The final stage is FROM scratch: the
# kit adds only mise, the baked tools, three config files and two scripts.
# See docs/kits/mise.md and docs/image-size.md.

ARG BASE_IMAGE=docker.io/library/debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0
ARG MISE_IMAGE=docker.io/jdxcode/mise:2026.12.7@sha256:c3f74f2603aebb39f07537398680b099767730ee9cac702948c47a11aeaeeaa0

FROM ${MISE_IMAGE} AS mise

# Same base as the templates, so the baked binaries link against the glibc
# they run on.
FROM ${BASE_IMAGE} AS build
ARG DEBIAN_FRONTEND=noninteractive
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl xz-utils libatomic1 \
 && rm -rf /var/lib/apt/lists/*
COPY --from=mise /usr/local/bin/mise /usr/local/bin/mise
COPY mise.toml /etc/mise/config.toml
COPY extras.mise.toml project.mise.toml /etc/mise/
# A GitHub token avoids API rate limits when resolving downloads; optional.
RUN --mount=type=secret,id=github_token,required=false \
    set -eux; \
    if [ -s /run/secrets/github_token ]; then GITHUB_TOKEN="$(cat /run/secrets/github_token)"; export GITHUB_TOKEN; fi; \
    export MISE_YES=1; \
    mise install --system; \
    mise reshim --system; \
    cd /usr/local/share/mise/installs; \
    rm -rf ./*/*/share/doc ./*/*/share/man ./*/*/share/info; \
    rm -rf ./python/*/lib/python3*/test ./python/*/lib/python3*/idlelib \
           ./python/*/lib/python3*/tkinter ./python/*/lib/python3*/turtledemo; \
    find . -name '__pycache__' -type d -prune -exec rm -rf {} +; \
    rm -rf ./go/*/test ./go/*/api ./go/*/doc ./go/*/misc; \
    rm -rf /root/.cache /root/.local/state /tmp/*; \
    mise ls --system 2>/dev/null || true
# node needs libatomic.so.1. Our templates ship it; for other workloads the
# install hook copies this one into /usr/local/lib when the system lacks it.
RUN mkdir -p /usr/local/lib/sbx-mise && cp -L /usr/lib/*/libatomic.so.1 /usr/local/lib/sbx-mise/
COPY --chmod=0755 scripts/mise-project-setup /usr/local/bin/mise-project-setup
COPY --chmod=0644 scripts/sbx-mise.sh /etc/profile.d/sbx-mise.sh

FROM scratch
# Set from the descriptor's `version` arg; recorded so `mise.yaml` can expand it.
ARG KIT_VERSION
COPY --from=build /usr/local/bin/mise /usr/local/bin/mise-project-setup /usr/local/bin/
COPY --from=build /usr/local/share/mise /usr/local/share/mise
COPY --from=build /usr/local/lib/sbx-mise /usr/local/lib/sbx-mise
COPY --from=build /etc/mise /etc/mise
COPY --from=build /etc/profile.d/sbx-mise.sh /etc/profile.d/sbx-mise.sh
