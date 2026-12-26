#!/usr/bin/env bash
# Tests for the rex kit's scripts: kits/rex/scripts/rex-install (the hooks)
# and kits/rex/scripts/zz-sbx-rex.sh (the login snippet). Rex is commercial,
# so every `rex` here is a fake.
source "$(dirname "$0")/lib.sh"
INSTALL="$ROOT/kits/rex/scripts/rex-install"
SNIPPET="$ROOT/kits/rex/scripts/zz-sbx-rex.sh"
COMMIT=0123456789abcdef0123456789abcdef01234567
BAD="$(printf '0%.0s' {1..64})"

mode_of() { stat -c %a "$1" 2>/dev/null || stat -f %Lp "$1"; }

# --- rex-install download ----------------------------------------------------

# A release archive with a fake rex, and a curl that serves it and records
# the URL. FAKE_ARCH is what `uname -m` says; FAKE_CURL=fail makes it fail
# after writing half a file.
release() {
  mkdir -p "$T/bin" "$T/home" "$T/release"
  printf '#!/bin/sh\necho "rex 1.0.1"\n' > "$T/release/rex"
  chmod 0755 "$T/release/rex"
  tar -czf "$T/rex.tar.gz" -C "$T/release" rex
  SUM="$(sha256sum "$T/rex.tar.gz" | cut -d ' ' -f 1)"
  cat > "$T/bin/curl" <<'SH'
#!/bin/sh
out=
while [ $# -gt 0 ]; do
  case "$1" in -o) out="$2"; shift ;; https://*) echo "$1" >> "$T/urls" ;; esac
  shift
done
if [ "${FAKE_CURL:-}" = fail ]; then echo half > "$out"; exit 22; fi
cp "$T/rex.tar.gz" "$out"
SH
  printf '#!/bin/sh\necho "${FAKE_ARCH:-x86_64}"\n' > "$T/bin/uname"
  chmod +x "$T/bin/curl" "$T/bin/uname"
}

download() { # SHA_AMD64 SHA_ARM64
  rc=0
  HOME="$T/home" PATH="$T/bin:$PATH" "$INSTALL" download 1.0.1 "$COMMIT" "$1" "$2" \
    > "$T/out" 2>&1 || rc=$?
}

# Nothing in ~/.local/bin: no binary, no link, no leftover download.
assert_nothing_installed() {
  assert_eq "$(ls -A "$T/home/.local/bin" 2>/dev/null)" "" "expected ~/.local/bin to hold"
}

test_download_installs_the_pinned_build() {
  release
  download "$SUM" "$BAD"
  assert_eq "$rc" 0 "expected exit"
  assert_eq "$("$T/home/.local/bin/rex")" "rex 1.0.1"
  assert_eq "$(mode_of "$T/home/.local/bin/rex")" 755 "expected mode"
  assert_eq "$(cat "$T/urls")" \
    "https://blob.superlogical.com/download/rex/stable/$COMMIT/rex-linux-amd64.tar.gz"
}

test_download_picks_the_arm64_build_and_digest() {
  release
  export FAKE_ARCH=aarch64
  download "$BAD" "$SUM"
  assert_eq "$rc" 0 "expected exit"
  assert_file "$T/home/.local/bin/rex"
  assert_eq "$(sed 's|.*/||' "$T/urls")" rex-linux-arm64.tar.gz
}

test_download_refuses_another_architecture() {
  release
  export FAKE_ARCH=riscv64
  download "$SUM" "$SUM"
  assert_eq "$rc" 1 "expected exit"
  assert_contains "$T/out" "no Rex build for riscv64"
  assert_nothing_installed
}

test_download_links_rex_open_to_rex() {
  release
  download "$SUM" "$BAD"
  assert_eq "$(readlink "$T/home/.local/bin/rex-open")" rex
  assert_eq "$("$T/home/.local/bin/rex-open")" "rex 1.0.1"
}

test_download_leaves_nothing_else_behind() {
  release
  download "$SUM" "$BAD"
  assert_eq "$(ls -A "$T/home/.local/bin" | tr '\n' ' ')" "rex rex-open "
}

