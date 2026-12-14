#!/usr/bin/env bash
# Tests for `sbx-tools mcp`, the host-side delegation server, over stdio
# with a fake sbx.
source "$(dirname "$0")/lib.sh"
SCRIPT="${SBX_TOOLS:-$ROOT/cli/target/debug/sbx-tools}"

setup() {
  mkdir -p "$T/home/.omp/agent" "$T/roots/allowed/proj" "$T/roots/other"
  echo 'theme: dark' > "$T/home/.omp/agent/config.yml"
  # calls: one line per run, words joined; argv: each argument in [] so a
  # test can tell one argument from several.
  cat > "$T/sbx" <<SH
#!/bin/sh
printf '%s\n' "\$*" >> "$T/calls"
for a in "\$@"; do printf '[%s]' "\$a"; done >> "$T/argv"
echo >> "$T/argv"
case "\$1" in
  inspect) exit 1 ;;
  exec) echo "ANSWER: \$*" ;;
esac
exit 0
SH
  chmod +x "$T/sbx"
}

# mcp JSON-LINES...: send requests, print the responses.
mcp() {
  printf '%s\n' "$@" | HOME="$T/home" XDG_CACHE_HOME="$T/cache" SBX_BIN="$T/sbx" \
    SBX_OMP_KIT=omp-kit SBX_MISE_KIT=mise-kit \
    "$SCRIPT" mcp --allow-root "$T/roots/allowed" 2>/dev/null
}

init='{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"0"}}}'
# call ID TOOL ARGS-JSON: one tools/call request, built by jq.
call() {
  jq -cn --argjson i "$1" --arg n "$2" --argjson a "$3" \
    '{jsonrpc:"2.0",id:$i,method:"tools/call",params:{name:$n,arguments:$a}}'
}
# result ID NAME: wait for a delegation's answer.
result() { call "$1" delegation_result "{\"name\":\"$2\",\"wait_seconds\":10}"; }
# with_ws AGENT TASK WORKSPACE: delegate arguments.
with_ws() { jq -cn --arg g "$1" --arg t "$2" --arg w "$3" '{agent:$g,task:$t,workspace:$w}'; }

# exec_argv: the bracketed argv of the first `sbx exec` a delegation ran.
exec_argv() { grep '^\[exec\]' "$T/argv" | head -n 1; }
# scratch AGENT: the scratch workspace the server made for AGENT.
scratch() { (cd "$T/cache/sbx-tools/delegations/scratch/$1" && pwd -P); }

test_lists_four_tools() {
  setup
  mcp "$init" '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' > "$T/out"
  assert_eq "$(jq -s '.[1].result.tools | map(.name) | join(",")' -r "$T/out")" "delegate,delegation_result,list_delegations,remove_delegation"
  assert_eq "$(jq -s -r '.[0].result.serverInfo.name' "$T/out")" sbx-tools
}

test_delegate_runs_agent_in_its_own_sandbox() {
  setup
  ws="$(cd "$T/roots/allowed/proj" && pwd -P)"
  mcp "$init" "$(call 2 delegate "$(with_ws omp 'say hi' "$ws")")" "$(result 3 dlg-omp-proj)" > "$T/out"
  assert_eq "$(jq -s -r '.[1].result.content[0].text' "$T/out")" 'Started dlg-omp-proj. Call delegation_result with name "dlg-omp-proj" to get the answer; creating the sandbox the first time takes about a minute.'
  assert_eq "$(jq -s -r '.[2].result.isError' "$T/out")" false
  assert_contains "$T/out" "ANSWER: exec -w $ws dlg-omp-proj sbx-launch omp -p say hi"
  assert_contains "$T/calls" "create --name dlg-omp-proj --static-mcp none --kit mise-kit omp-kit $ws "
  assert_file "$T/cache/sbx-tools/dlg-omp-proj/config/.omp/agent/config.yml"
  assert_eq "$(ls -A "$T/cache/sbx-tools/dlg-omp-proj/auth" | wc -l | tr -d ' ')" 0
}

test_schema_offers_every_agent() {
  setup
  mcp "$init" '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' > "$T/out"
  assert_eq "$(jq -s -r '.[1].result.tools[0].inputSchema.properties.agent.enum | join(",")' "$T/out")" \
    "omp,agy,claude,codex,copilot,cursor,devin,docker-agent,droid,kiro,opencode"
}

