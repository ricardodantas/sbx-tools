#!/usr/bin/env bash
# Tests for shared/bin/sbx-launch.
source "$(dirname "$0")/lib.sh"
SCRIPT="$ROOT/shared/bin/sbx-launch"
TOK=.gemini/antigravity-cli/antigravity-oauth-token

setup() {
  mkdir -p "$T/home" "$T/store" "$T/hostauth" "$T/bin"
  printf '%s\n' "# tokens" "$TOK" "@omp" > "$T/auth-files"
  # Fake config sync: records that it ran.
  printf '#!/bin/sh\necho synced >> "%s/events"\n' "$T" > "$T/bin/fake-sync"
  chmod +x "$T/bin/fake-sync"
}

# launch [ARGS...]: run sbx-launch with the test dirs.
launch() {
  env -u ANTHROPIC_API_KEY -u ANTHROPIC_OAUTH_TOKEN -u SBX_CRED_ANTHROPIC_MODE \
    HOME="$T/home" PATH="$T/bin:$PATH" SBX_AUTH_DIR="$T/store" SBX_HOST_AUTH="$T/hostauth" \
    SBX_AUTH_FILES="$T/auth-files" SBX_CONFIG_SYNC=fake-sync SBX_AGENT_ENV="$T/agent.env" SBX_AUTH_INTERVAL=1 SBX_ANTHROPIC_PROBE="${PROBE:-off}" \
    "$SCRIPT" "$@"
}

fake_omp() {
  cat > "$T/bin/omp" <<SH
#!/bin/sh
case "\$1 \$2" in
  "auth import") echo "import \$3" >> "$T/events"; cp "\$3" "$T/omp-db" ;;
  "auth export") [ -f "$T/omp-db" ] && cat "$T/omp-db" ;;
esac
SH
  chmod +x "$T/bin/omp"
}

# Exit 3 is "no staging folder" (a sandbox made without the mount): normal,
# so nothing is logged. Any other failure is.
test_sync_without_staging_is_quiet_and_other_failures_are_logged() {
  setup
  printf '#!/bin/sh\nexit 3\n' > "$T/bin/fake-sync"
  launch true 2> "$T/err"
  assert_not_contains "$T/err" "config sync failed"
  printf '#!/bin/sh\nexit 1\n' > "$T/bin/fake-sync"
  launch true 2> "$T/err"
  assert_contains "$T/err" "config sync failed"
}

test_runs_sync_before_agent_and_passes_exit_code() {
  setup
  set +e
  launch sh -c 'echo agent >> "$0/events"; exit 7' "$T"
  rc=$?
  set -e
  assert_eq "$rc" 7 "exit code"
  assert_eq "$(tr '\n' ' ' < "$T/events")" "synced agent "
}

test_restores_token_from_store() {
  setup
  mkdir -p "$T/store/$(dirname $TOK)"; echo stored > "$T/store/$TOK"
  launch sh -c 'cat "$HOME/'"$TOK"'" > "$0/seen"' "$T"
  assert_eq "$(cat "$T/seen")" stored
}

test_host_credentials_win_when_newer() {
  setup
  mkdir -p "$T/store/$(dirname $TOK)" "$T/hostauth/$(dirname $TOK)"
  echo stored > "$T/store/$TOK"; touch -t 202601010000 "$T/store/$TOK"
  echo host > "$T/hostauth/$TOK"
  launch sh -c 'cat "$HOME/'"$TOK"'" > "$0/seen"' "$T"
  assert_eq "$(cat "$T/seen")" host
}

test_saves_new_sign_in_on_exit() {
  setup
  launch sh -c 'mkdir -p "$(dirname "$HOME/'"$TOK"'")"; echo fresh > "$HOME/'"$TOK"'"'
  assert_eq "$(cat "$T/store/$TOK")" fresh
  assert_eq "$(stat -c %a "$T/store/$TOK" 2>/dev/null || stat -f %Lp "$T/store/$TOK")" 600
}

test_saves_periodically_while_agent_runs() {
  setup
  launch sh -c 'mkdir -p "$(dirname "$HOME/'"$TOK"'")"; echo early > "$HOME/'"$TOK"'"; sleep 3; cat "$0/store/'"$TOK"'" > "$0/seen-during"' "$T"
  assert_eq "$(cat "$T/seen-during")" early
}

test_does_not_save_proxy_sentinels() {
  setup
  launch sh -c 'mkdir -p "$HOME/.claude"; echo "{\"accessToken\":\"sk-ant-oat01-proxy-managed\"}" > "$HOME/.claude/.credentials.json"'
  echo .claude/.credentials.json >> "$T/auth-files"
  launch sh -c 'true'
  assert_no_file "$T/store/.claude/.credentials.json"
}

test_keeps_proxy_managed_files_in_place() {
  setup
  echo .claude/.credentials.json >> "$T/auth-files"
  mkdir -p "$T/store/.claude" "$T/home/.claude"
  echo real > "$T/store/.claude/.credentials.json"
  echo proxy-managed > "$T/home/.claude/.credentials.json"; touch -t 202601010000 "$T/home/.claude/.credentials.json"
  launch true
  assert_eq "$(cat "$T/home/.claude/.credentials.json")" proxy-managed
}

