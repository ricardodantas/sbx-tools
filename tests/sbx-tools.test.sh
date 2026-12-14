#!/usr/bin/env bash
# Tests for bin/sbx-tools (host wrapper).
source "$(dirname "$0")/lib.sh"
# SBX_TOOLS picks the binary under test (scripts/test sets it).
SCRIPT="${SBX_TOOLS:-$ROOT/cli/target/debug/sbx-tools}"

# A fake host home with config for all three agents, secrets included.
fake_home() {
  H="$T/home"
  mkdir -p "$H/.claude" "$H/.omp/agent/agents" "$H/.omp/agent/sessions" \
           "$H/.gemini/antigravity-cli" "$H/.gemini/config" "$T/elsewhere"
  echo '{"model":"opus"}' > "$H/.claude/settings.json"
  echo '{"oauthAccount":{"emailAddress":"x@example.com"},"mcpServers":{"remote":{"type":"http","url":"https://mcp.example.org/mcp","headers":{"Authorization":"Bearer SECRET"}},"local":{"command":"/Users/me/bin/x"},"mcp-gateway":{"type":"http","url":"http://gw"}}}' > "$H/.claude.json"
  echo '# agent' > "$T/elsewhere/a1.md"
  ln -s "$T/elsewhere/a1.md" "$H/.omp/agent/agents/a1.md"
  echo s > "$H/.omp/agent/sessions/s.jsonl"
  echo 'theme: dark' > "$H/.omp/agent/config.yml"
  echo '{"mcpServers":{"a":{"url":"https://api.example.com:8443/mcp"},"b":{"url":"http://localhost:3000"},"c":{"type":"http","url":"https://mcp.context7.com/mcp"}}}' > "$H/.omp/agent/mcp.json"
  echo db > "$H/.omp/agent/agent.db"
  echo '{"mcpServers":{"g":{"serverUrl":"https://gmailmcp.googleapis.com/mcp/v1"}}}' > "$H/.gemini/config/mcp_config.json"
  echo tok > "$H/.gemini/antigravity-cli/antigravity-oauth-token"
  echo '{}' > "$H/.gemini/antigravity-cli/settings.json"
  mkdir -p "$T/ws/My Project"
}

# A fake sbx that logs each call; `inspect` succeeds when $T/exists is
# there and prints it (sbx's JSON, with the sandbox's workspace).
fake_sbx() {
  cat > "$T/sbx" <<SH
#!/bin/sh
printf '%s\n' "\$*" >> "$T/calls"
[ "\$1" = inspect ] && { [ -f "$T/exists" ] || exit 1; cat "$T/exists"; exit 0; }
exit 0
SH
  chmod +x "$T/sbx"
}

kits() { (cd "$T/ws/My Project" && HOME="$T/home" XDG_CACHE_HOME="$T/cache" SBX_BIN="$T/sbx" "$SCRIPT" "$@"); }

test_stage_omp_copies_allowlist_only() {
  fake_home
  HOME="$T/home" "$SCRIPT" stage omp "$T/out"
  assert_file "$T/out/.omp/agent/config.yml"
  assert_file "$T/out/.omp/agent/agents/a1.md"
  assert_file "$T/out/.gemini/config/mcp_config.json"
  assert_file "$T/out/.gemini/antigravity-cli/settings.json"
  assert_no_file "$T/out/.claude"
  assert_no_file "$T/out/.omp/agent/agent.db"
  assert_no_file "$T/out/.omp/agent/sessions"
  assert_no_file "$T/out/.gemini/antigravity-cli/antigravity-oauth-token"
  assert_contains "$T/out/.sbx-meta" "host_home=$T/home"
}

test_stage_dereferences_symlinks() {
  fake_home
  HOME="$T/home" "$SCRIPT" stage omp "$T/out"
  { [ -f "$T/out/.omp/agent/agents/a1.md" ] && [ ! -L "$T/out/.omp/agent/agents/a1.md" ]; } || fail "agent not copied as a file"
}

test_stage_agy_has_no_omp() {
  fake_home
  HOME="$T/home" "$SCRIPT" stage agy "$T/out"
  assert_file "$T/out/.gemini/antigravity-cli/settings.json"
  assert_no_file "$T/out/.omp"
}

test_stage_removes_stale_files_and_is_private() {
  fake_home
  HOME="$T/home" "$SCRIPT" stage omp "$T/out"
  rm "$T/home/.omp/agent/config.yml"
  HOME="$T/home" "$SCRIPT" stage omp "$T/out"
  assert_no_file "$T/out/.omp/agent/config.yml"
  assert_eq "$(stat -c %a "$T/out" 2>/dev/null || stat -f %Lp "$T/out")" 700
}

test_run_creates_then_attaches() {
  fake_home; fake_sbx
  kits run omp -e FOO=1 -- --model x
  c="$T/calls"
  assert_contains "$c" "create --name omp-my-project -e FOO=1 --kit ghcr.io/ricardodantas/sbx-tools/mise:1 ghcr.io/ricardodantas/sbx-tools/omp:1 . $T/cache/sbx-tools/omp-my-project/config:/run/host-config:ro $T/cache/sbx-tools/omp-my-project/auth:/run/host-auth:ro"
  assert_contains "$c" "run --name omp-my-project -- --model x"
  assert_file "$T/cache/sbx-tools/omp-my-project/config/.omp/agent/config.yml"
}

