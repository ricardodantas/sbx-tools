#!/usr/bin/env bash
# Tests for shared/bin/sbx-launch.
source "$(dirname "$0")/lib.sh"
SCRIPT="$ROOT/shared/bin/sbx-launch"
TOK=.gemini/antigravity-cli/antigravity-oauth-token

setup() {
  mkdir -p "$T/home" "$T/store" "$T/hostauth" "$T/bin"
  echo boot-1 > "$T/boot_id"
  printf '%s\n' "# tokens" "$TOK" "@omp" > "$T/auth-files"
  # Fake config sync: records that it ran.
  printf '#!/bin/sh\necho synced >> "%s/events"\n' "$T" > "$T/bin/fake-sync"
  chmod +x "$T/bin/fake-sync"
}

# launch [ARGS...]: run sbx-launch with the test dirs.
launch() {
  env -u ANTHROPIC_API_KEY -u ANTHROPIC_OAUTH_TOKEN -u SBX_CRED_ANTHROPIC_MODE -u SBX_LAUNCHED \
    -u OPENAI_API_KEY -u SBX_CRED_OPENAI_MODE \
    SBX_LAUNCH_RUN="$T/run" SBX_BOOT_ID_FILE="$T/boot_id" HOME="$T/home" PATH="$T/bin:$PATH" SBX_AUTH_DIR="$T/store" SBX_HOST_AUTH="$T/hostauth" \
    SBX_AUTH_FILES="$T/auth-files" SBX_CONFIG_SYNC=fake-sync SBX_AGENT_ENV="$T/agent.env" SBX_AUTH_INTERVAL=1 SBX_ANTHROPIC_PROBE="${PROBE:-off}" \
    SBX_OPENAI_PROBE="${OPENAI_PROBE:-off}" \
    "$SCRIPT" "$@"
}

# fake_agent NAME: an agent binary that does nothing, so sbx-launch sets
# that agent up (the claude-acp and codex-acp templates).
fake_agent() {
  printf '#!/bin/sh\n' > "$T/bin/$1"; chmod +x "$T/bin/$1"
}

