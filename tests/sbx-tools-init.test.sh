#!/usr/bin/env bash
# Tests for `sbx-tools init` (writes sbxenv.yaml). Runs without a terminal,
# so init takes its answers from flags.
source "$(dirname "$0")/lib.sh"
SCRIPT="${SBX_TOOLS:-$ROOT/cli/target/debug/sbx-tools}"

init() { (cd "$T/proj" && env -u SBX_OMP_KIT -u SBX_AGY_KIT -u SBX_MISE_KIT "$SCRIPT" init "$@" </dev/null); }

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
  assert_contains "$T/proj/.sbx/.gitignore" '*'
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

run_tests