# The digest is checked before anything is unpacked: tar must not run.
test_download_with_a_wrong_digest_installs_nothing() {
  release
  printf '#!/bin/sh\ntouch "$T/unpacked"\n' > "$T/bin/tar"; chmod +x "$T/bin/tar"
  download "$BAD" "$SUM"
  assert_eq "$rc" 1 "expected exit"
  assert_contains "$T/out" "does not match its pinned sha256"
  assert_no_file "$T/unpacked"
  assert_nothing_installed
}

test_failed_download_installs_nothing() {
  release
  export FAKE_CURL=fail
  download "$SUM" "$SUM"
  assert_eq "$rc" 1 "expected exit"
  assert_contains "$T/out" "could not download Rex 1.0.1"
  assert_nothing_installed
}

test_build_that_does_not_run_here_is_not_installed() {
  release
  printf '#!/bin/sh\nexit 127\n' > "$T/release/rex"
  tar -czf "$T/rex.tar.gz" -C "$T/release" rex
  SUM="$(sha256sum "$T/rex.tar.gz" | cut -d ' ' -f 1)"
  download "$SUM" "$BAD"
  assert_eq "$rc" 1 "expected exit"
  assert_contains "$T/out" "does not run in this sandbox"
  assert_nothing_installed
}

test_download_keeps_an_installed_rex() {
  release
  mkdir -p "$T/home/.local/bin"
  printf '#!/bin/sh\necho mine\n' > "$T/home/.local/bin/rex"; chmod +x "$T/home/.local/bin/rex"
  download "$SUM" "$SUM"
  assert_eq "$rc" 0 "expected exit"
  assert_no_file "$T/urls"
  assert_eq "$("$T/home/.local/bin/rex")" mine
  assert_eq "$(readlink "$T/home/.local/bin/rex-open")" rex
}

test_download_twice_downloads_once() {
  release
  download "$SUM" "$BAD"
  download "$SUM" "$BAD"
  assert_eq "$rc" 0 "expected exit"
  assert_eq "$(grep -c . "$T/urls")" 1 "expected downloads"
}

test_download_needs_the_whole_pin() {
  release
  rc=0; HOME="$T/home" PATH="$T/bin:$PATH" "$INSTALL" download 1.0.1 "$COMMIT" "$SUM" 2>/dev/null || rc=$?
  assert_eq "$rc" 1 "expected exit"
  assert_nothing_installed
}

# --- rex-install prepare -----------------------------------------------------

# chown needs root and an `agent` user, so it only records what it is asked.
prepare() {
  mkdir -p "$T/bin" "$T/home"
  printf '#!/bin/sh\necho "$*" >> "$T/chown"\n' > "$T/bin/chown"; chmod +x "$T/bin/chown"
  PATH="$T/bin:$PATH" SBX_REX_ENVIRONMENT="$T/environment" SBX_REX_AGENT_HOME="$T/home" \
    "$INSTALL" prepare
}

test_prepare_adds_the_line_once() {
  printf 'LANG=C.UTF-8\n' > "$T/environment"
  prepare
  prepare
  printf 'LANG=C.UTF-8\nREX_BROWSER=off\n' > "$T/want"
  cmp "$T/environment" "$T/want"
}

test_prepare_keeps_a_last_line_without_a_newline() {
  printf 'PATH=/usr/bin\nLANG=C.UTF-8' > "$T/environment"
  prepare
  prepare
  printf 'PATH=/usr/bin\nLANG=C.UTF-8\nREX_BROWSER=off\n' > "$T/want"
  cmp "$T/environment" "$T/want"
}

test_prepare_is_not_fooled_by_a_similar_line() {
  printf '# REX_BROWSER=off\nXREX_BROWSER=off\n' > "$T/environment"
  prepare
  assert_eq "$(tail -n 1 "$T/environment")" REX_BROWSER=off
}

test_prepare_makes_a_missing_or_empty_environment_file() {
  prepare
  assert_eq "$(cat "$T/environment")" REX_BROWSER=off
  assert_eq "$(mode_of "$T/environment")" 644 "expected mode"
  : > "$T/environment"
  prepare
  printf 'REX_BROWSER=off\n' | cmp - "$T/environment"
}

test_prepare_gives_the_agent_its_bin_folder() {
  prepare
  [ -d "$T/home/.local/bin" ] || fail "no ~/.local/bin"
  assert_eq "$(cat "$T/chown")" "agent:agent $T/home/.local $T/home/.local/bin"
}