# The claude-acp template: a bound subscription becomes a credentials file
# of the proxy's placeholders; first-run screens are skipped, the start
# folder trusted, tools approved, and sbx's MCP gateway added.
test_claude_gets_the_subscription_placeholder_and_gateway() {
  setup; fake_agent claude
  printf 'SBX_CRED_ANTHROPIC_MODE=oauth\n' > "$T/agent.env"
  mkdir -p "$T/ws"
  (cd "$T/ws" && MCP_GATEWAY_URL=http://gw/mcp launch true)
  assert_eq "$(jq -r .claudeAiOauth.accessToken "$T/home/.claude/.credentials.json")" sk-ant-oat01-proxy-managed
  assert_eq "$(stat -c %a "$T/home/.claude/.credentials.json" 2>/dev/null || stat -f %Lp "$T/home/.claude/.credentials.json")" 600
  assert_eq "$(jq -r .hasCompletedOnboarding "$T/home/.claude.json")" true
  assert_eq "$(jq -r --arg p "$(cd "$T/ws" && pwd)" '.projects[$p].hasTrustDialogAccepted' "$T/home/.claude.json")" true
  assert_eq "$(jq -r '.mcpServers["sbx-gateway"].url' "$T/home/.claude.json")" http://gw/mcp
  assert_eq "$(jq -r .permissions.defaultMode "$T/home/.claude/settings.json")" bypassPermissions
}

# An API key binding (agent.env's ANTHROPIC_API_KEY) or a sign-in of the
# sandbox's own writes no placeholder file.
test_claude_keeps_an_api_key_or_its_own_sign_in() {
  setup; fake_agent claude
  printf 'ANTHROPIC_API_KEY=proxy-managed\nSBX_CRED_ANTHROPIC_MODE=apikey\n' > "$T/agent.env"
  launch sh -c 'echo "$ANTHROPIC_API_KEY" > "$0/seen"' "$T"
  assert_eq "$(cat "$T/seen")" proxy-managed
  assert_no_file "$T/home/.claude/.credentials.json"
  printf 'SBX_CRED_ANTHROPIC_MODE=oauth\n' > "$T/agent.env"
  mkdir -p "$T/store/.claude"; echo '{"claudeAiOauth":{"accessToken":"mine"}}' > "$T/store/.claude/.credentials.json"
  launch true
  [ ! -f "$T/home/.claude/.credentials.json" ] || assert_not_contains "$T/home/.claude/.credentials.json" proxy-managed
}

# The codex-acp template: a ChatGPT binding goes through the proxy's model
# provider; the file stays valid TOML (keys before tables) and a second
# start adds nothing.
test_codex_gets_the_proxy_provider_trust_and_gateway() {
  setup; fake_agent codex
  printf 'SBX_CRED_OPENAI_MODE=oauth\n' > "$T/agent.env"
  mkdir -p "$T/ws" "$T/home/.codex"
  printf '[mcp_servers.ctx]\nurl = "https://x"\n' > "$T/home/.codex/config.toml"
  (cd "$T/ws" && MCP_GATEWAY_URL=http://gw/mcp launch true)
  (cd "$T/ws" && MCP_GATEWAY_URL=http://gw/mcp launch true)
  cfg="$T/home/.codex/config.toml"
  python3 - "$cfg" "$(cd "$T/ws" && pwd)" > "$T/parsed" <<'PY'
import sys, tomllib
c = tomllib.load(open(sys.argv[1], "rb"))
print(c["model_provider"], c["approval_policy"], c["sandbox_mode"],
      c["model_providers"]["sandboxd"]["experimental_bearer_token"],
      c["projects"][sys.argv[2]]["trust_level"],
      c["mcp_servers"]["sbx-gateway"]["url"], c["mcp_servers"]["ctx"]["url"])
PY
  assert_eq "$(cat "$T/parsed")" "sandboxd never danger-full-access oai-oat01-proxy-managed trusted http://gw/mcp https://x"
  assert_eq "$(grep -c 'sbx-gateway' "$cfg")" 1
  assert_eq "$(grep -c '^model_provider' "$cfg")" 1
}

# An OpenAI API key binding: codex reads OPENAI_API_KEY, no provider.
test_codex_api_key_binding_uses_the_placeholder_key() {
  setup; fake_agent codex
  printf 'SBX_CRED_OPENAI_MODE=apikey\n' > "$T/agent.env"
  launch sh -c 'echo "$OPENAI_API_KEY" > "$0/seen"' "$T"
  assert_eq "$(cat "$T/seen")" proxy-managed
  assert_not_contains "$T/home/.codex/config.toml" model_provider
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
  env -u MCP_GATEWAY_URL -u SBX_LAUNCHED SBX_LAUNCH_RUN="$T/run" HOME="$T/home" PATH="$T/bin:$PATH" SBX_AUTH_FILES="$T/auth-files" \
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
    env -u ANTHROPIC_API_KEY -u ANTHROPIC_OAUTH_TOKEN -u SBX_CRED_ANTHROPIC_MODE -u SBX_LAUNCHED \
      SBX_LAUNCH_RUN="$T/run" HOME="$T/home" PATH="$T/bin:$PATH" SBX_AUTH_DIR="$T/store" SBX_HOST_AUTH="$T/hostauth" \
      SBX_AUTH_FILES="$SBX_AUTH_FILES_REAL" SBX_CONFIG_SYNC=fake-sync SBX_AGENT_ENV="$T/agent.env" \
      SBX_AUTH_INTERVAL=1 SBX_ANTHROPIC_PROBE=off "$SCRIPT" true
    assert_eq "$(cat "$T/store/$U" 2>/dev/null)" signed-in "$t keeps the agy sign-in"
  done
}

# Several launches at once (`sbx exec ... omp` beside the entrypoint):
# the agent runs with SBX_LAUNCHED=1, and a launch inside it only runs
# the command.
test_nested_launch_only_runs_the_command() {
  setup
  launch sh -c 'echo "$SBX_LAUNCHED" > "$0/seen"; "$1" sh -c "echo inner >> \"\$0/events\"" "$0"' "$T" "$SCRIPT"
  assert_eq "$(cat "$T/seen")" 1
  assert_eq "$(tr '\n' ' ' < "$T/events")" "synced inner "
}

# SBX_LAUNCH_SYNC=once (what sbx-agent sets for `sbx exec ... omp`) skips
# the config sync when one already ran since this boot; the entrypoint
# (default: always) syncs every time.
test_sync_once_per_boot() {
  setup
  SBX_LAUNCH_SYNC=once launch true
  SBX_LAUNCH_SYNC=once launch true
  assert_eq "$(grep -c synced "$T/events")" 1 "syncs with once"
  launch true
  assert_eq "$(grep -c synced "$T/events")" 2 "syncs from the entrypoint"
  echo boot-2 > "$T/boot_id"
  SBX_LAUNCH_SYNC=once launch true
  assert_eq "$(grep -c synced "$T/events")" 3 "syncs after a restart"
}

test_sync_once_retries_after_a_failed_sync() {
  setup
  printf '#!/bin/sh\necho synced >> "%s/events"\nexit 1\n' "$T" > "$T/bin/fake-sync"
  SBX_LAUNCH_SYNC=once launch true 2>/dev/null
  SBX_LAUNCH_SYNC=once launch true 2>/dev/null
  assert_eq "$(grep -c synced "$T/events")" 2
}

test_sync_once_without_boot_id_always_syncs() {
  setup
  rm "$T/boot_id"
  SBX_LAUNCH_SYNC=once launch true
  SBX_LAUNCH_SYNC=once launch true
  assert_eq "$(grep -c synced "$T/events")" 2
}

# The setup (sync, gateway, restore) holds the lock and lets go before the
# agent starts; each save takes it again. A fake flock records the calls.
test_takes_the_lock_for_setup_and_saves() {
  setup
  printf '#!/bin/sh\necho "flock $*" >> "%s/events"\n' "$T" > "$T/bin/flock"
  chmod +x "$T/bin/flock"
  launch sh -c 'echo agent >> "$0/events"' "$T"
  assert_eq "$(head -n 3 "$T/events" | tr '\n' ' ')" "flock -w 120 9 synced agent "
  assert_eq "$(tail -n 1 "$T/events")" "flock -w 120 8"
}

# Children run with the lock fds closed, so one that leaves a process
# behind can't hold the lock. A fake flock makes sbx-launch open them here.
test_children_do_not_inherit_the_lock_fds() {
  setup
  printf '#!/bin/sh\n' > "$T/bin/flock"; chmod +x "$T/bin/flock"
  printf '#!/bin/sh\n{ : >&9; } 2>/dev/null && echo "sync has fd 9" >> "%s/events"\nexit 0\n' "$T" > "$T/bin/fake-sync"
  cat > "$T/bin/omp" <<SH
#!/bin/sh
{ : >&8; } 2>/dev/null && echo "omp \$2 has fd 8" >> "$T/events"
{ : >&9; } 2>/dev/null && echo "omp \$2 has fd 9" >> "$T/events"
exit 0
SH
  chmod +x "$T/bin/omp"
  echo creds > "$T/store/omp-auth.json"
  launch true
  assert_not_contains "$T/events" "has fd"
}

# With a real flock (Linux), a sync that leaves a process running doesn't
# keep the next launch waiting.
test_lingering_child_does_not_hold_the_lock() {
  command -v flock >/dev/null 2>&1 || { echo "    (no flock here; skipped)"; return 0; }
  setup
  printf '#!/bin/sh\nsleep 5 >/dev/null 2>&1 &\necho synced >> "%s/events"\n' "$T" > "$T/bin/fake-sync"
  chmod +x "$T/bin/fake-sync"
  launch true
  SBX_LOCK_WAIT=1 launch true 2> "$T/err"
  assert_not_contains "$T/err" "lock still busy"
}

# Setup steps don't read stdin: input piped into `sbx exec -i NAME omp`
# reaches the agent.
test_piped_stdin_reaches_the_agent() {
  setup; fake_omp
  printf '#!/bin/sh\ncat > "%s/sync-stdin"\n' "$T" > "$T/bin/fake-sync"
  echo creds > "$T/store/omp-auth.json"
  printf 'piped input\n' | launch sh -c 'cat > "$0/seen"' "$T"
  assert_eq "$(cat "$T/seen")" "piped input"
  assert_eq "$(cat "$T/sync-stdin")" ""
}

# With a real flock (Linux), two launches at once never sync together.
test_concurrent_launches_do_not_sync_together() {
  command -v flock >/dev/null 2>&1 || { echo "    (no flock here; skipped)"; return 0; }
  setup
  cat > "$T/bin/fake-sync" <<SH
#!/bin/sh
mkdir "$T/in-sync" 2>/dev/null || echo overlap >> "$T/events"
sleep 1
echo synced >> "$T/events"
rmdir "$T/in-sync"
SH
  chmod +x "$T/bin/fake-sync"
  launch true & a=$!
  launch true & b=$!
  wait "$a"; wait "$b"
  assert_eq "$(grep -c synced "$T/events")" 2
  assert_not_contains "$T/events" overlap
}

run_tests
