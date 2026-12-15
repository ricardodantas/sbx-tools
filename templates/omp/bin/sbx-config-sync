#!/bin/sh
# sbx-config-sync: copy the host agent config that `sbx-tools stage` put in
# /run/host-config into this sandbox's home. Two callers, one script:
#   - the omp and agy templates run it from sbx-launch on every launch;
#   - `sbx-tools run` runs it in sbx's own agents' sandboxes with
#     `sbx exec NAME sh -c SCRIPT` before it attaches (the CLI embeds a copy).
# POSIX sh, so it runs under dash as well as bash.
#
# Input: the staging folder, mounted read-only (default /run/host-config).
# Its layout mirrors $HOME, holding only what the CLI's allowlist let out of
# the host, plus .sbx-meta (host_home=<host $HOME>) and .gitignore. The host
# home path in copied text files becomes this sandbox's $HOME.
#
#   - .sbx-tools/ in the staging folder is the CLI's (MCP servers it merges
#     itself) and is never copied, except .sbx-tools/rules/PATH: that file
#     goes into ~/PATH between the two marker lines below, replacing the
#     block from the last run (the rest of ~/PATH is sbx's and stays).
#   - Files it copied are listed in ~/.sbx-tools/managed. On the next run,
#     listed files that are no longer staged are removed, and so are the
#     folders that leaves empty. Files it didn't copy are never removed.
#   - It never writes through a link: sbx links its skills store in
#     read-only, and the store's copy wins (one line per link).
#   - A read-only folder (sbx's store mounted over a skills folder) is
#     skipped with one line.
#
# Exit status: 0 done (problems are logged, never fatal), 3 no staging
# folder, 1 ~/.sbx-tools unusable. Overrides for tests: SBX_HOST_CONFIG, HOME.
set -u

src="${SBX_HOST_CONFIG:-/run/host-config}"
dst="${HOME:?}"
state="$dst/.sbx-tools"
start_mark='<!-- sbx-tools:host-rules start -->'
end_mark='<!-- sbx-tools:host-rules end -->'

log() { printf 'sbx-config-sync: %s\n' "$*" >&2; }

[ -d "$src" ] || exit 3

host_home=""
if [ -f "$src/.sbx-meta" ]; then
  host_home="$(sed -n 's/^host_home=//p' "$src/.sbx-meta" | head -n 1)"
fi
[ "$host_home" != "$dst" ] || host_home=""
esc_from="$(printf '%s' "$host_home" | sed 's/[][\.*^$|/]/\\&/g')"
esc_to="$(printf '%s' "$dst" | sed 's/[\&|/]/\\&/g')"

if [ -L "$state" ] || { [ -e "$state" ] && [ ! -d "$state" ]; } || ! mkdir -p "$state"; then
  log "$state is not a folder it can use; nothing copied"
  exit 1
fi
managed="$state/managed"
blocks="$state/rule-blocks"
rm -f "$managed.new" "$blocks.new"
: > "$managed.new"
: > "$blocks.new"

# Sets `link` to the first part of ~/REL (REL itself included) that is a
# symlink; false when there is none.
find_link() {
  _p="" _rest="$1"
  while :; do
    case "$_rest" in
      */*) _c="${_rest%%/*}"; _rest="${_rest#*/}" ;;
      *) _c="$_rest"; _rest="" ;;
    esac
    _p="${_p:+$_p/}$_c"
    if [ -L "$dst/$_p" ]; then link="$_p"; return 0; fi
    [ -n "$_rest" ] || return 1
  done
}

# Sets `ro` to the nearest existing folder above ~/REL when it isn't
# writable; false when it is.
find_read_only() {
  _d="$dst/$1"
  _d="${_d%/*}"
  while [ ! -e "$_d" ]; do _d="${_d%/*}"; done
  [ -w "$_d" ] && return 1
  ro="${_d#"$dst"/}"
  return 0
}

# Print stdin with the host home path replaced by this sandbox's.
rewrite() {
  if [ -n "$host_home" ]; then sed "s|$esc_from|$esc_to|g"; else cat; fi
}