# A task with spaces, quotes and shell syntax: it must reach the agent as
# one argument, untouched (no shell reads it).
TASK='-x say "hi"; rm -rf / && echo $HOME'

test_builtin_agents_run_headless_with_the_task_as_one_argument() {
  setup
  while IFS='|' read -r agent want; do
    rm -f "$T/argv" "$T/calls"
    mcp "$init" "$(call 2 delegate "$(jq -cn --arg g "$agent" --arg t "$TASK" '{agent:$g,task:$t}')")" \
        "$(result 3 "dlg-$agent-$agent")" > "$T/out"
    assert_eq "$(jq -s -r '.[2].result.isError' "$T/out")" false "$agent isError"
    ws="$(scratch "$agent")"
    assert_eq "$(exec_argv)" "[exec][-w][$ws][dlg-$agent-$agent]$want" "$agent argv"
    # sbx's agent as sbx ships it: no kit, no staging mounts.
    assert_contains "$T/calls" "create --name dlg-$agent-$agent --static-mcp none $agent $ws"
    assert_not_contains "$T/calls" "--kit"
  done <<ROWS
codex|[codex][exec][--dangerously-bypass-approvals-and-sandbox][--skip-git-repo-check][--][$TASK]
copilot|[copilot][--yolo][--no-ask-user][-s][--prompt=$TASK]
cursor|[cursor-agent][-p][--force][--trust][--output-format][text][--][$TASK]
devin|[devin][--permission-mode][dangerous][--respect-workspace-trust=false][-p][--][$TASK]
docker-agent|[docker-agent][run][default][--exec][--yolo][--last][--][$TASK]
droid|[droid][exec][--skip-permissions-unsafe][--][$TASK]
kiro|[kiro-cli][chat][--no-interactive][--trust-all-tools][--trust-workspace][--][$TASK]
opencode|[opencode][run][--auto][--][$TASK]
ROWS
}

test_claude_gets_the_sbx_tools_sandbox() {
  setup
  ws="$(cd "$T/roots/allowed/proj" && pwd -P)"
  mcp "$init" "$(call 2 delegate "$(with_ws claude "$TASK" "$ws")")" "$(result 3 dlg-claude-proj)" > "$T/out"
  assert_eq "$(jq -s -r '.[2].result.isError' "$T/out")" false
  assert_eq "$(exec_argv)" "[exec][-w][$ws][dlg-claude-proj][claude][-p][--dangerously-skip-permissions][--][$TASK]"
  # The way `sbx-tools run claude` makes it: mise kit and staging mounts.
  assert_contains "$T/calls" "create --name dlg-claude-proj --static-mcp none --kit mise-kit claude $ws $T/cache/sbx-tools/dlg-claude-proj/config:/run/host-config:ro"
}

test_builtin_agent_reuses_its_sandbox() {
  setup
  # inspect succeeds: the sandbox exists, so it is not created again.
  sed -i.bak 's/  inspect) exit 1 ;;/  inspect) exit 0 ;;/' "$T/sbx"
  mcp "$init" "$(call 2 delegate '{"agent":"codex","task":"t"}')" "$(result 3 dlg-codex-codex)" > "$T/out"
  assert_eq "$(jq -s -r '.[2].result.isError' "$T/out")" false
  assert_not_contains "$T/calls" "create"
  assert_contains "$T/calls" "exec -w"
}

test_builtin_agent_gets_the_model() {
  setup
  mcp "$init" "$(call 2 delegate '{"agent":"opencode","task":"t","model":"anthropic/claude-sonnet-5"}')" \
      "$(result 3 dlg-opencode-opencode)" > "$T/out"
  assert_contains "$T/argv" "[opencode][run][--auto][--model][anthropic/claude-sonnet-5][--][t]"
}

test_delegate_refuses_shell_and_unknown_agents() {
  setup
  mcp "$init" "$(call 2 delegate '{"agent":"shell","task":"t"}')" \
      "$(call 3 delegate '{"agent":"gemini","task":"t"}')" > "$T/out"
  assert_eq "$(jq -s -r '.[1].result.isError' "$T/out")" true
  assert_contains "$T/out" "shell is sbx's sandbox with no agent"
  assert_contains "$T/out" "agent must be one of omp, agy, claude, codex, copilot, cursor, devin, docker-agent, droid, kiro, opencode"
  [ ! -f "$T/calls" ] || assert_not_contains "$T/calls" create
}

