#!/usr/bin/env bash
# Tests for `sbx-tools setup`: shell rc and sbx's kit.allowedSources.
source "$(dirname "$0")/lib.sh"
SCRIPT="${SBX_TOOLS:-$ROOT/cli/target/debug/sbx-tools}"
KITS=ghcr.io/ricardodantas/sbx-tools/

setup() {
  mkdir -p "$T/home" "$T/bin"
  # Fake sbx: records calls; `settings get` prints $T/sources.
  cat > "$T/sbx" <<SH
#!/bin/sh
echo "\$*" >> "$T/sbx-calls"
[ "\$2" = get ] && cat "$T/sources"
exit 0
SH
  chmod +x "$T/sbx"
  echo '["docker.io/","dhi.io/"]' > "$T/sources"
  # Fake npx: records the skills CLI call.
  printf '#!/bin/sh\necho "$*" >> "%s/npx-calls"\n' "$T" > "$T/npx"
  chmod +x "$T/npx"
}

# run_setup [ARGS...]: SHELL from $SH (default zsh).
run_setup() {
  env -u ZDOTDIR HOME="$T/home" SHELL="${SH:-/bin/zsh}" PATH="/usr/bin:/bin" SBX_BIN="$T/sbx" SBX_TOOLS_NPX="$T/npx" \
    "$SCRIPT" setup "$@"
}

test_wires_zsh_with_path() {
  setup
  run_setup --path-dir "$T/home/.local/bin" > "$T/out"
  assert_contains "$T/home/.zshrc" 'eval "$(sbx-tools shell-init)"'
  assert_contains "$T/home/.zshrc" 'export PATH="$HOME/.local/bin:$PATH"'
  assert_not_contains "$T/home/.zshrc" "$T"
}

test_is_idempotent() {
  setup
  run_setup > /dev/null
  echo "[\"$KITS\"]" > "$T/sources"
  run_setup > "$T/out"
  assert_eq "$(grep -c 'sbx-tools shell-init' "$T/home/.zshrc")" 1
  assert_contains "$T/out" "already loads sbx-tools"
  assert_contains "$T/out" "kit images already allowed"
}

# Runs setup from a scratch working folder with ZDOTDIR set to $1.
run_setup_with_zdotdir() {
  mkdir -p "$T/cwd"
  (cd "$T/cwd" && env HOME="$T/home" ZDOTDIR="$1" SHELL=/bin/zsh PATH="/usr/bin:/bin" \
    SBX_BIN="$T/sbx" SBX_TOOLS_NPX="$T/npx" "$SCRIPT" setup --no-sbx-settings --no-skill)
}

test_empty_zdotdir_uses_home() {
  setup
  run_setup_with_zdotdir "" > "$T/out"
  assert_contains "$T/home/.zshrc" 'eval "$(sbx-tools shell-init)"'
  assert_eq "$(ls -A "$T/cwd")" "" "nothing written to the working folder:"
}

test_absolute_zdotdir_gets_the_rc_file() {
  setup
  mkdir -p "$T/zdot"
  run_setup_with_zdotdir "$T/zdot" > "$T/out"
  assert_contains "$T/zdot/.zshrc" 'eval "$(sbx-tools shell-init)"'
  assert_no_file "$T/home/.zshrc"
}

test_relative_zdotdir_is_left_alone() {
  setup
  run_setup_with_zdotdir "zdot" > "$T/out"
  assert_contains "$T/out" "ZDOTDIR is a relative path"
  assert_no_file "$T/home/.zshrc"
  assert_eq "$(ls -A "$T/cwd")" "" "nothing written to the working folder:"
}

test_empty_home_is_refused() {
  setup
  mkdir -p "$T/cwd"
  if (cd "$T/cwd" && env -u ZDOTDIR HOME= SHELL=/bin/zsh PATH="/usr/bin:/bin" \
      "$SCRIPT" setup --no-sbx-settings --no-skill > "$T/out" 2>&1); then
    fail "setup accepted an empty HOME"
  fi
  assert_contains "$T/out" "HOME is not set"
  assert_eq "$(ls -A "$T/cwd")" "" "nothing written to the working folder:"
}

test_bash_gets_its_rc_file() {
  setup
  SH=/bin/bash run_setup > /dev/null
  if [ "$(uname -s)" = Darwin ]; then rc=.bash_profile; else rc=.bashrc; fi
  assert_contains "$T/home/$rc" 'eval "$(sbx-tools shell-init)"'
}

test_unknown_shell_is_left_alone() {
  setup
  SH=/usr/bin/fish run_setup > "$T/out"
  assert_no_file "$T/home/.zshrc"
  assert_contains "$T/out" "isn't supported by shell-init"
}

test_flags_skip_each_step() {
  setup
  run_setup --no-modify-rc --no-sbx-settings --no-skill > /dev/null
  assert_no_file "$T/home/.zshrc"
  assert_no_file "$T/sbx-calls"
  assert_no_file "$T/npx-calls"
}

test_installs_agent_skill() {
  setup
  run_setup --no-modify-rc --no-sbx-settings > "$T/out"
  assert_eq "$(cat "$T/npx-calls")" "-y skills add ricardodantas/sbx-tools --skill sbx-tools -g -y"
  assert_contains "$T/out" "skill: installed"
  assert_contains "$T/out" "Done. Open a new terminal"
}

test_missing_npx_only_warns() {
  setup
  rm "$T/npx"
  run_setup --no-modify-rc --no-sbx-settings > "$T/out"
  assert_contains "$T/out" "npx not found"
}

test_appends_kits_keeping_entries() {
  setup
  echo '["docker.io/","example.com/"]' > "$T/sources"
  run_setup --no-modify-rc > /dev/null
  assert_contains "$T/sbx-calls" "settings set kit.allowedSources [\"docker.io/\",\"example.com/\",\"$KITS\"]"
}

test_refuses_unreadable_settings() {
  setup
  echo 'something odd' > "$T/sources"
  if run_setup --no-modify-rc > /dev/null 2>&1; then fail "setup accepted unreadable settings"; fi
  assert_not_contains "$T/sbx-calls" 'settings set'
}

run_tests
