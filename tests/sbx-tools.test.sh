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
  echo '{"oauthAccount":{"emailAddress":"x@example.com"},"mcpServers":{"remote":{"type":"http","url":"https://mcp.example.org/mcp","headers":{"Authorization":"Bearer SECRET"}},"local":{"command":"/Users/me/bin/x"},"docs":{"command":"npx","args":["-y","docs-mcp"]},"self":{"command":"sbx-tools","args":["mcp"]},"mcp-gateway":{"type":"http","url":"http://gw"}}}' > "$H/.claude.json"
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
# `exec [-i] NAME CMD...` runs CMD here, with $T/sb as the sandbox's home
# and the sandbox's staging folder as /run/host-config (none when
# $T/no-mount is there: a sandbox sbx-tools didn't make). `mcp inspect`
# prints $T/sbx-mcp when there is one (a registration), else fails.
fake_sbx() {
  cat > "$T/sbx" <<SH
#!/bin/sh
printf '%s\n' "\$*" >> "$T/calls"
[ "\$1" = inspect ] && { [ -f "$T/exists" ] || exit 1; cat "$T/exists"; exit 0; }
[ "\$1 \$2" = "mcp inspect" ] && { [ -f "$T/sbx-mcp" ] || exit 1; cat "$T/sbx-mcp"; exit 0; }
if [ "\$1" = exec ]; then
  shift; [ "\$1" = -i ] && shift
  n="\$1"; shift
  if [ -f "$T/no-mount" ]; then SBX_HOST_CONFIG="$T/none"; else SBX_HOST_CONFIG="$T/cache/sbx-tools/\$n/config"; fi
  mkdir -p "$T/sb"
  HOME="$T/sb" SBX_HOST_CONFIG="\$SBX_HOST_CONFIG" exec "\$@"
fi
exit 0
SH
  chmod +x "$T/sbx"
}

# OP_TOKEN: the OP_SERVICE_ACCOUNT_TOKEN sbx-tools runs with (unset when
# empty, whatever the environment running the tests has). sbx-tools must
# never pass it into a sandbox.
OP_TOKEN=
# DELEGATE: SBX_TOOLS_DELEGATE for the run. Off unless a test turns it on,
# so the other tests see sbx create and re-attach as they were; the
# delegation tests below set it to 1, its default.
DELEGATE=0
kits() {
  (cd "$T/ws/My Project" && env -u OP_SERVICE_ACCOUNT_TOKEN ${OP_TOKEN:+OP_SERVICE_ACCOUNT_TOKEN="$OP_TOKEN"} \
    SBX_TOOLS_DELEGATE="$DELEGATE" \
    HOME="$T/home" XDG_CACHE_HOME="$T/cache" SBX_BIN="$T/sbx" "$SCRIPT" "$@")
}

# Delegation on by default (plan Phase 1): each sandbox gets its own
# registration, sbx-tools-<sandbox>, in its static MCP set.
test_run_registers_the_sandboxs_own_delegation_server() {
  fake_home; fake_sbx; DELEGATE=1
  kits run claude --static-mcp notion
  c="$T/calls"
  assert_contains "$c" "mcp inspect sbx-tools-claude-my-project --json"
  assert_contains "$c" "mcp add sbx-tools-claude-my-project --command $SCRIPT --args mcp,--caller,claude-my-project"
  # The user's own set first, then the sandbox's server.
  assert_contains "$c" "create --name claude-my-project --static-mcp notion --static-mcp sbx-tools-claude-my-project --skills off "
  # mcp add comes before create, which checks the names.
  [ "$(grep -n 'mcp add' "$c" | cut -d: -f1)" -lt "$(grep -n '^create' "$c" | cut -d: -f1)" ] || fail "mcp add after create"
}

