#!/usr/bin/env bash
# Tests for kits/mise/scripts/mise-project-setup.
source "$(dirname "$0")/lib.sh"
SCRIPT="$ROOT/kits/mise/scripts/mise-project-setup"

# Run the script with a fake mise that records its calls.
run_setup() {
  mkdir -p "$T/etc" "$T/home" "$T/bin" "$T/ws"
  cp "$ROOT/kits/mise/project.mise.toml" "$ROOT/kits/mise/extras.mise.toml" "$T/etc/"
  cat > "$T/bin/mise" <<'SH'
#!/bin/sh
echo "$(pwd) $*" >> "$CALLS"
SH
  chmod +x "$T/bin/mise"
  HOME="$T/home" CALLS="$T/calls" SBX_MISE_ETC="$T/etc" MISE="$T/bin/mise" \
    WORKSPACE_DIR="$T/ws" "$@" "$SCRIPT" > "$T/out" 2>&1
}

test_writes_config_when_project_has_none() {
  run_setup env
  assert_file "$T/ws/.mise.toml"
  cmp -s "$T/ws/.mise.toml" "$ROOT/kits/mise/project.mise.toml" || fail "content differs"
  assert_contains "$T/calls" "$T/ws trust --quiet"
  assert_contains "$T/calls" "$T/ws install"
}

test_leaves_existing_config_alone() {
  mkdir -p "$T/ws"; printf '[tools]\nrust = "1"\n' > "$T/ws/mise.toml"
  run_setup env
  assert_no_file "$T/ws/.mise.toml"
  assert_contains "$T/calls" "$T/ws install"
}

test_tool_versions_counts_as_config() {
  mkdir -p "$T/ws"; echo 'node 24' > "$T/ws/.tool-versions"
  run_setup env
  assert_no_file "$T/ws/.mise.toml"
}

test_respects_write_project_config_false() {
  run_setup env SBX_MISE_WRITE_PROJECT_CONFIG=false
  assert_no_file "$T/ws/.mise.toml"
  assert_not_contains "$T/calls" "install"
  assert_contains "$T/out" "leaving it alone"
}

test_installs_extras_once_and_keeps_user_edits() {
  run_setup env
  assert_file "$T/home/.config/mise/conf.d/sbx-extras.toml"
  echo '# edited' >> "$T/home/.config/mise/conf.d/sbx-extras.toml"
  run_setup env
  assert_contains "$T/home/.config/mise/conf.d/sbx-extras.toml" "# edited"
}

test_always_reshims() {
  run_setup env
  grep -q ' reshim$' "$T/calls" || fail "no reshim call"
}

test_no_workspace_still_succeeds() {
  mkdir -p "$T/etc" "$T/home" "$T/bin"
  cp "$ROOT/kits/mise/extras.mise.toml" "$T/etc/"
  printf '#!/bin/sh\necho "$*" >> "%s/calls"\n' "$T" > "$T/bin/mise"; chmod +x "$T/bin/mise"
  HOME="$T/home" SBX_MISE_ETC="$T/etc" MISE="$T/bin/mise" WORKSPACE_DIR="" "$SCRIPT" >/dev/null
  assert_contains "$T/calls" "reshim"
}

test_failing_install_does_not_fail_the_hook() {
  mkdir -p "$T/ws"; echo '[tools]' > "$T/ws/mise.toml"
  mkdir -p "$T/etc" "$T/home" "$T/bin"
  printf '#!/bin/sh\n[ "$1" = install ] && exit 3\nexit 0\n' > "$T/bin/mise"; chmod +x "$T/bin/mise"
  HOME="$T/home" SBX_MISE_ETC="$T/etc" MISE="$T/bin/mise" WORKSPACE_DIR="$T/ws" "$SCRIPT" > "$T/out" 2>&1
  assert_contains "$T/out" "mise install failed"
}

run_tests
