#!/usr/bin/env bash
# Tests for `sbx-tools run macos` and `sbx-tools macos` with a fake tart.
source "$(dirname "$0")/lib.sh"
SCRIPT="${SBX_TOOLS:-$ROOT/cli/target/debug/sbx-tools}"

# A fake tart. VMs are files in $T/tart.d/vms; a running VM has a file in
# $T/tart.d/run, and its `tart run` waits until `tart stop` removes it.
# `exec` answers only for a running VM. The sync and MCP scripts
# (`exec ... /usr/bin/env SBX_HOST_CONFIG=... CMD`) run here, with
# $T/vm/NAME as the VM's home and the host staging folder in place of the
# VM's mount. `get` prints OS darwin unless $T/tart.d/os/NAME says else.
fake_tart() {
  mkdir -p "$T/tart.d/vms" "$T/tart.d/run" "$T/tart.d/os"
  cat > "$T/tart" <<SH
#!/bin/sh
d="$T/tart.d"
printf '%s\n' "\$*" >> "$T/tart-calls"
cmd="\$1"; shift
case "\$cmd" in
  --version) echo 2.43.0 ;;
  list)
    printf '['; sep=''
    for f in "\$d"/vms/*; do
      [ -e "\$f" ] || continue
      n="\$(basename "\$f")"; st=stopped; [ -f "\$d/run/\$n" ] && st=running
      printf '%s{"Name":"%s","State":"%s","Source":"local"}' "\$sep" "\$n" "\$st"; sep=,
    done
    printf ']\n' ;;
  get) printf '{"OS":"%s"}\n' "\$(cat "\$d/os/\$1" 2>/dev/null || echo darwin)" ;;
  clone)
    case "\$1" in ghcr.io/*) ;; *) [ -e "\$d/vms/\$1" ] || { echo "no VM \$1" >&2; exit 1; } ;; esac
    touch "\$d/vms/\$2" ;;
  run)
    for a; do n="\$a"; done
    if [ -f "$T/tart-run-fails" ]; then cat "$T/tart-run-fails"; exit 1; fi
    touch "\$d/run/\$n"
    while [ -f "\$d/run/\$n" ]; do sleep 0.1; done ;;
  stop) rm -f "\$d/run/\$1" ;;
  delete) rm -f "\$d/vms/\$1" ;;
  rename) mv "\$d/vms/\$1" "\$d/vms/\$2" ;;
  exec)
    [ "\$1" = -i ] && shift
    [ "\$1" = -t ] && shift
    n="\$1"; shift
    [ -f "\$d/run/\$n" ] || exit 1
    if [ "\$1" = /usr/bin/env ]; then
      shift 2; mkdir -p "$T/vm/\$n"
      HOME="$T/vm/\$n" SBX_HOST_CONFIG="$T/cache/sbx-tools/\$n/config" exec "\$@"
    fi
    case "\$1" in /bin/bash) cat > "$T/last-script" ;; esac ;;
esac
exit 0
SH
  chmod +x "$T/tart"
}

# A host home with a skill and an MCP server for claude.
fake_home() {
  H="$T/home"
  mkdir -p "$H/.claude/skills/demo" "$T/ws/My Project"
  echo '# demo' > "$H/.claude/skills/demo/SKILL.md"
  echo '{"mcpServers":{"docs":{"command":"npx","args":["-y","docs-mcp"]}}}' > "$H/.claude.json"
}

mac() {
  (cd "$T/ws/My Project" && env SBX_TOOLS_PLATFORM=macos-aarch64 SBX_TOOLS_SKIP_SOFTNET_CHECK=1 \
    TART_BIN="$T/tart" HOME="$T/home" XDG_CACHE_HOME="$T/cache" SBX_TOOLS_SYNC= \
    "$SCRIPT" "$@" < /dev/null)
}

ws() { (cd "$T/ws/My Project" && pwd -P); }

test_refuses_hosts_other_than_apple_silicon_macs() {
  fake_tart; fake_home
  out="$(SBX_TOOLS_PLATFORM=linux-x86_64 TART_BIN="$T/tart" "$SCRIPT" run macos 2>&1)" && fail "ran on Linux"
  [[ "$out" == *"Mac with Apple silicon"*"runs linux"* ]] || fail "$out"
  out="$(SBX_TOOLS_PLATFORM=macos-x86_64 TART_BIN="$T/tart" "$SCRIPT" run macos 2>&1)" && fail "ran on Intel"
  [[ "$out" == *"Intel processor"* ]] || fail "$out"
  assert_no_file "$T/tart-calls"
}

test_says_how_to_get_tart() {
  fake_home
  out="$(cd "$T/ws/My Project" && SBX_TOOLS_PLATFORM=macos-aarch64 TART_BIN="$T/no-tart" HOME="$T/home" "$SCRIPT" run macos 2>&1)" && fail "ran without tart"
  [[ "$out" == *"need Tart"*"brew install cirruslabs/cli/tart"* ]] || fail "$out"
}

test_first_run_builds_the_base_vm_then_clones_and_attaches() {
  fake_tart; fake_home
  mac run macos > "$T/out" 2>&1 || { cat "$T/out"; fail "run failed"; }
  c="$T/tart-calls"; w="$(ws)"
  assert_contains "$c" "clone ghcr.io/cirruslabs/macos-tahoe-xcode@sha256:"
  assert_contains "$c" " sbx-tools-macos-golden-build"
  assert_contains "$c" "run --no-graphics --net-softnet sbx-tools-macos-golden-build"
  assert_contains "$c" "exec -i sbx-tools-macos-golden-build /bin/bash -s"
  assert_contains "$c" "stop sbx-tools-macos-golden-build"
  assert_contains "$c" "rename sbx-tools-macos-golden-build sbx-tools-macos-golden"
  assert_contains "$c" "clone sbx-tools-macos-golden sbx-macos-my-project"
  # The workspace at its host path, the staged config and sign-ins read-only.
  assert_contains "$c" "--dir=$w:tag=sbx-ws0 --dir=$T/cache/sbx-tools/sbx-macos-my-project/config:ro,tag=sbx-config --dir=$T/cache/sbx-tools/sbx-macos-my-project/auth:ro,tag=sbx-auth sbx-macos-my-project"
  assert_contains "$c" "exec -i sbx-macos-my-project /bin/zsh -l -c cd '$w' && exec /bin/zsh -l"
  # Host config reached the VM's home, MCP servers merged into ~/.claude.json.
  assert_file "$T/vm/sbx-macos-my-project/.claude/skills/demo/SKILL.md"
  assert_contains "$T/vm/sbx-macos-my-project/.claude.json" '"docs"'
  assert_contains "$T/out" "network: open internet access"
  # The provisioning script went in with its inputs.
  jq -e '.golden.image | startswith("ghcr.io/cirruslabs/macos-tahoe-xcode@sha256:")' "$T/cache/sbx-tools/macos/vms.json" > /dev/null || fail "golden not recorded"
  jq -e --arg w "$w" '.vms["sbx-macos-my-project"].workspace == $w' "$T/cache/sbx-tools/macos/vms.json" > /dev/null || fail "VM not recorded"
}

test_rerun_reattaches_without_cloning_or_booting_again() {
  fake_tart; fake_home
  mac run macos > /dev/null 2>&1 || fail "first run failed"
  : > "$T/tart-calls"
  mac run macos > "$T/out" 2>&1 || { cat "$T/out"; fail "second run failed"; }
  assert_not_contains "$T/tart-calls" "clone"
  assert_not_contains "$T/tart-calls" "run --no-graphics"
  assert_contains "$T/tart-calls" "exec -i sbx-macos-my-project /bin/zsh -l -c"
  # Same staged config as last time: no second copy.
  assert_not_contains "$T/tart-calls" "SBX_HOST_CONFIG"
}

test_a_stopped_vm_boots_again_with_its_shares() {
  fake_tart; fake_home
  mac run macos > /dev/null 2>&1 || fail "first run failed"
  "$T/tart" stop sbx-macos-my-project
  : > "$T/tart-calls"
  mac run macos > /dev/null 2>&1 || fail "second run failed"
  assert_not_contains "$T/tart-calls" "clone"
  assert_contains "$T/tart-calls" "tag=sbx-ws0"
}

test_a_second_folder_gets_its_own_vm_from_the_base() {
  fake_tart; fake_home
  mac run macos > /dev/null 2>&1 || fail "first run failed"
  "$T/tart" stop sbx-macos-my-project
  mkdir -p "$T/ws/Other"
  : > "$T/tart-calls"
  (cd "$T/ws/Other" && env SBX_TOOLS_PLATFORM=macos-aarch64 SBX_TOOLS_SKIP_SOFTNET_CHECK=1 \
    TART_BIN="$T/tart" HOME="$T/home" XDG_CACHE_HOME="$T/cache" "$SCRIPT" run macos < /dev/null > /dev/null 2>&1) || fail "run failed"
  assert_not_contains "$T/tart-calls" "ghcr.io"
  assert_contains "$T/tart-calls" "clone sbx-tools-macos-golden sbx-macos-other"
}

test_stops_at_two_running_macos_vms() {
  fake_tart; fake_home
  for v in a b c; do touch "$T/tart.d/vms/$v" "$T/tart.d/run/$v"; done
  echo linux > "$T/tart.d/os/c"
  out="$(mac run macos 2>&1)" && fail "booted a third VM"
  [[ "$out" == *"two macOS VMs are running (a, b)"*"sbx-tools macos stop NAME"* ]] || fail "$out"
  rm -f "$T/tart.d/run/"*
}

test_explains_the_limit_when_tart_refuses() {
  fake_tart; fake_home
  echo "The number of VMs exceeds the system limit (other running VMs: utm-vm)" > "$T/tart-run-fails"
  out="$(mac run macos 2>&1)" && fail "went on"
  [[ "$out" == *"two macOS VMs at once"* ]] || fail "$out"
}

test_never_touches_a_vm_it_did_not_make() {
  fake_tart; fake_home
  touch "$T/tart.d/vms/sbx-macos-my-project"
  out="$(mac run macos 2>&1)" && fail "used a foreign VM"
  [[ "$out" == *"sbx-tools didn't make it"* ]] || fail "$out"
  out="$(mac macos rm sbx-macos-my-project 2>&1)" && fail "removed a foreign VM"
  [[ "$out" == *"not a VM sbx-tools made"* ]] || fail "$out"
  out="$(mac macos stop sbx-macos-my-project 2>&1)" && fail "stopped a foreign VM"
  assert_file "$T/tart.d/vms/sbx-macos-my-project"
}

test_refuses_a_vm_made_for_another_folder() {
  fake_tart; fake_home
  mac run macos > /dev/null 2>&1 || fail "first run failed"
  mkdir -p "$T/ws2/My Project"
  out="$(cd "$T/ws2/My Project" && env SBX_TOOLS_PLATFORM=macos-aarch64 SBX_TOOLS_SKIP_SOFTNET_CHECK=1 \
    TART_BIN="$T/tart" HOME="$T/home" XDG_CACHE_HOME="$T/cache" "$SCRIPT" run macos < /dev/null 2>&1)" && fail "reused"
  [[ "$out" == *"already exists for another folder"*"--name"* ]] || fail "$out"
}

test_ls_stop_and_rm_manage_only_its_own_vms() {
  fake_tart; fake_home
  mac run macos > /dev/null 2>&1 || fail "run failed"
  touch "$T/tart.d/vms/someone-elses"
  mac macos ls > "$T/ls" 2>&1 || fail "ls failed"
  assert_contains "$T/ls" "sbx-macos-my-project"
  assert_contains "$T/ls" "running"
  assert_not_contains "$T/ls" "someone-elses"
  mac macos stop sbx-macos-my-project 2>/dev/null || fail "stop failed"
  assert_no_file "$T/tart.d/run/sbx-macos-my-project"
  mac macos rm sbx-macos-my-project 2>/dev/null || fail "rm failed"
  assert_no_file "$T/tart.d/vms/sbx-macos-my-project"
  [ ! -e "$T/cache/sbx-tools/sbx-macos-my-project" ] || fail "staging folder left"
  assert_file "$T/tart.d/vms/someone-elses"
  assert_file "$T/tart.d/vms/sbx-tools-macos-golden"
}

test_update_rebuilds_the_base_when_the_image_changes() {
  fake_tart; fake_home
  mac run macos > /dev/null 2>&1 || fail "run failed"
  mac macos update > "$T/out" 2>&1 || fail "update failed"
  assert_contains "$T/out" "up to date"
  : > "$T/tart-calls"
  SBX_MACOS_IMAGE=ghcr.io/example/macos@sha256:abc mac macos update > "$T/out" 2>&1 || { cat "$T/out"; fail "update failed"; }
  assert_contains "$T/tart-calls" "clone ghcr.io/example/macos@sha256:abc sbx-tools-macos-golden-build"
  assert_contains "$T/tart-calls" "delete sbx-tools-macos-golden"
  assert_contains "$T/tart-calls" "rename sbx-tools-macos-golden-build sbx-tools-macos-golden"
  # The existing VM stays, marked as made from the older base.
  SBX_MACOS_IMAGE=ghcr.io/example/macos@sha256:abc mac macos ls > "$T/ls" 2>&1
  assert_contains "$T/ls" "(older base)"
  assert_file "$T/tart.d/vms/sbx-macos-my-project"
}

test_dry_run_changes_nothing() {
  fake_tart; fake_home
  mac run macos --dry-run > "$T/out" 2>&1 || { cat "$T/out"; fail "dry run failed"; }
  assert_contains "$T/out" "'clone' 'sbx-tools-macos-golden' 'sbx-macos-my-project'"
  assert_contains "$T/out" "'/bin/zsh' '-l' '-c'"
  [ -z "$(ls "$T/tart.d/vms")" ] || fail "made a VM"
}

test_no_sync_copies_nothing() {
  fake_tart; fake_home
  mac run macos --no-sync > /dev/null 2>&1 || fail "run failed"
  assert_not_contains "$T/tart-calls" "SBX_HOST_CONFIG"
  [ -z "$(ls -A "$T/cache/sbx-tools/sbx-macos-my-project/config")" ] || fail "staged config"
  [ ! -e "$T/vm/sbx-macos-my-project/.claude" ] || fail "copied config"
}

test_sync_list_limits_what_is_copied() {
  fake_tart; fake_home
  mac run macos --sync mcp > /dev/null 2>&1 || fail "run failed"
  [ ! -e "$T/vm/sbx-macos-my-project/.claude/skills" ] || fail "copied skills"
  assert_contains "$T/vm/sbx-macos-my-project/.claude.json" '"docs"'
  # A different list is a different sync, even with the VM up.
  mac run macos > /dev/null 2>&1 || fail "second run failed"
  assert_file "$T/vm/sbx-macos-my-project/.claude/skills/demo/SKILL.md"
}

test_with_credentials_stages_sign_ins_for_the_vm() {
  fake_tart; fake_home
  mkdir -p "$T/home/.gemini/antigravity-cli"
  echo tok > "$T/home/.gemini/antigravity-cli/antigravity-oauth-token"
  mac run macos > /dev/null 2>&1 || fail "run failed"
  [ -z "$(ls -A "$T/cache/sbx-tools/sbx-macos-my-project/auth")" ] || fail "staged sign-ins without the flag"
  mac run macos --with-credentials > /dev/null 2>&1 || fail "run failed"
  assert_file "$T/cache/sbx-tools/sbx-macos-my-project/auth/.gemini/antigravity-cli/antigravity-oauth-token"
  # The guest setup is told to copy them.
  # (its second argument, the env file, ends in a newline)
  grep -q "^ 1 sbx-ws0 " "$T/tart-calls" \
    || fail "guest setup not told to copy sign-ins"
}

test_rejects_sbx_create_flags() {
  fake_tart; fake_home
  out="$(mac run macos --kit mise 2>&1)" && fail "took --kit"
  [[ "$out" == *"unknown option --kit"* ]] || fail "$out"
}

test_shell_function_routes_run_macos() {
  mkdir -p "$T/bin"
  printf '#!/bin/sh\necho "sbx-tools $*"\n' > "$T/bin/sbx-tools"
  printf '#!/bin/sh\necho "sbx $*"\n' > "$T/bin/sbx"
  chmod +x "$T/bin/sbx-tools" "$T/bin/sbx"
  out="$(PATH="$T/bin:$PATH" bash -c "$("$SCRIPT" shell-init)"'
sbx run macos ~/x')"
  assert_eq "$out" "sbx-tools run macos $HOME/x"
}

run_tests