test_omp_credentials_round_trip() {
  setup; fake_omp
  echo creds-v1 > "$T/hostauth/omp-auth.json"
  launch true
  assert_contains "$T/events" "import $T/hostauth/omp-auth.json"
  assert_eq "$(cat "$T/store/omp-auth.json")" creds-v1
  # Second launch: nothing newer than the marker, so no second import.
  : > "$T/events"
  launch true
  assert_not_contains "$T/events" "import"
}

test_exports_agent_env_without_overriding() {
  setup
  printf '%s\n' '# placeholder' 'ANTHROPIC_OAUTH_TOKEN=sk-ant-oat01-proxy-managed' 'KEEP=from-file' > "$T/agent.env"
  KEEP=from-caller launch sh -c 'echo "$ANTHROPIC_OAUTH_TOKEN $KEEP" > "$0/seen"' "$T"
  assert_eq "$(cat "$T/seen")" "sk-ant-oat01-proxy-managed from-caller"
}

# fake_curl CODE: a curl that answers every request with CODE.
fake_curl() {
  printf '#!/bin/sh\necho curl >> "%s/events"\nprintf %s\n' "$T" "$1" > "$T/bin/curl"
  chmod +x "$T/bin/curl"
  printf '#!/bin/sh\n' > "$T/bin/omp"; chmod +x "$T/bin/omp"
}

test_uses_sbx_subscription_when_proxy_has_binding() {
  setup; fake_curl 200
  PROBE=on launch sh -c 'echo "$ANTHROPIC_OAUTH_TOKEN" > "$0/seen"' "$T"
  assert_eq "$(cat "$T/seen")" "sk-ant-oat01-proxy-managed"
}

test_no_anthropic_key_without_binding() {
  setup; fake_curl 401
  PROBE=on launch sh -c 'echo "x${ANTHROPIC_OAUTH_TOKEN:-}" > "$0/seen"' "$T"
  assert_eq "$(cat "$T/seen")" "x"
}

test_no_probe_when_mode_is_known() {
  setup; fake_curl 200
  printf 'ANTHROPIC_API_KEY=proxy-managed\nSBX_CRED_ANTHROPIC_MODE=apikey\n' > "$T/agent.env"
  PROBE=on launch true
  assert_not_contains "$T/events" curl
}

test_registers_mcp_gateway_keeping_host_entries() {
  setup
  : > "$T/auth-files"
  mkdir -p "$T/home/.omp/agent"
  printf '#!/bin/sh\n' > "$T/bin/omp"; cp "$T/bin/omp" "$T/bin/agy"; chmod +x "$T/bin/omp" "$T/bin/agy"
  echo '{"mcpServers":{"ctx":{"url":"https://x"}}}' > "$T/home/.omp/agent/mcp.json"
  MCP_GATEWAY_URL=http://gw/mcp launch true
  assert_eq "$(jq -r '.mcpServers["sbx-gateway"].url' "$T/home/.omp/agent/mcp.json")" http://gw/mcp
  assert_eq "$(jq -r '.mcpServers.ctx.url' "$T/home/.omp/agent/mcp.json")" https://x
  assert_eq "$(jq -r '.mcpServers["sbx-gateway"].serverUrl' "$T/home/.gemini/config/mcp_config.json")" http://gw/mcp
  echo '{"mcpServers":{"sbx-gateway":{"url":"mine"}}}' > "$T/home/.omp/agent/mcp.json"
  MCP_GATEWAY_URL=http://gw/mcp launch true
  assert_eq "$(jq -r '.mcpServers["sbx-gateway"].url' "$T/home/.omp/agent/mcp.json")" mine
}

test_no_gateway_without_url() {
  setup
  : > "$T/auth-files"
  mkdir -p "$T/home/.omp/agent"
  env -u MCP_GATEWAY_URL HOME="$T/home" PATH="$T/bin:$PATH" SBX_AUTH_FILES="$T/auth-files" \
    SBX_CONFIG_SYNC=fake-sync SBX_AGENT_ENV="$T/agent.env" "$SCRIPT" true
  assert_no_file "$T/home/.omp/agent/mcp.json"
}

test_without_auth_list_execs_agent() {
  setup
  rm "$T/auth-files"
  launch sh -c 'echo ran > "$0/seen"' "$T"
  assert_eq "$(cat "$T/seen")" ran
  assert_eq "$(ls -A "$T/store" | wc -l | tr -d ' ')" 0
}

test_template_lists_keep_agy_linux_sign_in() {
  setup
  U=.gemini/antigravity-cli/antigravity-oauth-token-unified
  for t in agy omp; do
    rm -rf "${T:?}/store" "${T:?}/home"; mkdir -p "$T/store" "$T/home/$(dirname "$U")"
    echo signed-in > "$T/home/$U"
    SBX_AUTH_FILES_REAL="$ROOT/templates/$t/etc/sbx/auth-files"
    env -u ANTHROPIC_API_KEY -u ANTHROPIC_OAUTH_TOKEN -u SBX_CRED_ANTHROPIC_MODE \
      HOME="$T/home" PATH="$T/bin:$PATH" SBX_AUTH_DIR="$T/store" SBX_HOST_AUTH="$T/hostauth" \
      SBX_AUTH_FILES="$SBX_AUTH_FILES_REAL" SBX_CONFIG_SYNC=fake-sync SBX_AGENT_ENV="$T/agent.env" \
      SBX_AUTH_INTERVAL=1 SBX_ANTHROPIC_PROBE=off "$SCRIPT" true
    assert_eq "$(cat "$T/store/$U" 2>/dev/null)" signed-in "$t keeps the agy sign-in"
  done
}

run_tests
