# Sourced by bash through BASH_ENV (and /etc/bash.bashrc) to put mise on PATH.
# Installed by the sbx mise kit. Kept idempotent: it is sourced before every
# command an agent runs.
case ":${PATH}:" in
  *":/usr/local/share/mise/shims:"*) ;;
  *) PATH="${HOME}/.local/share/mise/shims:/usr/local/share/mise/shims:${PATH}"
     export PATH ;;
esac
