#!/usr/bin/env bash
# Tests for shared/bin/sbx-config-sync.
source "$(dirname "$0")/lib.sh"
SCRIPT="$ROOT/shared/bin/sbx-config-sync"
HOST_HOME=/Users/someone

stage() { mkdir -p "$T/stage" "$T/home"; printf 'host_home=%s\n' "$HOST_HOME" > "$T/stage/.sbx-meta"; }
put() { mkdir -p "$(dirname "$T/stage/$1")"; printf '%s\n' "$2" > "$T/stage/$1"; }
sync() { HOME="$T/home" SBX_HOST_CONFIG="$T/stage" PATH="$T/bin:$PATH" "$SCRIPT" 2> "$T/err"; }

test_copies_allowlisted_tree_and_skips_meta() {
  stage
  put .omp/agent/config.yml 'theme: dark'
  put .gemini/skills/foo/SKILL.md '# foo'
  sync
  assert_file "$T/home/.omp/agent/config.yml"
  assert_file "$T/home/.gemini/skills/foo/SKILL.md"
  assert_no_file "$T/home/.sbx-meta"
}

test_skips_root_gitignore_guard() {
  stage
  put .gitignore '*'
  put .omp/agent/.gitignore 'cache/'
  sync
  assert_no_file "$T/home/.gitignore"
  assert_file "$T/home/.omp/agent/.gitignore"
}

test_rewrites_host_home_in_text_files() {
  stage
  put .omp/agent/mcp.json "{\"mcpServers\":{\"x\":{\"command\":\"$HOST_HOME/bin/x\"}}}"
  sync
  assert_contains "$T/home/.omp/agent/mcp.json" "$T/home/bin/x"
  assert_not_contains "$T/home/.omp/agent/mcp.json" "$HOST_HOME"
}

test_keeps_sandbox_only_files() {
  stage
  mkdir -p "$T/home/.omp/agent"; echo keep > "$T/home/.omp/agent/agent.db"
  put .omp/agent/config.yml 'a: 1'
  sync
  assert_file "$T/home/.omp/agent/agent.db"
}

test_missing_staging_is_a_noop() {
  mkdir -p "$T/home"
  HOME="$T/home" SBX_HOST_CONFIG="$T/nope" "$SCRIPT"
  assert_eq "$(ls -A "$T/home" | wc -l | tr -d ' ')" 0
}

test_rerun_is_idempotent() {
  stage
  put .omp/agent/mcp.json "{\"x\":\"$HOST_HOME/y\"}"
  sync; cp "$T/home/.omp/agent/mcp.json" "$T/first"
  sync
  cmp -s "$T/first" "$T/home/.omp/agent/mcp.json" || fail "changed on rerun"
}

run_tests
