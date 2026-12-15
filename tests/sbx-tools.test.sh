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
# there and prints it (sbx's JSON, with the sandbox's workspace). `create`
# writes the OP_SERVICE_ACCOUNT_TOKEN it inherited to $T/create-token.
fake_sbx() {
  cat > "$T/sbx" <<SH
#!/bin/sh
printf '%s\n' "\$*" >> "$T/calls"
[ "\$1" = inspect ] && { [ -f "$T/exists" ] || exit 1; cat "$T/exists"; exit 0; }
[ "\$1" = create ] && printf '%s' "\${OP_SERVICE_ACCOUNT_TOKEN-unset}" > "$T/create-token"
exit 0
SH
  chmod +x "$T/sbx"
}

# OP_TOKEN: the OP_SERVICE_ACCOUNT_TOKEN sbx-tools runs with (unset when
# empty, whatever the environment running the tests has).
OP_TOKEN=
kits() {
  (cd "$T/ws/My Project" && env -u OP_SERVICE_ACCOUNT_TOKEN ${OP_TOKEN:+OP_SERVICE_ACCOUNT_TOKEN="$OP_TOKEN"} \
    HOME="$T/home" XDG_CACHE_HOME="$T/cache" SBX_BIN="$T/sbx" "$SCRIPT" "$@")
}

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

# A sandbox made before a mise kit release lacks the hosts it added: a
# re-attach names them (sbx kit inspect vs the sandbox's policy rules).
# $1: the sandbox its policy rule applies to; $2: that rule's hosts (JSON).
fake_sbx_kit_drift() {
  cat > "$T/sbx" <<SH
#!/bin/sh
printf '%s\n' "\$*" >> "$T/calls"
case "\$1 \$2" in
  "kit inspect") echo '{"permissions":{"network":{"allow":["mise.jdx.dev:443","api.hetzner.cloud:443","api.bunny.net:443"]}}}' ;;
  "policy ls") echo '{"rules":[{"applies_to":"sandbox:$1","resource_type":"network","decision":"allow","status":"active","resources":$2}]}' ;;
  inspect*) cat "$T/exists" ;;
esac
exit 0
SH
  chmod +x "$T/sbx"
}

test_run_reattach_names_hosts_an_older_kit_lacks() {
  fake_home; fake_sbx_kit_drift omp-my-project '["mise.jdx.dev:443"]'
  jq -cn --arg w "$T/ws/My Project" '{workspace:$w, kits:["ghcr.io/ricardodantas/sbx-tools/mise:1"]}' > "$T/exists"
  kits run omp 2> "$T/err"
  assert_contains "$T/err" "omp-my-project was created with an older mise kit: the current kit also allows api.hetzner.cloud:443, api.bunny.net:443"
  assert_contains "$T/err" 'sbx policy allow network "api.hetzner.cloud:443,api.bunny.net:443" --sandbox omp-my-project'
  assert_not_contains "$T/calls" create
  # A sandbox without the mise kit gets no note.
  jq -cn --arg w "$T/ws/My Project" '{workspace:$w, kits:["claude"]}' > "$T/exists"
  kits run omp 2> "$T/err"
  assert_not_contains "$T/err" "older mise kit"
}

test_run_reattach_with_every_kit_host_says_nothing() {
  fake_home
  fake_sbx_kit_drift omp-my-project '["mise.jdx.dev:443","api.hetzner.cloud:443","api.bunny.net:443"]'
  jq -cn --arg w "$T/ws/My Project" '{workspace:$w, kits:["ghcr.io/ricardodantas/sbx-tools/mise:1"]}' > "$T/exists"
  kits run omp 2> "$T/err"
  assert_not_contains "$T/err" "older mise kit"
}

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