test_run_allows_remote_mcp_hosts_for_the_sandbox() {
  fake_home; fake_sbx
  kits run omp
  assert_contains "$T/calls" "policy allow network api.example.com:8443,gmailmcp.googleapis.com:443,mcp.context7.com:443 --sandbox omp-my-project"
  assert_not_contains "$T/calls" localhost
}

# exists WORKSPACE: sbx has the sandbox, made for WORKSPACE.
exists() { jq -cn --arg w "$1" '{workspace:$w}' > "$T/exists"; }

test_run_existing_sandbox_skips_create() {
  fake_home; fake_sbx; exists "$T/ws/My Project"
  kits run agy --name mine
  assert_not_contains "$T/calls" create
  assert_contains "$T/calls" "run --name mine"
}

# Two projects with the same folder name: the second must not get the first
# one's sandbox, and its sign-ins must not be staged into that sandbox's mount.
test_run_refuses_a_sandbox_made_for_another_folder() {
  fake_home; fake_sbx; mkdir -p "$T/oss/My Project"; exists "$T/oss/My Project"
  if kits run agy --with-credentials 2> "$T/err"; then fail "reused another folder's sandbox"; fi
  assert_contains "$T/err" "sandbox agy-my-project already exists for another folder ($T/oss/My Project)"
  assert_contains "$T/err" "sbx rm agy-my-project"
  assert_no_file "$T/cache/sbx-tools/agy-my-project/auth/.gemini/antigravity-cli/antigravity-oauth-token"
  assert_not_contains "$T/calls" "run --name"
  assert_not_contains "$T/calls" create
}

test_run_refuses_a_sandbox_whose_folder_sbx_does_not_report() {
  fake_home; fake_sbx; echo '{}' > "$T/exists"
  if kits run omp 2> "$T/err"; then fail "reused a sandbox of unknown folder"; fi
  assert_contains "$T/err" "doesn't say which folder it is for"
  assert_not_contains "$T/calls" "run --name"
}

test_run_paths_flags_and_options() {
  fake_home; fake_sbx
  mkdir -p "$T/other"
  SBX_AGY_KIT=./templates/agy kits run agy --no-mise --name=n1 --cpus 4 "$T/other" "$T/extra:ro"
  assert_contains "$T/calls" "create --name n1 --cpus 4 ./templates/agy $T/other $T/extra:ro $T/cache"
  assert_not_contains "$T/calls" sbx/mise
}

test_run_without_credentials_leaves_auth_empty() {
  fake_home; fake_sbx
  kits run agy
  assert_eq "$(ls -A "$T/cache/sbx-tools/agy-my-project/auth" | wc -l | tr -d ' ')" 0
}

test_run_with_credentials_stages_tokens() {
  fake_home; fake_sbx
  kits run agy --with-credentials
  a="$T/cache/sbx-tools/agy-my-project/auth"
  assert_eq "$(cat "$a/.gemini/antigravity-cli/antigravity-oauth-token")" tok
}

test_run_no_sync_stages_nothing() {
  fake_home; fake_sbx
  kits run agy --no-sync
  assert_eq "$(ls -A "$T/cache/sbx-tools/agy-my-project/config" | wc -l | tr -d ' ')" 0
}

test_unknown_template_fails() {
  fake_home; fake_sbx
  if kits run codex 2>/dev/null; then fail "accepted codex"; fi
}

test_stage_claude_keeps_remote_mcp_servers_only() {
  fake_home
  HOME="$T/home" "$SCRIPT" stage claude "$T/out"
  f="$T/out/.claude/mcp-servers.json"
  assert_eq "$(jq -c '.mcpServers|keys' "$f")" '["remote"]'
  assert_not_contains "$f" SECRET
  assert_not_contains "$f" emailAddress
  assert_no_file "$T/out/.claude/settings.json"
}

test_run_claude_uses_builtin_agent_and_merges_mcp() {
  fake_home; fake_sbx
  kits run claude
  c="$T/calls"
  assert_contains "$c" "create --name claude-my-project --kit ghcr.io/ricardodantas/sbx-tools/mise:1 claude . "
  assert_contains "$c" "policy allow network mcp.example.org:443 --sandbox claude-my-project"
  assert_contains "$c" "exec claude-my-project sh -c"
  assert_contains "$c" "run --name claude-my-project"
}

test_run_claude_with_credentials_keeps_headers() {
  fake_home; fake_sbx
  kits run claude --with-credentials
  assert_contains "$T/cache/sbx-tools/claude-my-project/auth/.claude/mcp-servers.json" SECRET
}

test_shell_init_routes_only_our_agents() {
  fake_home
  mkdir -p "$T/bin"
  printf '#!/bin/sh\necho "kits $*"\n' > "$T/bin/sbx-tools"
  printf '#!/bin/sh\necho "real $*"\n' > "$T/bin/sbx"
  chmod +x "$T/bin/sbx-tools" "$T/bin/sbx"
  out="$(PATH="$T/bin:$PATH" bash -c "$("$SCRIPT" shell-init)"'
    sbx run omp . -- -c; sbx run claude; sbx run codex; sbx ls')"
  assert_eq "$out" "$(printf 'kits run omp . -- -c\nkits run claude\nreal run codex\nreal ls')"
}

run_tests