# Copy the tree, except the meta file, the root .gitignore (the git guard
# `stage` writes) and .sbx-tools/. Existing files are replaced; files only
# in the sandbox stay. `seen` keeps one log line per link or folder.
(cd "$src" && find . -mindepth 1 \( -type f -o -type l \) -print) | {
  seen="|"
  while IFS= read -r rel; do
    rel="${rel#./}"
    case "$rel" in
      .sbx-meta | .gitignore | .sbx-tools | .sbx-tools/*) continue ;;
    esac
    if find_link "$rel"; then
      case "$seen" in
        *"|$link|"*) ;;
        *) seen="$seen$link|"
           log "skipped ~/$link: it is a link (sbx's skills store), so the sandbox's copy stays" ;;
      esac
      continue
    fi
    if find_read_only "$rel"; then
      case "$seen" in
        *"|$ro|"*) ;;
        *) seen="$seen$ro|"
           log "skipped ~/$ro: it is read-only (sbx's skills store is mounted there; a sandbox made by sbx-tools run with skills in --sync has it writable)" ;;
      esac
      continue
    fi
    case "$rel" in */*) mkdir -p "$dst/${rel%/*}" 2>/dev/null ;; esac
    if cp -fL "$src/$rel" "$dst/$rel" 2>/dev/null && chmod u+w "$dst/$rel"; then
      printf '%s\n' "$rel" >> "$managed.new"
    else
      log "could not copy $rel"
    fi
  done
}

# Replace the marked block in ~/REL with FILE (rewritten), or remove it when
# FILE is empty. The rest of ~/REL stays as it is.
write_block() {
  _f="$dst/$1"
  if find_link "$1"; then log "skipped rules for ~/$1: ~/$link is a link"; return 1; fi
  [ -e "$_f" ] || [ -n "$2" ] || return 0
  case "$1" in */*) mkdir -p "$dst/${1%/*}" || return 1 ;; esac
  {
    if [ -f "$_f" ]; then
      sed "\\|^$start_mark\$|,\\|^$end_mark\$|d" "$_f"
    fi
    if [ -n "$2" ]; then
      printf '%s\n' "$start_mark"
      rewrite < "$2"
      printf '%s\n' "$end_mark"
    fi
  } > "$_f.sbx-tmp" && cat "$_f.sbx-tmp" > "$_f"
  _rc=$?
  rm -f "$_f.sbx-tmp"
  return "$_rc"
}

rules="$src/.sbx-tools/rules"
if [ -d "$rules" ]; then
  (cd "$rules" && find . -type f -print) | while IFS= read -r rel; do
    rel="${rel#./}"
    if write_block "$rel" "$rules/$rel"; then
      printf '%s\n' "$rel" >> "$blocks.new"
    else
      log "could not add rules to ~/$rel"
    fi
  done
fi
# Blocks from the last run whose rules are no longer staged.
if [ -f "$blocks" ]; then
  grep -vxF -f "$blocks.new" "$blocks" | while IFS= read -r rel; do
    write_block "$rel" "" || log "could not remove rules from ~/$rel"
  done
fi

# Remove what the last run copied and this one didn't, then the folders that
# leaves empty (up to $HOME). Never a link, never outside $HOME.
if [ -f "$managed" ]; then
  grep -vxF -f "$managed.new" "$managed" | while IFS= read -r rel; do
    case "$rel" in '' | /* | .. | ../* | */../* | */..) continue ;; esac
    if find_link "$rel" || [ ! -f "$dst/$rel" ]; then continue; fi
    rm -f "$dst/$rel" || continue
    _d="$rel"
    while :; do
      case "$_d" in */*) _d="${_d%/*}" ;; *) break ;; esac
      rmdir "$dst/$_d" 2>/dev/null || break
    done
  done
fi

# Rewrite the host home path in the text files it copied.
if [ -n "$host_home" ]; then
  while IFS= read -r rel; do
    case "$rel" in
      *.json | *.yml | *.yaml | *.toml | *.md | *.sh | *.txt) ;;
      *) continue ;;
    esac
    f="$dst/$rel"
    grep -qF "$host_home" "$f" 2>/dev/null || continue
    # Not `sed -i`: its syntax differs between GNU and BSD (tests run on macOS).
    if rewrite < "$f" > "$f.sbx-tmp"; then
      cat "$f.sbx-tmp" > "$f"
    else
      log "could not rewrite paths in $rel"
    fi
    rm -f "$f.sbx-tmp"
  done < "$managed.new"
fi

mv -f "$managed.new" "$managed"
mv -f "$blocks.new" "$blocks"
exit 0
