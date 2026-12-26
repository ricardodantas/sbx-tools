#!/usr/bin/env bash
# Tests for `sbx-tools init` (writes sbxenv.yaml). Runs without a terminal,
# so init takes its answers from flags.
source "$(dirname "$0")/lib.sh"
SCRIPT="${SBX_TOOLS:-$ROOT/cli/target/debug/sbx-tools}"

init() { (cd "$T/proj" && env -u SBX_OMP_KIT -u SBX_AGY_KIT -u SBX_MISE_KIT -u SBX_REX_KIT "$SCRIPT" init "$@" </dev/null); }

test_template_agent_gets_config_sync() {
  mkdir -p "$T/proj"
  init --agent omp --yes 2>/dev/null
  f="$T/proj/sbxenv.yaml"
  assert_contains "$f" 'schemaVersion: "1"'
  assert_contains "$f" 'agent: "omp"'
  assert_contains "$f" '- "ghcr.io/ricardodantas/sbx-tools/omp:1"'
  assert_contains "$f" '- "ghcr.io/ricardodantas/sbx-tools/mise:1"'
  assert_contains "$f" 'command: sbx-tools stage omp .sbx/host-config'
  assert_contains "$f" 'target: /run/host-config'
  assert_contains "$T/proj/.sbx/host-config/.gitignore" '*'
  [ -d "$T/proj/.sbx/host-config" ] || fail "no staging folder"
}

test_builtin_agent_gets_kits_only() {
  mkdir -p "$T/proj"
  init --agent claude --kit mise --kit docker/extra:1 --name web --yes 2>/dev/null
  f="$T/proj/sbxenv.yaml"
  assert_contains "$f" 'name: "web"'
  assert_contains "$f" '- "docker/extra:1"'
  assert_not_contains "$f" lifecycle
  assert_no_file "$T/proj/.sbx"
}

test_rex_kit_by_name() {
  mkdir -p "$T/proj"
  init --agent claude --kit mise --kit rex --yes 2>/dev/null
  assert_contains "$T/proj/sbxenv.yaml" '- "ghcr.io/ricardodantas/sbx-tools/mise:1"'
  assert_contains "$T/proj/sbxenv.yaml" '- "ghcr.io/ricardodantas/sbx-tools/rex:1"'
}

# The rex kit is opt-in: it keeps the sandbox running and connects it to an
# app on the host.
test_rex_kit_is_not_a_default() {
  mkdir -p "$T/proj"
  init --agent claude --yes 2>/dev/null
  assert_contains "$T/proj/sbxenv.yaml" 'sbx-tools/mise:1'
  assert_not_contains "$T/proj/sbxenv.yaml" rex
}

test_no_kits() {
  mkdir -p "$T/proj"
  init --agent agy --no-kits --yes 2>/dev/null
  assert_not_contains "$T/proj/sbxenv.yaml" 'sbx/mise'
  assert_contains "$T/proj/sbxenv.yaml" 'sbx-tools/agy:1'
}

test_keeps_existing_file_without_force() {
  mkdir -p "$T/proj"; echo keep > "$T/proj/sbxenv.yaml"
  if init --agent omp --yes 2>/dev/null; then fail "overwrote the file"; fi
  assert_eq "$(cat "$T/proj/sbxenv.yaml")" keep
  init --agent omp --yes --force 2>/dev/null
  assert_contains "$T/proj/sbxenv.yaml" 'agent: "omp"'
}

test_needs_agent_without_terminal() {
  mkdir -p "$T/proj"
  if init 2>/dev/null; then fail "wrote a file with no agent"; fi
  assert_no_file "$T/proj/sbxenv.yaml"
}

# C5: init never writes through a symlink planted in the project.
test_refuses_symlinked_output_even_with_force() {
  mkdir -p "$T/proj" "$T/outside"; echo keep > "$T/outside/victim"
  ln -s ../outside/victim "$T/proj/sbxenv.yaml"
  if init --agent omp --yes --force 2>/dev/null; then fail "wrote through the link"; fi
  assert_eq "$(cat "$T/outside/victim")" keep
}

test_refuses_dangling_output_link() {
  mkdir -p "$T/proj" "$T/outside"
  ln -s ../outside/created.yaml "$T/proj/sbxenv.yaml"
  if init --agent claude --yes 2>/dev/null; then fail "followed a dangling link"; fi
  assert_no_file "$T/outside/created.yaml"
}

test_refuses_symlinked_sbx_folder() {
  mkdir -p "$T/proj" "$T/outside"
  ln -s ../outside "$T/proj/.sbx"
  if init --agent omp --yes 2>/dev/null; then fail "staged through .sbx link"; fi
  assert_no_file "$T/outside/host-config"
  assert_no_file "$T/outside/.gitignore"
  assert_no_file "$T/proj/sbxenv.yaml"
}

test_refuses_symlinked_staging_folder() {
  mkdir -p "$T/proj/.sbx" "$T/outside"
  ln -s ../../outside "$T/proj/.sbx/host-config"
  if init --agent agy --yes 2>/dev/null; then fail "staged through host-config link"; fi
  assert_no_file "$T/outside/.gitignore"
}

test_output_must_be_a_file_name() {
  mkdir -p "$T/proj" "$T/outside"
  if init --agent claude --yes -o ../outside/x.yaml 2>/dev/null; then fail "wrote outside"; fi
  assert_no_file "$T/outside/x.yaml"
}

test_force_replaces_a_regular_file() {
  mkdir -p "$T/proj"; echo old > "$T/proj/sbxenv.yaml"
  init --agent claude --yes --force 2>"$T/err"
  assert_contains "$T/proj/sbxenv.yaml" 'agent: "claude"'
  assert_contains "$T/err" 'replaced the old file'
}

run_tests