test_failed_run_says_how_that_agent_signs_in() {
  setup
  sed -i.bak 's/  exec) echo "ANSWER: \$\*" ;;/  exec) echo "Not logged in" >\&2; exit 1 ;;/' "$T/sbx"
  mcp "$init" "$(call 2 delegate '{"agent":"kiro","task":"t"}')" "$(result 3 dlg-kiro-kiro)" > "$T/out"
  assert_eq "$(jq -s -r '.[2].result.isError' "$T/out")" true
  assert_contains "$T/out" "kiro exited with code 1 in sandbox dlg-kiro-kiro"
  assert_contains "$T/out" "Not logged in"
  assert_contains "$T/out" "sbx exec -it dlg-kiro-kiro kiro-cli login --use-device-flow"
}

test_delegate_passes_model() {
  setup
  mcp "$init" "$(call 2 delegate '{"agent":"agy","task":"t","model":"claude-sonnet-5-5-low"}')" "$(result 3 dlg-agy-agy)" > "$T/out"
  assert_eq "$(jq -s -r '.[2].result.isError' "$T/out")" false
  assert_contains "$T/calls" "sbx-launch agy --model claude-sonnet-5-5-low -p t"
}

test_delegate_without_workspace_uses_scratch() {
  setup
  mcp "$init" "$(call 2 delegate '{"agent":"agy","task":"t"}')" "$(result 3 dlg-agy-agy)" > "$T/out"
  assert_eq "$(jq -s -r '.[2].result.isError' "$T/out")" false
  assert_contains "$T/calls" "--dangerously-skip-permissions"
  assert_contains "$T/calls" "dlg-agy-agy"
}

test_delegate_refuses_workspace_outside_roots() {
  setup
  mcp "$init" "$(call 2 delegate "$(with_ws omp t "$T/roots/allowed/../other")")" > "$T/out"
  assert_eq "$(jq -s -r '.[1].result.isError' "$T/out")" true
  assert_contains "$T/out" "outside the allowed folders"
  [ ! -f "$T/calls" ] || assert_not_contains "$T/calls" create
}

test_remove_only_own_sandboxes() {
  setup
  mcp "$init" "$(call 2 delegate '{"agent":"agy","task":"t"}')" "$(result 3 dlg-agy-agy)" \
      "$(call 4 remove_delegation '{"name":"someone-elses"}')" > "$T/out"
  assert_contains "$T/out" "is not a sandbox this server started"
  assert_not_contains "$T/calls" "rm -f someone-elses"
  mcp "$init" "$(call 2 list_delegations '{}')" "$(call 3 remove_delegation '{"name":"dlg-agy-agy"}')" > "$T/out"
  assert_contains "$T/out" "dlg-agy-agy  agent=agy"
  assert_contains "$T/calls" "rm -f dlg-agy-agy"
}

test_result_reports_progress_while_running() {
  setup
  # A slow agent: the first wait returns progress, a longer one the answer.
  sed -i.bak 's/  exec) echo "ANSWER: \$\*" ;;/  exec) echo working >\&2; sleep 3; echo "ANSWER: \$*" ;;/' "$T/sbx"
  mcp "$init" "$(call 2 delegate '{"agent":"agy","task":"t"}')" \
      "$(call 3 delegation_result '{"name":"dlg-agy-agy","wait_seconds":0}')" "$(result 4 dlg-agy-agy)" > "$T/out"
  assert_contains "$T/out" "is still working"
  assert_eq "$(jq -s -r 'map(select(.id==4))[0].result.content[0].text' "$T/out")" "ANSWER: exec -w $(cd "$T/cache/sbx-tools/delegations/scratch/agy" && pwd -P) dlg-agy-agy sbx-launch agy -p t --dangerously-skip-permissions"
}

test_result_for_unknown_run_is_an_error() {
  setup
  mcp "$init" "$(result 2 nope)" > "$T/out"
  assert_contains "$T/out" "no task for nope in this session"
}

run_tests