# --- the login snippet -------------------------------------------------------

# Rex runs the agent user's login shell: dash (as /bin/sh) in Docker's
# claude and codex, bash in our templates. Each snippet_* function below
# runs as a test in both, with the shell in $SH.
ME=block:0002
W=window:a

# A Rex terminal in a sandbox: a home, a project, fake agents that record how
# they were started, and a fake rex that answers with $T/blocks.json.
sandbox() { # SBX_AGENT
  mkdir -p "$T/bin" "$T/home/.local/bin" "$T/project"
  local a
  for a in claude codex omp agy sbx-launch shell copilot; do
    printf '#!/bin/sh\necho "$PWD: %s $*" >> "$T/started"\n' "$a" > "$T/bin/$a"
    chmod +x "$T/bin/$a"
  done
  cat > "$T/home/.local/bin/rex" <<'SH'
#!/bin/sh
echo "$*" >> "$T/rex-calls"
cat "$T/blocks.json"
SH
  chmod +x "$T/home/.local/bin/rex"
  environ "SBX_AGENT=$1" "WORKSPACE_DIR=$T/project"
  blocks "$ME placed $W"
}

# What /proc/1/environ holds: NAME=VALUE, each ended by a NUL.
environ() { printf '%s\0' "$@" > "$T/environ"; }

# What `rex block ls --json` answers: "BLOCK PLACEMENT WINDOW" per block.
blocks() {
  printf '%s\n' "$@" | jq -Rn '{blocks: [inputs | split(" ")
    | {block_id: .[0], placement: .[1], window_id: .[2]}]}' > "$T/blocks.json"
}

# Start a login shell as Rex does, in $DIR (default: the home folder), with
# only the variables given here. It reads the snippet from its profile, not
# from a prompt: bash has other flags in $- by then.
#
# A login shell reads the machine's own /etc/profile first, and nothing turns
# that off for the profile phase alone. So the test's profile undoes what it
# can leave behind (variables, traps, bash's prompt hooks), and only then
# opens $T/out and $T/err, so nothing printed before counts. systemd's
# profile.d/80-systemd-osc-context.sh, for one, prints an escape sequence at
# every prompt. A login shell started inside this one opens them again, so
# send its own output to /dev/null.
login_shell() { # [NAME=VALUE...] -- [SHELL-ARG...]
  local vars=() dir="${DIR:-$T/home}"
  while [ "$1" != -- ]; do vars+=("$1"); shift; done
  shift
  {
    cat <<'SH'
trap - EXIT
unset ENV
if [ -n "${BASH_VERSION:-}" ]; then trap - DEBUG; unset PROMPT_COMMAND PS0; fi
SH
    printf 'export %q\n' "PATH=$T/bin:$PATH" ${vars[@]+"${vars[@]}"}
    printf 'exec >> %q 2>> %q\n' "$T/out" "$T/err"
    printf '. %q\n' "$SNIPPET"
  } > "$T/home/.profile"
  : > "$T/out"; : > "$T/err"
  (cd "$dir" && env -i T="$T" PWD="$dir" HOME="$T/home" PATH="$T/bin:$PATH" \
    SBX_REX_ENVIRON="$T/environ" REX_BLOCK="$ME" ${vars[@]+"${vars[@]}"} \
    "$SH" -l "$@" > /dev/null 2>&1)
}

# Open a terminal and type the given lines.
terminal() { # [NAME=VALUE...] -- [LINE...]
  local vars=()
  while [ "$1" != -- ]; do vars+=("$1"); shift; done
  shift
  printf '%s\n' "$@" > "$T/typed"
  login_shell ${vars[@]+"${vars[@]}"} -- -i < "$T/typed"
}

snippet_first_pane_starts_the_agent_in_the_project_then_leaves_a_shell() {
  sandbox claude
  terminal -- 'echo "still here"'
  assert_eq "$(cat "$T/started")" "$T/project: claude --dangerously-skip-permissions"
  assert_eq "$(cat "$T/out")" "still here"
}

snippet_split_gets_a_shell_in_the_project() {
  sandbox claude
  blocks "block:0001 placed $W" "$ME placed $W"
  terminal -- 'pwd'
  assert_no_file "$T/started"
  assert_eq "$(cat "$T/out")" "$T/project"
  assert_eq "$(cat "$T/err" | grep -c 'rex kit')" 0 "expected notes"
}