# --live (plan Phase 7.0) is sbx-tools' own flag: never passed to sbx
# create; an agent without a live path says so, and without a terminal (no
# chat) the agent starts as usual.
test_live_is_parsed_and_explained() {
  fake_home; fake_sbx
  kits run omp --live 2> "$T/err"
  assert_not_contains "$T/calls" "--live"
  assert_contains "$T/err" "--live: omp has no live path; questions from other agents are typed into its chat"
  : > "$T/calls"
  SBX_TOOLS_LIVE=1 kits run codex 2> "$T/err"
  assert_not_contains "$T/calls" "--live"
  assert_contains "$T/err" "--live needs the chat (a terminal, without --no-chat); starting as usual"
  # The start command is the usual one.
  assert_contains "$T/calls" "run --name codex-my-project"
  assert_not_contains "$T/calls" "--bg"
}

# --ask goes into the sandbox's own registration, not sbx create.
test_ask_goes_into_the_registration() {
  fake_home; fake_sbx; DELEGATE=1
  kits run claude --ask codex-api
  assert_contains "$T/calls" "mcp add sbx-tools-claude-my-project --command $SCRIPT --args mcp,--caller,claude-my-project,--allow-sandbox,codex-api"
  assert_not_contains "$T/calls" "create --name claude-my-project --ask"
  kits run claude --ask dlg-x 2> "$T/err" && fail "a dlg- name was accepted"
  assert_contains "$T/err" "--ask dlg-x: names starting with dlg- are the sandboxes this server creates itself"
}

# --rex stays accepted so old scripts keep working: it changes nothing and
# says so once on stderr.
test_run_rex_is_ignored_with_a_note() {
  fake_home; fake_sbx; DELEGATE=1
  kits run claude --rex --cpus 2 > "$T/out" 2> "$T/err"
  assert_eq "$(grep '^mcp add' "$T/calls")" \
    "mcp add sbx-tools-claude-my-project --command $SCRIPT --args mcp,--caller,claude-my-project"
  assert_contains "$T/calls" "create --name claude-my-project --cpus 2 "
  assert_contains "$T/calls" "run --name claude-my-project"
  assert_not_contains "$T/calls" "--rex"
  assert_eq "$(grep -c -- '--rex' "$T/err")" 1
  assert_contains "$T/err" "--rex is ignored"
  assert_contains "$T/err" "https://sbxtools.dev/docs/guides/rex-kit/"
  assert_not_contains "$T/out" "--rex"
}

# A sandbox whose registration has --rex from before: attaching leaves the
# registration alone, with --rex or without. --ask registers it again,
# without --rex.
test_run_reattach_with_a_rex_registration() {
  fake_home; fake_sbx; DELEGATE=1
  jq -cn --arg w "$T/ws/My Project" '{workspace:$w, mcp_servers:["sbx-tools-claude-my-project"]}' > "$T/exists"
  echo '{"name":"sbx-tools-claude-my-project","type":"local","command":["/x/sbx-tools","mcp","--caller","claude-my-project","--rex"]}' > "$T/sbx-mcp"
  kits run claude 2> "$T/err"
  kits run claude --rex 2> "$T/err"
  assert_not_contains "$T/calls" "mcp add"
  assert_not_contains "$T/calls" "mcp load"
  assert_not_contains "$T/err" "sbx create flags"
  kits run claude --ask codex-api 2> "$T/err"
  assert_eq "$(grep '^mcp add' "$T/calls")" \
    "mcp add sbx-tools-claude-my-project --command $SCRIPT --args mcp,--caller,claude-my-project,--allow-sandbox,codex-api"
}

test_run_keeps_a_registration_that_already_works() {
  fake_home; fake_sbx; DELEGATE=1
  # `sbx mcp inspect` reports the same arguments: nothing to register.
  cat > "$T/sbx-mcp" <<'J'
{"name":"sbx-tools-omp-my-project","type":"local","command":["/x/sbx-tools","mcp","--caller","omp-my-project"]}
J
  kits run omp
  assert_not_contains "$T/calls" "mcp add"
  assert_contains "$T/calls" "--static-mcp sbx-tools-omp-my-project"
}

