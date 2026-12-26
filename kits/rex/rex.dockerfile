# Build for the sbx rex kit (kits/rex/rex.yaml).
#
# Only the scripts, Rex's device policy and a licence text. Rex itself is
# commercial, so it is never in the image: scripts/rex-install downloads the
# pinned release when a sandbox is created. See docs/kits/rex.md.
#
# The overlay's folders replace the workload's own, so /etc and /usr must stay
# 0755 (a folder without its x bit breaks DNS and user lookup for the agent).
# BuildKit gives the parent folders it creates the --chmod of the file, hence
# `X`: execute for folders and scripts only.
FROM scratch
# From the descriptor's args. The pins only label the image here; rex.yaml
# hands them to rex-install.
ARG KIT_VERSION
ARG REX_VERSION
ARG REX_COMMIT
LABEL dev.sbxtools.rex.version="${REX_VERSION}" \
      dev.sbxtools.rex.commit="${REX_COMMIT}"
COPY --chmod=u=rwX,go=rX scripts/rex-install /usr/local/bin/rex-install
COPY --chmod=u=rwX,go=rX scripts/zz-sbx-rex.sh /etc/profile.d/zz-sbx-rex.sh
COPY --chmod=u=rwX,go=rX device-policy.jsonc /etc/rex/device-policy.jsonc
COPY --chmod=u=rwX,go=rX LICENSE.rex-sandbox-kit /usr/local/share/doc/sbx-rex/LICENSE.rex-sandbox-kit