snippet_first_pane_of_a_second_tab_starts_the_agent() {
  sandbox claude
  blocks "block:0001 placed window:b" "$ME placed $W" "block:0003 placed $W"
  terminal --
  assert_file "$T/started"
}

snippet_each_agent_starts_as_its_entrypoint_does() {
  local agent want
  while IFS='|' read -r agent want; do
    rm -f "$T/started"
    sandbox "$agent"
    terminal --
    assert_eq "$(cat "$T/started")" "$T/project: $want"
  done <<'LIST'
claude|claude --dangerously-skip-permissions
codex|codex --dangerously-bypass-approvals-and-sandbox
omp|sbx-launch omp
agy|sbx-launch agy
LIST
}

snippet_other_agents_get_a_shell() {
  local agent
  for agent in shell copilot claude-acp '' 'claude; touch "$T/started"'; do
    sandbox "$agent"
    terminal -- pwd
    assert_eq "$(cat "$T/out")" "$T/project"
    assert_no_file "$T/started"
  done
}

snippet_autostart_false_gets_a_shell() {
  sandbox claude
  environ SBX_AGENT=claude "WORKSPACE_DIR=$T/project" SBX_REX_AUTOSTART=false
  terminal -- pwd
  assert_no_file "$T/started"
  assert_eq "$(cat "$T/out")" "$T/project"
}

snippet_autostart_true_starts_the_agent() {
  sandbox claude
  environ SBX_AGENT=claude "WORKSPACE_DIR=$T/project" SBX_REX_AUTOSTART=true
  terminal --
  assert_file "$T/started"
}

snippet_agent_starts_once_per_terminal() {
  sandbox claude
  terminal -- ". '$SNIPPET'" "echo pwd | '$SH' -l -i > /dev/null 2>&1"
  assert_eq "$(cat "$T/out")" "$T/project"
  assert_eq "$(grep -c . "$T/started")" 1 "expected starts"
}

snippet_agent_that_fails_leaves_a_shell() {
  sandbox claude
  printf '#!/bin/sh\nexit 3\n' > "$T/bin/claude"
  terminal -- 'echo "still here"'
  assert_eq "$(cat "$T/out")" "still here"
}

# `rex run --interactive`, and a program Rex resumes. A shell inside starts
# nothing either.
snippet_command_terminal_starts_no_agent() {
  sandbox claude
  login_shell -- -i -c "pwd; echo pwd | '$SH' -l -i > /dev/null 2>&1"
  assert_eq "$(cat "$T/out")" "$(printf '%s\n%s' "$T/project" "$T/project")"
  assert_no_file "$T/started"
}

snippet_script_is_left_alone() {
  sandbox claude
  login_shell -- -c 'pwd; echo "agent=${SBX_AGENT-unset}"'
  assert_eq "$(cat "$T/out")" "$(printf '%s\nagent=unset' "$T/home")"
  assert_no_file "$T/started"
  assert_no_file "$T/rex-calls"
}

snippet_terminal_outside_rex_is_left_alone() {
  sandbox claude
  terminal REX_BLOCK= -- 'pwd; echo "agent=${SBX_AGENT-unset}"'
  assert_eq "$(cat "$T/out")" "$(printf '%s\nagent=unset' "$T/home")"
  assert_no_file "$T/started"
  assert_no_file "$T/rex-calls"
}

# The shell can start before Rex has placed its pane.
snippet_waits_until_the_pane_is_placed() {
  sandbox claude
  cat > "$T/home/.local/bin/rex" <<'SH'
#!/bin/sh
echo call >> "$T/rex-calls"
[ "$(grep -c . "$T/rex-calls")" -ge 3 ] || { cat "$T/unplaced.json"; exit 0; }
cat "$T/blocks.json"
SH
  blocks "$ME opening window:b"; mv "$T/blocks.json" "$T/unplaced.json"
  blocks "$ME placed $W"
  terminal --
  assert_eq "$(grep -c . "$T/rex-calls")" 3 "expected calls"
  assert_file "$T/started"
}

# Better a shell than an agent in the wrong pane.
snippet_no_agent_when_rex_does_not_answer() {
  sandbox claude
  printf '#!/bin/sh\nexit 1\n' > "$T/home/.local/bin/rex"
  terminal -- pwd
  assert_no_file "$T/started"
  assert_contains "$T/err" "claude was not started"
  assert_eq "$(cat "$T/out")" "$T/project"
}

