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
  ip) echo 127.0.0.1 ;;
  clone)
    case "\$1" in ghcr.io/*) ;; *) [ -e "\$d/vms/\$1" ] || { echo "no VM \$1" >&2; exit 1; } ;; esac
    touch "\$d/vms/\$2" ;;
  run)
    for a; do n="\$a"; done
    if [ -f "$T/tart-run-fails" ]; then cat "$T/tart-run-fails"; exit 1; fi
    case " \$* " in *" --vnc-experimental "*) echo "VNC server is running at vnc://:pw@127.0.0.1:5999" ;; esac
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
    case "\$1" in
      /bin/bash) cat > "$T/last-script" ;;
      /bin/sh) mkdir -p "$T/vm/\$n"; HOME="$T/vm/\$n" exec "\$@" ;;
    esac ;;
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

# The VM's proxy listens on 127.0.0.1 (the fake VM's address and gateway)
# on a free port.
# GNU stat first: on Linux `stat -f` is the file system's status, and works.
mode() { stat -c %a "$1" 2>/dev/null || stat -f %Lp "$1"; }
free_port() { python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])'; }
mac_env() {
  env SBX_TOOLS_PLATFORM=macos-aarch64 SBX_TOOLS_SKIP_SOFTNET_CHECK=1 \
    SBX_TOOLS_TEST_GATEWAY=127.0.0.1 SBX_TOOLS_PROXY_PORT="$PROXY_PORT" \
    TART_BIN="$T/tart" HOME="$T/home" XDG_CACHE_HOME="$T/cache" XDG_CONFIG_HOME="$T/config" "$@"
}
mac() {
  [ -n "${PROXY_PORT:-}" ] || PROXY_PORT="$(free_port)"
  (cd "$T/ws/My Project" && SBX_TOOLS_SYNC='' mac_env "$SCRIPT" "$@" < /dev/null)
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
  assert_contains "$T/out" "network: only the hosts in the policy"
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
  (cd "$T/ws/Other" && mac_env "$SCRIPT" run macos < /dev/null > /dev/null 2>&1) || fail "run failed"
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
  out="$(cd "$T/ws2/My Project" && mac_env "$SCRIPT" run macos < /dev/null 2>&1)" && fail "reused"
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
  grep -q "^ 1 http://127.0.0.1:[0-9]* sbx-ws0 " "$T/tart-calls" \
    || fail "guest setup not told to copy sign-ins"
}

test_the_vm_reaches_only_policy_hosts_through_its_proxy() {
  fake_tart; fake_home
  mac run macos > "$T/out" 2>&1 || { cat "$T/out"; fail "run failed"; }
  assert_contains "$T/tart-calls" "--net-softnet-block=0.0.0.0/0 --net-softnet-allow=out proto tcp @host port $PROXY_PORT,out proto udp @host port 53"
  # The guest is told where the proxy is.
  assert_contains "$T/tart-calls" "export HTTPS_PROXY='http://127.0.0.1:$PROXY_PORT'"
  assert_contains "$T/out" "network: only the hosts in the policy, through http://127.0.0.1:$PROXY_PORT"
  p="http://127.0.0.1:$PROXY_PORT"
  web="$(free_port)"
  mkdir -p "$T/www" && echo hello > "$T/www/index.html"
  (cd "$T/www" && exec python3 -m http.server "$web" --bind 127.0.0.1 > /dev/null 2>&1) &
  sleep 0.5
  code="$(curl -s -o "$T/body" -w '%{http_code}' -x "$p" -H 'Authorization: Bearer s3cret' "http://127.0.0.1:$web/")"
  assert_eq "$code" 403
  assert_contains "$T/body" "sbx-tools macos policy allow 127.0.0.1:$web"
  mac macos policy allow "127.0.0.1:$web" 2>/dev/null || fail "allow failed"
  code="$(curl -s -o "$T/body" -w '%{http_code}' -x "$p" -H 'Authorization: Bearer s3cret' "http://127.0.0.1:$web/")"
  # By its command line: $! can be a launcher (a mise shim) that leaves
  # the server running.
  pkill -f "http.server $web --bind 127.0.0.1"
  assert_eq "$code" 200
  assert_contains "$T/body" hello
  # HTTPS to a host outside the policy is refused at CONNECT.
  code="$(curl -s -o /dev/null -w '%{http_connect}' -x "$p" https://example.com/ || true)"
  assert_eq "$code" 403
  log="$T/cache/sbx-tools/macos/sbx-macos-my-project.proxy.log"
  assert_contains "$log" "CONNECT example.com:443 deny"
  assert_contains "$log" "GET 127.0.0.1:$web allow"
  assert_not_contains "$log" "s3cret"
  # The proxy ends with its VM.
  mac macos stop sbx-macos-my-project 2>/dev/null
  for _ in $(seq 1 80); do curl -s -o /dev/null -m 1 -x "$p" "http://127.0.0.1:$web/" || break; sleep 0.1; done
  curl -s -o /dev/null -m 1 -x "$p" "http://127.0.0.1:$web/" && fail "proxy still up"
  true
}

test_policy_allow_and_rm() {
  fake_tart; fake_home
  mac macos policy ls > "$T/ls" 2>&1 || fail "ls failed"
  assert_contains "$T/ls" "*.apple.com:443  default"
  assert_contains "$T/ls" "api.anthropic.com:443  default"
  mac macos policy allow api.example.com '*.example.org:8443' 2>/dev/null || fail "allow failed"
  mac macos policy rm '*.apple.com' 2>/dev/null || fail "rm of a default failed"
  mac macos policy ls > "$T/ls" 2>&1
  assert_contains "$T/ls" "api.example.com:443  added"
  assert_contains "$T/ls" "*.example.org:8443  added"
  assert_contains "$T/ls" "*.apple.com:443  removed (a default)"
  mac macos policy rm api.example.com 2>/dev/null || fail "rm failed"
  mac macos policy allow '*.apple.com' 2>/dev/null || fail "allow back failed"
  mac macos policy ls > "$T/ls" 2>&1
  assert_not_contains "$T/ls" "api.example.com"
  assert_contains "$T/ls" "*.apple.com:443  default"
  out="$(mac macos policy rm nothing.example.net 2>&1)" && fail "removed a host it doesn't have"
  [[ "$out" == *"not in the policy"* ]] || fail "$out"
  out="$(mac macos policy allow 'http://x.com' 2>&1)" && fail "took a URL"
  true
}

# A throwaway P-256 key standing in for an App Store Connect .p8.
fake_p8() {
  python3 - "$1" <<'PY'
import subprocess, sys
key = subprocess.run(["openssl", "ecparam", "-name", "prime256v1", "-genkey", "-noout"], capture_output=True, check=True).stdout
p8 = subprocess.run(["openssl", "pkcs8", "-topk8", "-nocrypt"], input=key, capture_output=True, check=True).stdout
open(sys.argv[1], "wb").write(p8)
PY
}

test_secret_set_asc_stores_only_ids_and_where_to_read_the_key() {
  fake_tart; fake_home
  fake_p8 "$T/AuthKey.p8"
  mac macos secret set-asc --key-id ABC123DEF4 --issuer-id 00000000-0000-0000-0000-000000000000 --file "$T/AuthKey.p8" 2>/dev/null || fail "set-asc failed"
  f="$T/config/sbx-tools/macos/secrets.toml"
  assert_contains "$f" 'key_id = "ABC123DEF4"'
  assert_contains "$f" "value = \"$T/AuthKey.p8\""
  assert_not_contains "$f" "PRIVATE KEY"
  [ "$(mode "$f")" = 600 ] || fail "secrets.toml not 600"
  mac macos secret ls > "$T/ls" 2>&1
  assert_contains "$T/ls" "asc  key ABC123DEF4"
  assert_not_contains "$T/ls" "PRIVATE"
  # A source that doesn't give a key is refused when it is set.
  echo nothing > "$T/bad.p8"
  out="$(mac macos secret set-asc --key-id ABC123DEF4 --issuer-id x --file "$T/bad.p8" 2>&1)" && fail "took a bad key"
  [[ "$out" == *"not a .p8 key"* ]] || fail "$out"
  mac macos secret rm asc 2>/dev/null || fail "rm failed"
  assert_no_file "$f"
}

test_a_vm_gets_a_placeholder_the_proxy_swaps() {
  fake_tart; fake_home
  fake_p8 "$T/AuthKey.p8"
  mac macos secret set-asc --key-id ABC123DEF4 --issuer-id 00000000-0000-0000-0000-000000000000 --file "$T/AuthKey.p8" 2>/dev/null || fail "set-asc failed"
  vm="$T/vm/sbx-macos-my-project"
  mkdir -p "$vm/.sbx-tools" && echo ca > "$vm/.sbx-tools/proxy-ca.pem"
  mac run macos > "$T/out" 2>&1 || { cat "$T/out"; fail "run failed"; }
  # The CA went into provisioning; its key stayed in the host folder.
  ca="$T/config/sbx-tools/macos/ca.pem"
  assert_file "$T/config/sbx-tools/macos/ca-key.pem"
  [ "$(mode "$T/config/sbx-tools/macos/ca-key.pem")" = 600 ] || fail "CA key not 600"
  openssl x509 -in "$ca" -noout -text | grep -q 'Permitted' || fail "CA without name constraints"
  # The VM got a placeholder key under the real key ID, and the variables.
  assert_contains "$vm/.sbx-tools/asc/AuthKey_ABC123DEF4.p8" "BEGIN PRIVATE KEY"
  cmp -s "$vm/.sbx-tools/asc/AuthKey_ABC123DEF4.p8" "$T/AuthKey.p8" && fail "the real key went into the VM"
  assert_contains "$vm/.sbx-tools/asc.zsh" "export ASC_KEY_ID='ABC123DEF4'"
  assert_contains "$T/tart-calls" '.sbx-tools/asc.zsh'
  assert_contains "$T/out" "signs in to App Store Connect as key ABC123DEF4"
  # The proxy decrypts App Store Connect with the CA's certificate. With
  # the real key unreadable, the placeholder token gets a clear 403, and
  # nothing leaves this Mac.
  token="$(sed -n "s/^export ASC_BEARER_TOKEN='\(.*\)'$/\1/p" "$vm/.sbx-tools/asc.zsh")"
  [ -n "$token" ] || fail "no placeholder token"
  mv "$T/AuthKey.p8" "$T/gone.p8"
  code="$(curl -s -o "$T/body" -w '%{http_code}' --cacert "$ca" \
    -x "http://127.0.0.1:$PROXY_PORT" -H "Authorization: Bearer $token" https://api.appstoreconnect.apple.com/v1/apps)"
  assert_eq "$code" 403
  assert_contains "$T/body" "cannot read the App Store Connect key on the host"
  log="$T/cache/sbx-tools/macos/sbx-macos-my-project.proxy.log"
  assert_contains "$log" "SWAP GET api.appstoreconnect.apple.com/v1/apps refused"
  assert_not_contains "$log" "$token"
  # A second attach keeps the placeholder.
  sha="$(jq -r '.vms["sbx-macos-my-project"].asc.token_sha' "$T/cache/sbx-tools/macos/vms.json")"
  [ "${#sha}" = 64 ] || fail "placeholder not recorded"
  mac run macos > /dev/null 2>&1 || fail "second run failed"
  assert_eq "$(jq -r '.vms["sbx-macos-my-project"].asc.token_sha' "$T/cache/sbx-tools/macos/vms.json")" "$sha"
  # Forgetting the key takes the placeholder out at the next attach.
  mac macos secret rm asc 2>/dev/null
  mac run macos > /dev/null 2>&1 || fail "third run failed"
  assert_no_file "$vm/.sbx-tools/asc.zsh"
  assert_no_file "$vm/.sbx-tools/asc/AuthKey_ABC123DEF4.p8"
  "$T/tart" stop sbx-macos-my-project
}

test_a_vm_from_an_older_base_gets_no_placeholder() {
  fake_tart; fake_home
  fake_p8 "$T/AuthKey.p8"
  mac macos secret set-asc --key-id ABC123DEF4 --issuer-id x-y --file "$T/AuthKey.p8" 2>/dev/null || fail "set-asc failed"
  mac run macos > "$T/out" 2>&1 || { cat "$T/out"; fail "run failed"; }
  assert_contains "$T/out" "without the proxy CA"
  assert_no_file "$T/vm/sbx-macos-my-project/.sbx-tools/asc.zsh"
  "$T/tart" stop sbx-macos-my-project
}

test_with_signing_imports_a_p12_into_the_login_keychain() {
  fake_tart; fake_home
  openssl req -x509 -newkey rsa:2048 -nodes -keyout "$T/id.key" -out "$T/id.pem" -days 2 \
    -subj "/CN=sbx probe signing" -addext extendedKeyUsage=codeSigning > /dev/null 2>&1
  openssl pkcs12 -export -inkey "$T/id.key" -in "$T/id.pem" -passout pass:pw -out "$T/id.p12" > /dev/null 2>&1
  SBX_TOOLS_P12_PASSWORD=pw mac run macos --with-signing "$T/id.p12" > "$T/out" 2>&1 || { cat "$T/out"; fail "run failed"; }
  assert_contains "$T/tart-calls" "security import"
  # The password and the .p12 went on stdin, not in the arguments.
  assert_eq "$(sed -n 1p "$T/last-script")" pw
  assert_eq "$(sed -n 2p "$T/last-script")" "$(base64 < "$T/id.p12" | tr -d '\n')"
  assert_not_contains "$T/tart-calls" "$(sed -n 2p "$T/last-script" | cut -c1-40)"
  assert_contains "$T/out" "WARNING: sbx-macos-my-project's keychain now holds the private key"
  "$T/tart" stop sbx-macos-my-project
  out="$(mac run macos --with-signing 2>&1)" && fail "took --with-signing without a value"
  [[ "$out" == *"--with-signing needs a .p12"* ]] || fail "$out"
}

test_gui_restarts_the_vm_with_a_screen_and_opens_it() {
  fake_tart; fake_home
  mac run macos > /dev/null 2>&1 || fail "run failed"
  printf '#!/bin/sh\necho "$@" > "%s/opened"\n' "$T" > "$T/open"; chmod +x "$T/open"
  SBX_TOOLS_OPEN="$T/open" mac macos gui sbx-macos-my-project > "$T/out" 2>&1 || { cat "$T/out"; fail "gui failed"; }
  assert_contains "$T/out" "restarting sbx-macos-my-project with a screen"
  assert_contains "$T/tart-calls" "run --vnc-experimental"
  assert_contains "$T/opened" "vnc://:pw@127.0.0.1:5999"
  assert_contains "$T/out" "Xcode > Settings > Accounts"
  "$T/tart" stop sbx-macos-my-project
  out="$(mac macos gui some-other-vm 2>&1)" && fail "gui on a VM sbx-tools didn't make"
  [[ "$out" == *"not a VM sbx-tools made"* ]] || fail "$out"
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