test_run_opt_outs_leave_delegation_out() {
  fake_home; fake_sbx
  for how in "--no-delegate" "SBX_TOOLS_DELEGATE=0" "--static-mcp none" "shell"; do
    rm -f "$T/calls"; DELEGATE=1; agent=claude; flags=()
    case "$how" in
      --no-delegate) flags=(--no-delegate) ;;
      SBX_TOOLS_DELEGATE=0) DELEGATE=0 ;;
      "--static-mcp none") flags=(--static-mcp none) ;;
      shell) agent=shell ;;
    esac
    kits run "$agent" ${flags[@]+"${flags[@]}"}
    assert_not_contains "$T/calls" "mcp add"
    assert_not_contains "$T/calls" "--static-mcp sbx-tools-"
    assert_not_contains "$T/calls" "mcp load"
    assert_contains "$T/calls" "create --name $agent-my-project"
  done
  # --no-delegate is sbx-tools' own flag, never passed to sbx create.
  assert_not_contains "$T/calls" "--no-delegate"
}

test_run_reattach_loads_the_registration_once() {
  fake_home; fake_sbx; DELEGATE=1
  exists "$T/ws/My Project"
  kits run claude 2> "$T/err"
  assert_contains "$T/calls" "mcp add sbx-tools-claude-my-project --command $SCRIPT --args mcp,--caller,claude-my-project"
  assert_contains "$T/calls" "mcp load sbx-tools-claude-my-project --sandbox claude-my-project"
  assert_not_contains "$T/calls" "create "
  assert_contains "$T/err" "delegation: loaded sbx-tools-claude-my-project into claude-my-project"
  # Loaded already (sbx inspect lists it): nothing more.
  rm -f "$T/calls"
  jq -cn --arg w "$T/ws/My Project" '{workspace:$w, mcp_servers:["sbx-tools-claude-my-project"]}' > "$T/exists"
  kits run claude 2> "$T/err"
  assert_not_contains "$T/calls" "mcp "
  assert_not_contains "$T/err" "delegation"
}

