#!/bin/sh
# Login snippet of the sbx rex kit, sourced from /etc/profile.d. In a Rex
# terminal it restores the sandbox's environment, goes to the project, and
# starts the sandbox's agent in the first pane of a tab. Every other shell is
# left alone.
#
# POSIX sh: Rex runs the agent user's login shell, which is dash in Docker's
# claude and codex and bash in our templates. Named zz- to run after the
# other snippets, which set PATH. Sourced, so it uses `return`, and it must
# not leave variables of its own behind.
#
# Adapted from zz-rex-sandbox-kit.sh in
# https://github.com/dirien/rex-sandbox-kit, Copyright (c) 2026 Engin Diri,
# MIT (LICENSE.rex-sandbox-kit).
#
# SBX_REX_ENVIRON replaces /proc/1/environ in tests.
case $- in *i*) ;; *) return 0 ;; esac
[ -n "${REX_BLOCK:-}" ] || return 0

# Rex passes on few variables. Take the others from PID 1, which has what sbx
# set (workspace, credential placeholders, CA files, MCP gateway), without
# replacing any that is set here. Each NAME=VALUE becomes
#   [ -n "${NAME+x}" ] || export NAME='VALUE'
# with every ' in VALUE escaped, so nothing in a value is ever run. A value
# with a newline (\001 after tr) is skipped, and so is a name that is not a
# plain identifier.
if [ -r "${SBX_REX_ENVIRON:-/proc/1/environ}" ]; then
  eval "$(LC_ALL=C tr '\n\000' '\001\n' < "${SBX_REX_ENVIRON:-/proc/1/environ}" |
    LC_ALL=C sed -n "/$(printf '\001')/d
      s/'/'\\\\''/g
      s/^\([A-Za-z_][A-Za-z0-9_]*\)=\(.*\)\$/[ -n \"\${\1+x}\" ] || export \1='\2'/p")"
fi

# New sessions start in $HOME.
if [ "$PWD" = "$HOME" ]; then
  case "${WORKSPACE_DIR:-}" in /*) cd "$WORKSPACE_DIR" 2>/dev/null || : ;; esac
fi

# Once per terminal: the mark is inherited, so a login shell inside this one,
# or one left behind by a program Rex resumed, starts nothing.
[ -z "${SBX_REX_STARTED:-}" ] || return 0
export SBX_REX_STARTED=1
# Not when the shell was started to run a command. dash has `s` in $- when it
# reads a terminal; bash adds `s` only after its profile, but has `c` for -c.
case $- in *c*) return 0 ;; *s*) ;; *) [ -n "${BASH_VERSION:-}" ] || return 0 ;; esac
[ "${SBX_REX_AUTOSTART:-true}" = true ] || return 0
case "${SBX_AGENT:-}" in claude|codex|omp|agy) ;; *) return 0 ;; esac

# The first pane of a tab (a "window" to the CLI) is the oldest: block IDs
# sort by age. Rex can start the shell just before it places the pane, so ask
# again until it has.
_sbx_rex_first='' _sbx_rex_try=0
while [ -z "$_sbx_rex_first" ] && [ "$_sbx_rex_try" -lt 20 ]; do
  [ "$_sbx_rex_try" = 0 ] || sleep 0.1
  _sbx_rex_try=$((_sbx_rex_try + 1))
  _sbx_rex_first="$("$HOME/.local/bin/rex" --autostart=false --timeout 1s \
      block ls -s "$REX_BLOCK" --json 2>/dev/null |
    jq -r --arg me "$REX_BLOCK" '.blocks
      | (.[] | select(.block_id == $me and .placement == "placed") | .window_id // empty) as $tab
      | map(select(.window_id == $tab) | .block_id) | min' 2>/dev/null)"
done
if [ "$_sbx_rex_first" != "$REX_BLOCK" ]; then
  [ -n "$_sbx_rex_first" ] ||
    echo "sbx rex kit: Rex did not say which pane this is, so $SBX_AGENT was not started" >&2
  unset _sbx_rex_first _sbx_rex_try
  return 0
fi
unset _sbx_rex_first _sbx_rex_try

# What each workload's entrypoint runs. omp and agy go through sbx-launch,
# which brings their config and sign-ins; by name, a mise shim could come
# first on PATH. Not `exec`: quitting the agent leaves this shell.
case "$SBX_AGENT" in
  claude)  claude --dangerously-skip-permissions ;;
  codex)   codex --dangerously-bypass-approvals-and-sandbox ;;
  omp|agy) sbx-launch "$SBX_AGENT" ;;
esac