snippet_restores_the_sandbox_environment() {
  sandbox shell
  environ "WORKSPACE_DIR=$T/project" MCP_GATEWAY_URL=http://gateway/mcp GH_TOKEN=placeholder EMPTY=
  terminal -- "'$SH' -c 'echo \"\$MCP_GATEWAY_URL \$GH_TOKEN [\${EMPTY-unset}]\"'"
  assert_eq "$(cat "$T/out")" "http://gateway/mcp placeholder []"
}

snippet_keeps_what_the_terminal_already_has() {
  sandbox shell
  environ TERM=dumb LANG=C "HOME=/elsewhere"
  terminal TERM=xterm-256color LANG= -- 'echo "$TERM [$LANG] $HOME"'
  assert_eq "$(cat "$T/out")" "xterm-256color [] $T/home"
}

snippet_hostile_values_stay_text() {
  sandbox shell
  local evil="a'b\"c \$(touch $T/pwned) \`touch $T/pwned\` '; touch $T/pwned; ' \\ \\' \${HOME} & | > $T/pwned"
  environ "EVIL=$evil" "AFTER=ok"
  terminal -- 'printf "%s\n" "$EVIL"; echo "$AFTER"'
  assert_eq "$(cat "$T/out")" "$(printf '%s\nok' "$evil")"
  assert_no_file "$T/pwned"
}

snippet_value_with_a_newline_is_skipped_whole() {
  sandbox shell
  environ "MULTI=one
INJECTED=yes
\$(touch $T/pwned)
'; touch $T/pwned; '" "AFTER=ok"
  terminal -- 'echo "${MULTI-unset} ${INJECTED-unset} $AFTER"'
  assert_eq "$(cat "$T/out")" "unset unset ok"
  assert_no_file "$T/pwned"
}

snippet_bytes_that_are_not_text_are_kept() {
  sandbox shell
  printf 'BYTES=\377\001x\0RAW=\377'"'"'\303\0AFTER=ok\0' > "$T/environ"
  terminal LC_ALL=C -- 'echo "${BYTES-unset} $AFTER"; printf "%s" "$RAW" > "$T/raw"'
  assert_eq "$(cat "$T/out")" "unset ok"
  printf '\377'"'"'\303' | cmp - "$T/raw"
}

snippet_hostile_names_are_skipped() {
  sandbox shell
  environ "A;touch $T/pwned=1" "\$(touch $T/pwned)=1" "1BAD=1" "=1" "no-equals" "AFTER=ok"
  terminal -- 'echo "$AFTER"'
  assert_eq "$(cat "$T/out")" ok
  assert_eq "$(grep -ci 'not found\|syntax\|unexpected\|identifier' "$T/err")" 0 "expected errors"
  assert_no_file "$T/pwned"
}

snippet_bad_workspace_stays_home() {
  local ws
  for ws in "" relative -L "$T/missing" "\$(touch $T/pwned)"; do
    sandbox shell
    environ "WORKSPACE_DIR=$ws"
    terminal -- pwd
    assert_eq "$(cat "$T/out")" "$T/home"
  done
  assert_no_file "$T/pwned"
}

snippet_workspace_with_odd_characters() {
  sandbox claude
  local ws="$T/it's a \$HOME \"project\""
  mkdir -p "$ws"
  environ SBX_AGENT=claude "WORKSPACE_DIR=$ws"
  terminal --
  assert_eq "$(cat "$T/started")" "$ws: claude --dangerously-skip-permissions"
}

snippet_a_folder_chosen_for_the_tab_is_kept() {
  sandbox shell
  mkdir -p "$T/other"
  DIR="$T/other" terminal -- pwd
  assert_eq "$(cat "$T/out")" "$T/other"
}

snippet_leaves_no_variables_behind() {
  sandbox claude
  terminal -- 'set | grep "^_sbx_rex" || echo none'
  assert_eq "$(cat "$T/out")" none
}

for t in $(declare -F | awk '$3 ~ /^snippet_/ {print $3}'); do
  for sh in dash bash; do eval "test_${t}_in_$sh() { SH=$sh; $t; }"; done
done

run_tests