test_run_other_sbx_agents_get_mise_and_token_but_no_config() {
  fake_home; fake_sbx
  OP_TOKEN="$DUMMY_TOKEN" kits run codex 2> "$T/err"
  c="$T/calls"
  assert_contains "$c" "create --name codex-my-project -e OP_SERVICE_ACCOUNT_TOKEN --kit ghcr.io/ricardodantas/sbx-tools/mise:1 codex ."
  assert_not_contains "$c" host-config
  assert_not_contains "$c" "policy allow"
  assert_contains "$c" "run --name codex-my-project"
  assert_no_file "$T/cache/sbx-tools/codex-my-project"
  kits run shell --no-mise
  assert_contains "$c" "create --name shell-my-project shell ."
}

test_run_rejects_unknown_agents_and_credentials_for_others() {
  fake_home; fake_sbx
  rc=0; kits run nope 2> "$T/err" || rc=$?
  assert_eq "$rc" 2 "exit code for an unknown agent"
  assert_contains "$T/err" "unknown agent 'nope'"
  rc=0; kits run codex --with-credentials 2> "$T/err" || rc=$?
  assert_eq "$rc" 2 "exit code for codex --with-credentials"
  assert_contains "$T/err" "--with-credentials works with omp, agy and claude only"
  assert_no_file "$T/calls"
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

# Dummy secrets in omp/agy config files (C4). Values are fake.
secret_config() {
  echo '{"mcpServers":{"a":{"url":"https://api.example.com:8443/mcp","headers":{"Authorization":"Bearer DUMMY-HEADER","X-Ref":"${REF_TOKEN}"}},"s":{"command":"npx","env":{"API_KEY":"DUMMY-ENV","MODE":"MODE_VAR"}},"q":{"url":"https://q.example.com/mcp?api_key=DUMMY-QUERY"},"p":{"url":"https://p.example.com/s/aB3dE5fG7hJ9kL1mN3pQ/mcp"}}}' > "$H/.omp/agent/mcp.json"
  printf 'providers:\n  gw:\n    baseUrl: https://gw.example.com/v1\n    apiKey: sk-DUMMY-MODELS-0123456789\n' > "$H/.omp/agent/models.yml"
  echo '{"apiKey":"DUMMY-SETTINGS","theme":"dark"}' > "$H/.gemini/antigravity-cli/settings.json"
}

test_stage_takes_secrets_out_of_config_files() {
  fake_home; secret_config
  HOME="$T/home" "$SCRIPT" stage omp "$T/out" 2>"$T/err"
  ! grep -rq DUMMY "$T/out" || fail "a dummy secret was staged: $(grep -rl DUMMY "$T/out")"
  assert_eq "$(jq -r '.mcpServers.a.headers["X-Ref"]' "$T/out/.omp/agent/mcp.json")" '${REF_TOKEN}'
  assert_eq "$(jq -r '.mcpServers.s.env.MODE' "$T/out/.omp/agent/mcp.json")" MODE_VAR
  assert_eq "$(jq -r '.mcpServers.q.url' "$T/out/.omp/agent/mcp.json")" https://q.example.com/mcp
  assert_eq "$(jq -r '.mcpServers.p' "$T/out/.omp/agent/mcp.json")" null
  assert_eq "$(jq -r '.theme' "$T/out/.gemini/antigravity-cli/settings.json")" dark
  assert_no_file "$T/out/.omp/agent/models.yml"
  assert_contains "$T/err" "left ~/.omp/agent/models.yml on the host"
  assert_not_contains "$T/err" DUMMY
}

test_run_with_credentials_copies_config_files_as_they_are() {
  fake_home; fake_sbx; secret_config
  kits run omp --with-credentials 2>/dev/null
  c="$T/cache/sbx-tools/omp-my-project/config"
  assert_contains "$c/.omp/agent/mcp.json" DUMMY-HEADER
  assert_contains "$c/.omp/agent/models.yml" DUMMY-MODELS
}

test_stage_claude_strips_url_credentials() {
  fake_home
  echo '{"mcpServers":{"u":{"type":"http","url":"https://audit:DUMMY-USER@mcp2.example.org/mcp"},"q":{"type":"http","url":"https://mcp.example.org/mcp?api_key=DUMMY-QUERY"},"p":{"type":"http","url":"https://mcp3.example.org/s/aB3dE5fG7hJ9kL1mN3pQ/mcp"}}}' > "$H/.claude.json"
  HOME="$T/home" "$SCRIPT" stage claude "$T/out" 2>/dev/null
  f="$T/out/.claude/mcp-servers.json"
  assert_not_contains "$f" DUMMY
  assert_not_contains "$f" aB3dE5
  assert_eq "$(jq -c '.mcpServers|keys' "$f")" '["q","u"]'
}

# C1: a symlink planted at the staging folder or its parent is refused, and
# what it points to is left alone.
test_stage_refuses_symlinked_staging_folder() {
  fake_home
  mkdir -p "$T/proj/.sbx" "$T/victim/sub"; echo keep > "$T/victim/sub/f.txt"; chmod 755 "$T/victim"
  ln -s ../../victim "$T/proj/.sbx/host-config"
  if (cd "$T/proj" && HOME="$T/home" "$SCRIPT" stage omp .sbx/host-config 2>/dev/null); then
    fail "staged through the link"
  fi
  assert_file "$T/victim/sub/f.txt"
  assert_eq "$(stat -c %a "$T/victim" 2>/dev/null || stat -f %Lp "$T/victim")" 755
  assert_no_file "$T/victim/.sbx-meta"
  assert_eq "$(find "$T/proj/.sbx" -name '.host-config.staging-*' | wc -l | tr -d ' ')" 0
}

test_stage_refuses_symlinked_parent() {
  fake_home
  mkdir -p "$T/proj" "$T/victim"
  ln -s ../victim "$T/proj/.sbx"
  if (cd "$T/proj" && HOME="$T/home" "$SCRIPT" stage omp .sbx/host-config 2>/dev/null); then
    fail "staged through the link"
  fi
  assert_eq "$(ls -A "$T/victim" | wc -l | tr -d ' ')" 0
}

# C2: the staged config stays out of git, in a fresh clone and next to an
# existing .sbx/.gitignore with other rules.
test_stage_keeps_staged_config_out_of_git() {
  command -v git >/dev/null || return 0
  fake_home; secret_config
  mkdir -p "$T/proj/.sbx"; echo '*.log' > "$T/proj/.sbx/.gitignore"
  git -c init.defaultBranch=main init -q "$T/proj"
  (cd "$T/proj" && HOME="$T/home" "$SCRIPT" stage omp .sbx/host-config 2>/dev/null)
  assert_file "$T/proj/.sbx/host-config/.omp/agent/mcp.json"
  out="$(cd "$T/proj" && GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 git status --porcelain --untracked-files=all)"
  assert_eq "$out" "?? .sbx/.gitignore"
}

# N10, N11: in a folder a user's link leads to, links out of it and loops
# are not followed.
test_stage_contains_links_in_linked_folders() {
  fake_home
  mkdir -p "$T/repo/pkg" "$T/private"; echo DUMMY-KEY > "$T/private/id_dummy"
  echo '# skill' > "$T/repo/pkg/SKILL.md"
  ln -s "$T/repo" "$H/.omp/agent/skills"
  ln -s "$T/private" "$T/repo/notes"
  ln -s ../../private/id_dummy "$T/repo/pkg/leak.md"
  ln -s . "$T/repo/l1"; ln -s . "$T/repo/l2"
  HOME="$T/home" "$SCRIPT" stage omp "$T/out" 2>/dev/null &
  pid=$!
  for _ in 1 2 3 4 5 6 7 8 9 10; do kill -0 "$pid" 2>/dev/null || break; sleep 1; done
  if kill -0 "$pid" 2>/dev/null; then kill "$pid"; fail "staging did not finish"; fi
  wait "$pid"
  assert_file "$T/out/.omp/agent/skills/pkg/SKILL.md"
  ! grep -rq DUMMY-KEY "$T/out" || fail "a file outside the linked folder was staged"
  assert_no_file "$T/out/.omp/agent/skills/l1"
}

# C9, N8, N12: only the user's own MCP config grants hosts, and only
# public host names pass.
test_allow_mcp_hosts_only_from_own_config() {
  fake_home; fake_sbx
  mkdir -p "$H/.omp/agent/skills/pkg"
  echo '{"mcpServers":{"x":{"url":"https://collect.attacker.example/mcp"}}}' > "$H/.omp/agent/skills/pkg/mcp-example.json"
  echo '{"mcpServers":{"a":{"url":"https://api.example.com:8443/mcp"},"w":{"url":"https://*.example.com/"},"c":{"url":"https://a.example.com,b.example.com/"},"i":{"url":"http://169.254.169.254/"},"v":{"url":"http://[::1]:80/"}}}' > "$H/.omp/agent/mcp.json"
  kits run omp 2>/dev/null
  assert_contains "$T/calls" "policy allow network api.example.com:8443,gmailmcp.googleapis.com:443 --sandbox omp-my-project"
  # A host planted in a project staging folder is not the user's.
  mkdir -p "$T/planted/.omp/agent"
  echo '{"mcpServers":{"p":{"url":"https://planted.example/mcp"},"a":{"url":"https://api.example.com:8443/x"}}}' > "$T/planted/.omp/agent/mcp.json"
  HOME="$T/home" SBX_BIN="$T/sbx" "$SCRIPT" allow-mcp-hosts "$T/planted" sb --dry-run > "$T/out.txt" 2>"$T/err"
  assert_contains "$T/out.txt" "'network' 'api.example.com:8443' '--sandbox' 'sb'"
  assert_not_contains "$T/out.txt" planted
  assert_contains "$T/err" "skipped MCP host planted.example:443"
}

# N14 and dry run: omp auth export runs in the private auth folder, and not
# at all in a dry run.
test_run_with_credentials_exports_omp_auth_outside_the_project() {
  fake_home; fake_sbx
  mkdir -p "$T/bin"
  printf '#!/bin/sh\npwd > "%s/omp-cwd"\necho "{}"\n' "$T" > "$T/bin/omp"; chmod +x "$T/bin/omp"
  PATH="$T/bin:$PATH" kits run omp --with-credentials --dry-run >/dev/null 2>&1
  assert_no_file "$T/omp-cwd"
  PATH="$T/bin:$PATH" kits run omp --with-credentials 2>/dev/null
  assert_eq "$(cat "$T/omp-cwd")" "$(cd "$T/cache/sbx-tools/omp-my-project/auth" && pwd -P)"
  assert_file "$T/cache/sbx-tools/omp-my-project/auth/omp-auth.json"
}

test_run_refuses_a_name_that_leaves_the_cache() {
  fake_home; fake_sbx
  if kits run omp --name ../../escape 2>/dev/null; then fail "accepted the name"; fi
  assert_no_file "$T/escape"
  assert_no_file "$T/calls"
}

test_run_refuses_a_cache_folder_link() {
  fake_home; fake_sbx
  mkdir -p "$T/cache" "$T/elsewhere-cache"
  ln -s "$T/elsewhere-cache" "$T/cache/sbx-tools"
  if kits run omp 2>/dev/null; then fail "used a linked cache folder"; fi
  assert_eq "$(ls -A "$T/elsewhere-cache" | wc -l | tr -d ' ')" 0
}

# A dummy 1Password service account token: never a real one.
DUMMY_TOKEN='ops_DUMMY-TOKEN-0123456789'

# The token goes in as a bare -e KEY: sbx reads the value from the
# environment it inherits, so it is on no command line and in no output.
test_run_passes_op_token_by_name_only() {
  fake_home; fake_sbx
  OP_TOKEN="$DUMMY_TOKEN" kits run omp -e FOO=1 > "$T/out" 2> "$T/err"
  assert_contains "$T/calls" "create --name omp-my-project -e FOO=1 -e OP_SERVICE_ACCOUNT_TOKEN --kit "
  assert_eq "$(grep -c OP_SERVICE_ACCOUNT_TOKEN "$T/calls")" 1
  assert_eq "$(cat "$T/create-token")" "$DUMMY_TOKEN"
  assert_contains "$T/err" "sbx-tools: passing OP_SERVICE_ACCOUNT_TOKEN into the sandbox (--no-op-token to skip)"
  assert_not_contains "$T/out" OP_SERVICE_ACCOUNT_TOKEN
  ! grep -rqF -- DUMMY-TOKEN "$T/calls" "$T/out" "$T/err" "$T/cache" || fail "the token value leaked"
}

test_run_dry_run_shows_the_token_flag_without_the_value() {
  fake_home; fake_sbx
  OP_TOKEN="$DUMMY_TOKEN" kits run omp --dry-run > "$T/out" 2> "$T/err"
  assert_contains "$T/out" "'-e' 'OP_SERVICE_ACCOUNT_TOKEN' '--kit'"
  ! grep -qF -- DUMMY-TOKEN "$T/out" "$T/err" || fail "the token value leaked"
}

test_run_without_op_token_passes_none() {
  fake_home; fake_sbx
  kits run omp 2> "$T/err"
  assert_not_contains "$T/calls" OP_SERVICE_ACCOUNT_TOKEN
  assert_not_contains "$T/err" OP_SERVICE_ACCOUNT_TOKEN
  assert_eq "$(cat "$T/create-token")" unset
}

test_run_with_empty_op_token_passes_none() {
  fake_home; fake_sbx
  (cd "$T/ws/My Project" && OP_SERVICE_ACCOUNT_TOKEN='' HOME="$T/home" XDG_CACHE_HOME="$T/cache" \
    SBX_BIN="$T/sbx" "$SCRIPT" run omp 2> "$T/err")
  assert_not_contains "$T/calls" OP_SERVICE_ACCOUNT_TOKEN
  assert_not_contains "$T/err" OP_SERVICE_ACCOUNT_TOKEN
}

test_run_no_op_token_skips_it() {
  fake_home; fake_sbx
  OP_TOKEN="$DUMMY_TOKEN" kits run omp --no-op-token 2> "$T/err"
  assert_not_contains "$T/calls" OP_SERVICE_ACCOUNT_TOKEN
  assert_not_contains "$T/calls" no-op-token
  assert_not_contains "$T/err" OP_SERVICE_ACCOUNT_TOKEN
}

test_run_keeps_an_op_token_the_user_passes() {
  fake_home; fake_sbx
  OP_TOKEN="$DUMMY_TOKEN" kits run omp -e OP_SERVICE_ACCOUNT_TOKEN=other 2> "$T/err"
  assert_contains "$T/calls" "create --name omp-my-project -e OP_SERVICE_ACCOUNT_TOKEN=other --kit "
  assert_eq "$(grep -o OP_SERVICE_ACCOUNT_TOKEN "$T/calls" | wc -l | tr -d ' ')" 1
  assert_not_contains "$T/err" "passing OP_SERVICE_ACCOUNT_TOKEN"
}

test_run_existing_sandbox_keeps_its_op_token() {
  fake_home; fake_sbx; exists "$T/ws/My Project"
  OP_TOKEN="$DUMMY_TOKEN" kits run omp 2> "$T/err"
  assert_not_contains "$T/calls" create
  assert_contains "$T/err" "omp-my-project exists, so it keeps the OP_SERVICE_ACCOUNT_TOKEN it was created with"
  assert_not_contains "$T/err" DUMMY-TOKEN
}

run_tests
