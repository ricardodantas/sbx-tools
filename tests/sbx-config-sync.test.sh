#!/usr/bin/env bash
# Tests for shared/bin/sbx-config-sync.
source "$(dirname "$0")/lib.sh"
SCRIPT="$ROOT/shared/bin/sbx-config-sync"
HOST_HOME=/Users/someone

stage() { mkdir -p "$T/stage" "$T/home"; printf 'host_home=%s\n' "$HOST_HOME" > "$T/stage/.sbx-meta"; }
put() { mkdir -p "$(dirname "$T/stage/$1")"; printf '%s\n' "$2" > "$T/stage/$1"; }
# SYNC_SH: the shell that runs the script. The suite runs once with `sh`
# (dash on Linux CI) and once with bash.
sync() { HOME="$T/home" SBX_HOST_CONFIG="$T/stage" PATH="$T/bin:$PATH" "$SYNC_SH" "$SCRIPT" 2> "$T/err"; }
unstage() { rm -f "$T/stage/$1"; }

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

test_missing_staging_exits_3_and_writes_nothing() {
  mkdir -p "$T/home"
  rc=0; HOME="$T/home" SBX_HOST_CONFIG="$T/nope" "$SYNC_SH" "$SCRIPT" || rc=$?
  assert_eq "$rc" 3 "exit code without a staging folder"
  assert_eq "$(ls -A "$T/home" | wc -l | tr -d ' ')" 0
}

test_never_copies_the_sbx_tools_folder() {
  stage
  put .sbx-tools/mcp/codex.json '{}'
  put .codex/agents/r.toml 'name = "r"'
  sync
  assert_file "$T/home/.codex/agents/r.toml"
  assert_no_file "$T/home/.sbx-tools/mcp"
}

# Files copied last time and no longer staged go; anything else stays.
test_prunes_only_what_it_copied() {
  stage
  put .claude/skills/a/SKILL.md '# a'
  put .claude/skills/b/SKILL.md '# b'
  put .claude/skills/c/SKILL.md '# c'
  sync
  echo mine > "$T/home/.claude/skills/c/notes.md"
  unstage .claude/skills/b/SKILL.md; unstage .claude/skills/c/SKILL.md
  sync
  assert_file "$T/home/.claude/skills/a/SKILL.md"
  assert_no_file "$T/home/.claude/skills/b"
  assert_no_file "$T/home/.claude/skills/c/SKILL.md"
  assert_file "$T/home/.claude/skills/c/notes.md"
}

# sbx links its skills store entries in read-only (copilot, devin, droid):
# the store's copy wins, and nothing is written through the link.
test_never_writes_through_a_link() {
  stage
  mkdir -p "$T/store/foo" "$T/home/.copilot/skills"
  echo store > "$T/store/foo/SKILL.md"
  ln -s "$T/store/foo" "$T/home/.copilot/skills/foo"
  echo store > "$T/store/rules.md"
  ln -s "$T/store/rules.md" "$T/home/.copilot/rules.md"
  put .copilot/skills/foo/SKILL.md 'host'
  put .copilot/skills/foo/more.md 'host'
  put .copilot/rules.md 'host'
  put .copilot/skills/bar/SKILL.md 'host'
  sync
  assert_eq "$(cat "$T/store/foo/SKILL.md")" store
  assert_no_file "$T/store/foo/more.md"
  assert_eq "$(cat "$T/store/rules.md")" store
  assert_file "$T/home/.copilot/skills/bar/SKILL.md"
  assert_eq "$(grep -c 'skills/foo' "$T/err")" 1 "lines about the linked skill"
}

# claude, codex, cursor and opencode sandboxes made without --skills off
# have sbx's store mounted read-only over the skills folder.
test_skips_a_read_only_folder_with_one_line() {
  [ "$(id -u)" != 0 ] || return 0   # root writes anywhere
  stage
  mkdir -p "$T/home/.claude/skills"; chmod 555 "$T/home/.claude/skills"
  put .claude/skills/a/SKILL.md '# a'
  put .claude/skills/b/SKILL.md '# b'
  put .claude/agents/r.md '# r'
  rc=0; sync || rc=$?
  chmod 755 "$T/home/.claude/skills"
  assert_eq "$rc" 0
  assert_file "$T/home/.claude/agents/r.md"
  assert_eq "$(wc -l < "$T/err" | tr -d ' ')" 1 "log lines"
  assert_contains "$T/err" "skipped ~/.claude/skills: it is read-only"
}

# Rules for a file sbx owns go between marked comments, replaced each run.
test_rule_blocks_are_appended_replaced_and_removed() {
  stage
  mkdir -p "$T/home/.codex"; printf "sbx's guidance\n" > "$T/home/.codex/AGENTS.md"
  put .sbx-tools/rules/.codex/AGENTS.md "first rule, see $HOST_HOME/notes"
  sync
  f="$T/home/.codex/AGENTS.md"
  assert_contains "$f" "sbx's guidance"
  assert_contains "$f" '<!-- sbx-tools:host-rules start -->'
  assert_contains "$f" "first rule, see $T/home/notes"
  put .sbx-tools/rules/.codex/AGENTS.md 'second rule'
  sync
  assert_not_contains "$f" 'first rule'
  assert_eq "$(grep -c 'host-rules start' "$f")" 1 "blocks"
  assert_contains "$f" 'second rule'
  unstage .sbx-tools/rules/.codex/AGENTS.md
  sync
  assert_eq "$(cat "$f")" "sbx's guidance"
}

test_rerun_is_idempotent() {
  stage
  put .omp/agent/mcp.json "{\"x\":\"$HOST_HOME/y\"}"
  sync; cp "$T/home/.omp/agent/mcp.json" "$T/first"
  sync
  cmp -s "$T/first" "$T/home/.omp/agent/mcp.json" || fail "changed on rerun"
}

SYNC_SH="sh" run_tests && SYNC_SH="bash" run_tests
