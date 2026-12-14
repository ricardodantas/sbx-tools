#!/usr/bin/env bash
# Tests for `sbx-tools mcp`, the host-side delegation server, over stdio
# with a fake sbx.
source "$(dirname "$0")/lib.sh"
SCRIPT="${SBX_TOOLS:-$ROOT/cli/target/debug/sbx-tools}"

setup() {
  mkdir -p "$T/home/.omp/agent" "$T/roots/allowed/proj" "$T/roots/other"
  echo 'theme: dark' > "$T/home/.omp/agent/config.yml"
  cat > "$T/sbx" <<SH
#!/bin/sh
printf '%s\n' "\$*" >> "$T/calls"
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