test_run_dry_run_prints_the_registration() {
  fake_home; fake_sbx; DELEGATE=1
  kits run omp --dry-run > "$T/out"
  assert_contains "$T/out" "'mcp' 'add' 'sbx-tools-omp-my-project' '--command' '$SCRIPT' '--args' 'mcp,--caller,omp-my-project'"
  assert_contains "$T/out" "'--static-mcp' 'sbx-tools-omp-my-project'"
  assert_not_contains "$T/calls" "mcp add"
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

test_stage_claude_keeps_the_mcp_servers_a_sandbox_can_run() {
  fake_home
  HOME="$T/home" "$SCRIPT" stage claude "$T/out" 2> "$T/err"
  f="$T/out/.sbx-tools/mcp/claude.json"
  assert_eq "$(jq -c '.mcpServers|keys' "$f")" '["docs","remote"]'
  assert_eq "$(jq -c '.mcpServers.docs' "$f")" '{"args":["-y","docs-mcp"],"command":"npx"}'
  assert_not_contains "$f" SECRET
  assert_not_contains "$f" emailAddress
  assert_no_file "$T/out/.claude/settings.json"
  assert_contains "$T/err" ".claude.json: left out MCP server local: it runs /Users/me/bin/x, which the sandbox doesn't have"
  assert_contains "$T/err" "sbx mcp add local --command /Users/me/bin/x --args ..."
  assert_contains "$T/err" "left out MCP server self: it runs sbx-tools"
  assert_contains "$T/err" "left out MCP server mcp-gateway: that name is sbx's own MCP gateway"
}

# A host whose skills live in ~/.agents/skills, with relative links to
# them from the agents' own folders (the owner's layout), plus the state
# that must never leave the host.
skills_home() {
  fake_home
  mkdir -p "$H/.agents/skills/shared/scripts" "$H/.claude/skills/own" "$H/.claude/agents" \
           "$H/.claude/plugins/p" "$H/.codex/skills" "$H/.codex/agents"
  echo '# shared' > "$H/.agents/skills/shared/SKILL.md"
  echo 'echo hi' > "$H/.agents/skills/shared/scripts/run.sh"
  ln -s ../../.agents/skills/shared "$H/.claude/skills/shared"
  ln -s ../../.agents/skills/shared "$H/.codex/skills/shared"
  echo '# own' > "$H/.claude/skills/own/SKILL.md"
  echo '# reviewer' > "$H/.claude/agents/reviewer.md"
  echo 'name = "r"' > "$H/.codex/agents/r.toml"
  echo plugin > "$H/.claude/plugins/p/x.js"
  echo db > "$H/.claude/state.db"
  echo '{"token":"DUMMY-CRED"}' > "$H/.claude/.credentials.json"
  echo h > "$H/.claude/history.jsonl"
  echo '# host rules' > "$H/.claude/CLAUDE.md"
}

test_stage_claude_copies_skills_through_links_and_subagents() {
  skills_home
  HOME="$T/home" "$SCRIPT" stage claude "$T/out" 2>/dev/null
  o="$T/out/.claude"
  assert_file "$o/skills/shared/SKILL.md"
  assert_file "$o/skills/shared/scripts/run.sh"
  [ ! -L "$o/skills/shared" ] || fail "skill staged as a link"
  assert_file "$o/skills/own/SKILL.md"
  assert_file "$o/agents/reviewer.md"
  assert_no_file "$o/settings.json"
  assert_no_file "$o/plugins"
  assert_no_file "$o/state.db"
  assert_no_file "$o/.credentials.json"
  assert_no_file "$o/history.jsonl"
  assert_no_file "$T/out/.agents"
  # Rules come only with --sync rules (plan step 5).
  assert_no_file "$o/rules"
  assert_no_file "$o/CLAUDE.md"
}

# codex reads ~/.agents/skills and ~/.codex/skills: a skill both hold
# (one links to the other) is staged once, in .agents/skills.
test_stage_codex_stages_a_linked_skill_once() {
  skills_home
  HOME="$T/home" "$SCRIPT" stage codex "$T/out" 2>/dev/null
  assert_file "$T/out/.agents/skills/shared/SKILL.md"
  assert_no_file "$T/out/.codex/skills/shared"
  assert_file "$T/out/.codex/agents/r.toml"
  assert_no_file "$T/out/.claude"
}

test_stage_shell_brings_nothing_and_says_why() {
  fake_home
  HOME="$T/home" "$SCRIPT" stage shell "$T/out" 2> "$T/err"
  assert_eq "$(ls -A "$T/out" | sort | tr '\n' ' ')" ".gitignore .sbx-meta "
  assert_contains "$T/err" "shell: nothing to stage"
}

test_run_dry_run_reports_staged_totals() {
  skills_home; fake_sbx
  kits run claude --dry-run > "$T/out" 2> "$T/err"
  assert_contains "$T/err" "dry run: staged "
  assert_contains "$T/err" "one stage may copy 20000 files and folders and 256 MiB"
}

# The claude-acp template: claude's config and the same copy and merge as
# sbx's claude, but from this project's image (F25).
test_run_claude_acp_uses_the_template_image_and_claudes_config() {
  fake_home; fake_sbx
  mkdir -p "$T/sb"
  echo '{"mcpServers":{"sbx-gateway":{"type":"http","url":"http://gw/mcp"}}}' > "$T/sb/.claude.json"
  kits run claude-acp
  c="$T/calls"
  assert_contains "$c" "create --name claude-acp-my-project --skills off --kit ghcr.io/ricardodantas/sbx-tools/mise:1 ghcr.io/ricardodantas/sbx-tools/claude-acp:1 . "
  assert_contains "$c" "exec claude-acp-my-project sh -c"
  assert_eq "$(jq -c '.mcpServers|keys' "$T/sb/.claude.json")" '["docs","remote","sbx-gateway"]'
  SBX_CLAUDE_ACP_KIT=./local-kit kits run codex-acp --name cx --dry-run > "$T/out" 2>/dev/null
  assert_contains "$T/out" "'ghcr.io/ricardodantas/sbx-tools/codex-acp:1'"
  SBX_CODEX_ACP_KIT=./local-kit kits run codex-acp --name cx2 --dry-run > "$T/out" 2>/dev/null
  assert_contains "$T/out" "'./local-kit'"
}

test_run_claude_uses_builtin_agent_and_merges_mcp() {
  fake_home; fake_sbx
  mkdir -p "$T/sb"
  echo '{"userID":"u","mcpServers":{"mcp-gateway":{"type":"http","url":"http://gw:8811/mcp"}}}' > "$T/sb/.claude.json"
  kits run claude
  c="$T/calls"
  assert_contains "$c" "create --name claude-my-project --skills off --kit ghcr.io/ricardodantas/sbx-tools/mise:1 claude . "
  assert_contains "$c" "policy allow network mcp.example.org:443 --sandbox claude-my-project"
  assert_contains "$c" "exec claude-my-project sh -c"
  assert_contains "$c" "run --name claude-my-project"
  assert_eq "$(jq -c '.mcpServers|keys' "$T/sb/.claude.json")" '["docs","mcp-gateway","remote"]'
  assert_eq "$(jq -r .userID "$T/sb/.claude.json")" u
  assert_not_contains "$T/sb/.claude.json" SECRET
}

# A host with Codex servers (TOML) and a shared skill; a sandbox whose
# config.toml sbx wrote, with its gateway and a comment.
codex_home() {
  fake_home
  mkdir -p "$H/.codex" "$H/.agents/skills/s" "$T/sb/.codex"
  echo '# s' > "$H/.agents/skills/s/SKILL.md"
  printf '[mcp_servers.n]\ncommand = "npx"\nargs = ["-y", "n-mcp"]\n[mcp_servers.r]\nurl = "https://codex-mcp.example.com/mcp"\n' > "$H/.codex/config.toml"
  printf '# sbx wrote this\nmodel_provider = "sandboxd"\n\n[mcp_servers.mcp-gateway]\nurl = "http://gw:8811/mcp"\nrequired = true\n' > "$T/sb/.codex/config.toml"
}

test_run_codex_mounts_copies_merges_and_allows() {
  codex_home; fake_sbx
  kits run codex 2> "$T/err"
  c="$T/calls" f="$T/sb/.codex/config.toml"
  assert_contains "$c" "create --name codex-my-project --skills off --kit ghcr.io/ricardodantas/sbx-tools/mise:1 codex . $T/cache/sbx-tools/codex-my-project/config:/run/host-config:ro"
  assert_contains "$c" "policy allow network codex-mcp.example.com:443 --sandbox codex-my-project"
  assert_contains "$c" "exec codex-my-project sh -c"
  assert_contains "$c" "exec -i codex-my-project sh -c"
  assert_file "$T/sb/.agents/skills/s/SKILL.md"
  assert_contains "$f" "# sbx wrote this"
  assert_contains "$f" "[mcp_servers.mcp-gateway]"
  assert_contains "$f" "[mcp_servers.r]"
  assert_contains "$f" "[mcp_servers.n]"
  assert_eq "$(cat "$T/sb/.sbx-tools/mcp-codex.json")" '["n","r"]'
  assert_contains "$c" "run --name codex-my-project"

  # The next run, after the host dropped a server and the skill.
  printf '[mcp_servers.n]\ncommand = "npx"\nargs = ["-y", "n-mcp"]\n' > "$H/.codex/config.toml"
  rm -r "$H/.agents/skills/s"
  exists "$T/ws/My Project"
  kits run codex 2> "$T/err"
  assert_not_contains "$f" "[mcp_servers.r]"
  assert_contains "$f" "[mcp_servers.n]"
  assert_contains "$f" "[mcp_servers.mcp-gateway]"
  assert_no_file "$T/sb/.agents/skills/s"
}

test_run_codex_sync_none_mounts_an_empty_folder_and_execs_nothing() {
  codex_home; fake_sbx
  kits run codex --sync none
  c="$T/calls"
  assert_contains "$c" "codex . $T/cache/sbx-tools/codex-my-project/config:/run/host-config:ro"
  assert_not_contains "$c" "exec "
  assert_not_contains "$c" "--skills off"
  assert_eq "$(ls -A "$T/cache/sbx-tools/codex-my-project/config" | wc -l | tr -d ' ')" 0
}

test_run_sync_list_from_the_environment() {
  codex_home; fake_sbx
  SBX_TOOLS_SYNC=mcp kits run codex
  assert_not_contains "$T/calls" "--skills off"
  assert_no_file "$T/sb/.agents/skills/s"
  assert_contains "$T/sb/.codex/config.toml" "[mcp_servers.n]"
  rc=0; SBX_TOOLS_SYNC=settings kits run codex 2> "$T/err" || rc=$?
  assert_eq "$rc" 2
  assert_contains "$T/err" 'SBX_TOOLS_SYNC=settings: --sync: unknown part "settings"'
}

test_run_your_own_skills_flag_wins() {
  codex_home; fake_sbx
  kits run codex --skills readonly
  assert_contains "$T/calls" "create --name codex-my-project --skills readonly --kit"
  assert_not_contains "$T/calls" "--skills off"
}

test_run_a_sandbox_without_the_mount_gets_the_sbx_rm_note() {
  codex_home; fake_sbx; exists "$T/ws/My Project"; touch "$T/no-mount"
  kits run codex 2> "$T/err"
  assert_eq "$(grep -c . "$T/err")" 1 "lines on stderr"
  assert_contains "$T/err" "codex-my-project was not made by sbx-tools, so your config can't reach it; to fix: sbx rm codex-my-project, then sbx-tools run codex"
  assert_contains "$T/calls" "run --name codex-my-project"
}

test_run_dry_run_shows_the_sync_without_running_it() {
  codex_home; fake_sbx
  kits run codex --dry-run > "$T/out" 2>/dev/null
  assert_contains "$T/out" "'exec' 'codex-my-project' 'sh' '-c' '<copy your config into the sandbox>'"
  assert_contains "$T/out" "'<merge your MCP servers into ~/.codex/config.toml>'"
  assert_no_file "$T/sb/.codex/config.toml.sbx-tmp"
  assert_not_contains "$T/calls" "exec "
}

test_run_shell_gets_mise_but_no_config() {
  fake_home; fake_sbx
  OP_TOKEN="$DUMMY_TOKEN" kits run shell 2> "$T/err"
  c="$T/calls"
  assert_contains "$c" "create --name shell-my-project --kit ghcr.io/ricardodantas/sbx-tools/mise:1 shell ."
  assert_not_contains "$c" host-config
  assert_not_contains "$c" "exec "
  assert_no_file "$T/cache/sbx-tools/shell-my-project"
}

test_run_rejects_unknown_agents_and_credentials_for_others() {
  fake_home; fake_sbx
  rc=0; kits run nope 2> "$T/err" || rc=$?
  assert_eq "$rc" 2 "exit code for an unknown agent"
  assert_contains "$T/err" "unknown agent 'nope'"
  rc=0; kits run codex --with-credentials 2> "$T/err" || rc=$?
  assert_eq "$rc" 2 "exit code for codex --with-credentials"
  assert_contains "$T/err" "--with-credentials works with omp, agy, claude-acp and claude only"
  assert_no_file "$T/calls"
}

test_run_claude_with_credentials_keeps_headers() {
  fake_home; fake_sbx
  kits run claude --with-credentials
  a="$T/cache/sbx-tools/claude-my-project/auth"
  assert_contains "$a/.sbx-tools/mcp/claude.json" SECRET
  assert_eq "$(jq -c '.mcpServers|keys' "$a/.sbx-tools/mcp/claude.json")" '["docs","remote"]'
  # agy's sign-ins are agy's: a claude sandbox doesn't get them.
  assert_no_file "$a/.gemini"
}

# Every agent with config to bring goes through sbx-tools (decision 1);
# shell, other commands and `command sbx` stay sbx's.
test_shell_init_routes_every_agent_but_shell() {
  fake_home
  mkdir -p "$T/bin"
  printf '#!/bin/sh\necho "kits $*"\n' > "$T/bin/sbx-tools"
  printf '#!/bin/sh\necho "real $*"\n' > "$T/bin/sbx"
  chmod +x "$T/bin/sbx-tools" "$T/bin/sbx"
  for sh in bash zsh; do
    command -v "$sh" >/dev/null || continue
    out="$(PATH="$T/bin:$PATH" "$sh" -c "$("$SCRIPT" shell-init)"'
      sbx run omp . -- -c; sbx run claude; sbx run codex; sbx run docker-agent; sbx run shell; command sbx run codex; sbx ls')"
    assert_eq "$out" "$(printf 'kits run omp . -- -c\nkits run claude\nkits run codex\nkits run docker-agent\nreal run shell\nreal run codex\nreal ls')" "$sh"
  done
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
  f="$T/out/.sbx-tools/mcp/claude.json"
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

# Codex keeps its servers in TOML: they are staged in the shared shape, and
# their hosts pass the "your own config names it" check.
test_allow_mcp_hosts_reads_a_staged_codex_config() {
  fake_home; fake_sbx
  mkdir -p "$H/.codex"
  printf '# mine\n[mcp_servers.r]\nurl = "https://codex-mcp.example.com/mcp"\n[mcp_servers.n]\ncommand = "npx"\nargs = ["x"]\n' > "$H/.codex/config.toml"
  HOME="$T/home" "$SCRIPT" stage codex "$T/out" 2>/dev/null
  assert_eq "$(jq -c '.mcpServers|keys' "$T/out/.sbx-tools/mcp/codex.json")" '["n","r"]'
  HOME="$T/home" SBX_BIN="$T/sbx" "$SCRIPT" allow-mcp-hosts "$T/out" sb --dry-run > "$T/out.txt"
  assert_contains "$T/out.txt" "'network' 'codex-mcp.example.com:443' '--sandbox' 'sb'"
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

# sbx-tools no longer passes a 1Password token into sandboxes (API keys
# go in as sbx custom secrets, docs/secrets.md): one in its environment
# stays out of every sbx call, output and staged file.
test_run_never_passes_an_op_token() {
  fake_home; fake_sbx
  OP_TOKEN="$DUMMY_TOKEN" kits run omp -e FOO=1 > "$T/out" 2> "$T/err"
  assert_contains "$T/calls" "create --name omp-my-project -e FOO=1 --kit "
  assert_not_contains "$T/calls" OP_SERVICE_ACCOUNT_TOKEN
  assert_not_contains "$T/err" OP_SERVICE_ACCOUNT_TOKEN
  ! grep -rqF -- DUMMY-TOKEN "$T/calls" "$T/out" "$T/err" "$T/cache" || fail "the token value leaked"
}

test_run_dry_run_has_no_op_token_flag() {
  fake_home; fake_sbx
  OP_TOKEN="$DUMMY_TOKEN" kits run omp --dry-run > "$T/out" 2> "$T/err"
  assert_contains "$T/out" "'create' '--name' 'omp-my-project' '--kit'"
  assert_not_contains "$T/out" OP_SERVICE_ACCOUNT_TOKEN
}

# --no-op-token stays accepted so old scripts keep working: it changes
# nothing and says so once on stderr.
test_run_no_op_token_is_ignored_with_a_note() {
  fake_home; fake_sbx
  OP_TOKEN="$DUMMY_TOKEN" kits run omp --no-op-token > "$T/out" 2> "$T/err"
  assert_contains "$T/calls" "create --name omp-my-project --kit "
  assert_not_contains "$T/calls" no-op-token
  assert_not_contains "$T/calls" OP_SERVICE_ACCOUNT_TOKEN
  assert_eq "$(grep -c 'no longer passes a 1Password token' "$T/err")" 1
  assert_not_contains "$T/out" "1Password"
}

test_run_without_no_op_token_prints_no_note() {
  fake_home; fake_sbx
  OP_TOKEN="$DUMMY_TOKEN" kits run omp 2> "$T/err"
  assert_not_contains "$T/err" "1Password"
}

test_run_existing_sandbox_gets_no_op_token_note() {
  fake_home; fake_sbx; exists "$T/ws/My Project"
  OP_TOKEN="$DUMMY_TOKEN" kits run omp 2> "$T/err"
  assert_not_contains "$T/calls" create
  assert_not_contains "$T/err" OP_SERVICE_ACCOUNT_TOKEN
}

run_tests
