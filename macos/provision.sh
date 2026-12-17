#!/bin/bash
# provision: set up the sbx-tools base VM for macOS (`sbx run macos`). The
# CLI embeds this file and runs it once in a fresh clone of the pinned
# image, as the `admin` user through `tart exec`, then stops the VM; every
# VM sbx-tools makes is a copy of the result. See docs/macos-vm-plan.md
# (MV7) and the "macOS VMs" guide.
#
# Input, set by the CLI in front of this script:
#   SBX_MISE_URL, SBX_MISE_SHA256   the mise release binary and its checksum
#   SBX_AGENTS_TOML                 macos/agents.mise.toml
#   SBX_CA_PEM                      the host proxy's CA certificate (may be
#                                   empty: no proxy CA)
#   SBX_PROVISION_ID                what the CLI records for this base VM
#
# What it does: installs mise; writes the agent list and the zsh setup;
# trusts the proxy CA in the System keychain; turns Remote Login (SSH) off;
# gives `admin` a new random password, kept only in this VM
# (~/.sbx-tools/admin-password, mode 600) so tools here can unlock the login
# keychain. No agent, no key, no host config goes in.
set -euo pipefail

# The CLI sends this script on stdin (`bash -s`): the body is one function,
# read whole before it runs, with stdin closed, so no command in it can
# swallow the lines after it.
main() {
  log() { printf 'sbx-tools provision: %s\n' "$*" >&2; }

  : "${SBX_MISE_URL:?}" "${SBX_MISE_SHA256:?}" "${SBX_AGENTS_TOML:?}" "${SBX_PROVISION_ID:?}"
  SBX_CA_PEM="${SBX_CA_PEM:-}"

  state="$HOME/.sbx-tools"
  mkdir -p "$HOME/.local/bin" "$HOME/.config/mise/conf.d" "$state"
  chmod 700 "$state"

  log "installing mise"
  tmp="$HOME/.local/bin/.mise.download"
  curl -fsSL --retry 3 -o "$tmp" "$SBX_MISE_URL"
  if [ "$(shasum -a 256 "$tmp" | awk '{print $1}')" != "$SBX_MISE_SHA256" ]; then
    rm -f "$tmp"
    log "mise download does not match its checksum"
    exit 1
  fi
  chmod 755 "$tmp"
  mv -f "$tmp" "$HOME/.local/bin/mise"

  # The image ships Homebrew's mise too: one mise only, or the older one
  # rewrites the shims to point at itself (P13).
  if [ -x /opt/homebrew/bin/brew ] && /opt/homebrew/bin/brew list --formula mise >/dev/null 2>&1; then
    log "removing Homebrew's mise"
    HOMEBREW_NO_AUTO_UPDATE=1 /opt/homebrew/bin/brew uninstall --ignore-dependencies --formula mise >/dev/null
  fi

  printf '%s\n' "$SBX_AGENTS_TOML" > "$HOME/.config/mise/conf.d/sbx-agents.toml"

  # PATH and the per-VM environment for every zsh (also `tart exec VM zsh -c`),
  # mise's activation for interactive shells. The image's ~/.zprofile puts
  # Homebrew (with its own claude and codex) first in login shells, so the
  # PATH line goes at its end too. Each block sits between markers so a new
  # provisioning version replaces it.
  put_block() {
    local file="$1" body="$2" start='# >>> sbx-tools >>>' end='# <<< sbx-tools <<<'
    touch "$file"
    awk -v s="$start" -v e="$end" '$0 == s {skip = 1} !skip {print} $0 == e {skip = 0}' "$file" > "$file.sbx-tmp"
    printf '%s\n%s\n%s\n' "$start" "$body" "$end" >> "$file.sbx-tmp"
    mv -f "$file.sbx-tmp" "$file"
  }
  # shellcheck disable=SC2016 # expanded by zsh in the VM, not here
  put_block "$HOME/.zshenv" 'export PATH="$HOME/.local/bin:$HOME/.local/share/mise/shims:$PATH"
  [ -r "$HOME/.sbx-tools/env.zsh" ] && . "$HOME/.sbx-tools/env.zsh"'
  # shellcheck disable=SC2016
  put_block "$HOME/.zprofile" 'export PATH="$HOME/.local/bin:$HOME/.local/share/mise/shims:$PATH"'
  # shellcheck disable=SC2016
  put_block "$HOME/.zshrc" 'eval "$("$HOME/.local/bin/mise" activate zsh)"'

  # xcodebuild -allowProvisioningUpdates signs in with the VM's App Store
  # Connect placeholder key when no key flags are given; the proxy swaps
  # its tokens for the real key's (Phase 5). Otherwise the real one runs
  # untouched.
  cat > "$HOME/.local/bin/xcodebuild" <<'WRAP'
#!/bin/sh
# sbx-tools: adds this VM's App Store Connect key flags to
# `xcodebuild -allowProvisioningUpdates` when none are given.
real=/usr/bin/xcodebuild
case " $* " in *" -allowProvisioningUpdates "*) ;; *) exec "$real" "$@" ;; esac
case " $* " in *" -authenticationKeyPath "*) exec "$real" "$@" ;; esac
if [ -z "${ASC_PRIVATE_KEY_PATH:-}" ] || [ -z "${ASC_KEY_ID:-}" ]; then exec "$real" "$@"; fi
if [ -n "${ASC_ISSUER_ID:-}" ]; then
  exec "$real" "$@" -authenticationKeyPath "$ASC_PRIVATE_KEY_PATH" -authenticationKeyID "$ASC_KEY_ID" -authenticationKeyIssuerID "$ASC_ISSUER_ID"
fi
exec "$real" "$@" -authenticationKeyPath "$ASC_PRIVATE_KEY_PATH" -authenticationKeyID "$ASC_KEY_ID"
WRAP
  chmod 755 "$HOME/.local/bin/xcodebuild"

  log "creating the agent shims"
  "$HOME/.local/bin/mise" reshim

  if [ -n "$SBX_CA_PEM" ]; then
    log "trusting the sbx-tools proxy CA"
    printf '%s\n' "$SBX_CA_PEM" > "$state/proxy-ca.pem"
    sudo security add-trusted-cert -d -r trustRoot -k /Library/Keychains/System.keychain "$state/proxy-ca.pem"
  fi

  log "turning Remote Login (SSH) off"
  sudo launchctl bootout system/com.openssh.sshd 2>/dev/null || true
  sudo launchctl disable system/com.openssh.sshd

  log "giving admin a new random password"
  old_pw="$(cat "$state/admin-password" 2>/dev/null || echo admin)"
  new_pw="$(head -c 24 /dev/urandom | base64 | tr -dc 'A-Za-z0-9')"
  dscl . -passwd "/Users/$USER" "$old_pw" "$new_pw"
  security set-keychain-password -o "$old_pw" -p "$new_pw" "$HOME/Library/Keychains/login.keychain-db" 2>/dev/null \
    || log "could not change the login keychain password"
  # Auto-login starts the session the Tart guest agent's user half runs in.
  sudo sysadminctl -autologin set -userName "$USER" -password "$new_pw" 2>/dev/null \
    || log "could not keep auto-login"
  (umask 077 && printf '%s\n' "$new_pw" > "$state/admin-password")

  printf '%s\n' "$SBX_PROVISION_ID" > "$state/provision-id"
  # `tart stop` can lose writes still in the guest's cache.
  sync
  log "done"
}
main "$@" </dev/null
