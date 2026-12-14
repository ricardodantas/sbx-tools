#!/usr/bin/env bash
# Tests for `sbx-tools mcp`, the host-side delegation server, over stdio
# with a fake sbx.
source "$(dirname "$0")/lib.sh"
SCRIPT="${SBX_TOOLS:-$ROOT/cli/target/debug/sbx-tools}"

setup() {
  mkdir -p "$T/home/.omp/agent" "$T/roots/allowed/proj" "$T/roots/other"
  echo 'theme: dark' > "$T/home/.omp/agent/config.yml"
  # calls: one line per run, words joined; argv: each argument in [] so a
  # test can tell one argument from several. A sandbox exists while
  # $T/sandboxes/NAME holds its workspace: create writes it (the second
  # positional; every create flag here takes a value), inspect prints it.
  # An executable $T/exec-hook stands in for what `sbx exec` runs;
  # $T/inspect-hook runs before each inspect.
  cat > "$T/sbx" <<SH
#!/bin/sh
printf '%s\n' "\$*" >> "$T/calls"
for a in "\$@"; do printf '[%s]' "\$a"; done >> "$T/argv"
echo >> "$T/argv"
[ "\$1" = exec ] && [ -x "$T/exec-hook" ] && exec "$T/exec-hook" "\$@"
[ "\$1" = inspect ] && [ -x "$T/inspect-hook" ] && "$T/inspect-hook"
case "\$1" in
  inspect) [ -f "$T/sandboxes/\$2" ] || exit 1
    jq -cn --rawfile w "$T/sandboxes/\$2" '{workspace:\$w}' ;;
  create) shift; n=; ws=; pos=0
    while [ \$# -gt 0 ]; do
      case "\$1" in
        --name) n=\$2; shift 2; continue ;;
        -*) shift 2; continue ;;
      esac
      pos=\$((pos + 1)); [ \$pos = 2 ] && ws=\$1; shift
    done
    mkdir -p "$T/sandboxes"; printf '%s' "\$ws" > "$T/sandboxes/\$n" ;;
  rm) rm -f "$T/sandboxes/\$3" ;;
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

# exec_hook BODY: what the delegated agent does (a sh script body).
exec_hook() { printf '#!/bin/sh\n%s\n' "$1" > "$T/exec-hook"; chmod +x "$T/exec-hook"; }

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
  mcp "$init" "$(call 2 delegate '{"agent":"codex","task":"t"}')" "$(result 3 dlg-codex-codex)" > /dev/null
  rm "$T/calls"
  # The sandbox exists now, for the same folder: it is not created again.
  mcp "$init" "$(call 2 delegate '{"agent":"codex","task":"t"}')" "$(result 3 dlg-codex-codex)" > "$T/out"
  assert_eq "$(jq -s -r '.[2].result.isError' "$T/out")" false
  assert_not_contains "$T/calls" "create"
  assert_contains "$T/calls" "exec -w"
}

# Folders whose names map to the same sandbox name: the task must not run in
# the sandbox of the other folder, and the reply must not name that folder.
test_delegate_refuses_a_sandbox_made_for_another_folder() {
  setup
  mkdir -p "$T/sandboxes"
  for agent in omp codex; do
    printf '%s' "$T/roots/other" > "$T/sandboxes/dlg-$agent-proj"
    mcp "$init" "$(call 2 delegate "$(with_ws "$agent" t "$T/roots/allowed/proj")")" > "$T/out"
    assert_eq "$(jq -s -r '.[1].result.isError' "$T/out")" true "$agent isError"
    assert_contains "$T/out" "sandbox dlg-$agent-proj already exists for another folder"
    assert_contains "$T/out" "sbx rm dlg-$agent-proj"
    assert_not_contains "$T/out" "roots/other"
  done
  assert_not_contains "$T/calls" create
  assert_not_contains "$T/calls" exec
}

# The workspace is swapped for a symlink to a folder outside the roots after
# it was checked: no sandbox is made for it.
test_workspace_swapped_after_the_check_is_refused() {
  setup
  for agent in omp codex; do
    rm -rf "$T/roots/allowed/proj"; mkdir -p "$T/roots/allowed/proj"
    printf '#!/bin/sh\nmv "%s" "%s.real"; ln -s "%s" "%s"; rm "$0"\n' \
      "$T/roots/allowed/proj" "$T/roots/allowed/proj-$agent" "$T/roots/other" "$T/roots/allowed/proj" \
      > "$T/inspect-hook"
    chmod +x "$T/inspect-hook"
    mcp "$init" "$(call 2 delegate "$(with_ws "$agent" t "$T/roots/allowed/proj")")" "$(result 3 "dlg-$agent-proj")" > "$T/out"
    assert_eq "$(jq -s -r '.[2].result.isError' "$T/out")" true "$agent isError"
    assert_contains "$T/out" "changed after it was checked"
    rm "$T/roots/allowed/proj"
  done
  assert_not_contains "$T/calls" create
  assert_not_contains "$T/calls" exec
}

# Every refused workspace gets the same answer, whatever is there on the host.
test_workspace_refusals_look_the_same() {
  setup
  mkdir -p "$T/outside/dir" "$T/roots/allowed/lnk-parent"
  echo x > "$T/outside/file"
  ln -s "$T/outside/dir" "$T/roots/allowed/escape"
  ln -s loop1 "$T/outside/loop2"; ln -s loop2 "$T/outside/loop1"
  mkdir -p "$T/roots/allowed/..:$T"
  for ws in "$T/outside/missing" "$T/outside/file" "$T/outside/dir" "$T/outside/loop1" \
            "$T/roots/allowed/escape" "$T/roots/allowed/../other" "relative/proj" \
            "$T/roots/allowed/..:$T"; do
    mcp "$init" "$(call 2 delegate "$(with_ws omp t "$ws")")" > "$T/out"
    assert_eq "$(jq -s -r '.[1].result.content[0].text' "$T/out")" \
      "$ws is not a folder inside the allowed folders (give an absolute path, without ':')" "$ws"
  done
  [ ! -f "$T/calls" ] || fail "sbx was called"
}

# One registration doesn't list or remove what another one started.
test_list_and_remove_only_this_registrations_sandboxes() {
  setup
  mcp "$init" "$(call 2 delegate "$(with_ws omp t "$T/roots/allowed/proj")")" "$(result 3 dlg-omp-proj)" > /dev/null
  printf '%s\n' "$init" "$(call 2 list_delegations '{}')" "$(call 3 remove_delegation '{"name":"dlg-omp-proj"}')" \
    | HOME="$T/home" XDG_CACHE_HOME="$T/cache" SBX_BIN="$T/sbx" "$SCRIPT" mcp --allow-root "$T/roots/other" \
      2>/dev/null > "$T/out"
  assert_eq "$(jq -s -r '.[1].result.content[0].text' "$T/out")" "No delegations yet."
  assert_contains "$T/out" "dlg-omp-proj is not a sandbox this server started"
  assert_not_contains "$T/calls" "rm -f"
  # The registration that started it still can.
  mcp "$init" "$(call 2 remove_delegation '{"name":"dlg-omp-proj"}')" > "$T/out"
  assert_contains "$T/out" "Removed dlg-omp-proj."
}

test_remove_forgets_a_sandbox_the_user_already_removed() {
  setup
  mcp "$init" "$(call 2 delegate '{"agent":"agy","task":"t"}')" "$(result 3 dlg-agy-agy)" > /dev/null
  rm "$T/sandboxes/dlg-agy-agy"
  sed -i.bak 's/  rm) rm -f .*/  rm) exit 1 ;;/' "$T/sbx"
  mcp "$init" "$(call 2 remove_delegation '{"name":"dlg-agy-agy"}')" "$(call 3 list_delegations '{}')" > "$T/out"
  assert_contains "$T/out" "Removed dlg-agy-agy."
  assert_contains "$T/out" "No delegations yet."
}

test_running_tasks_are_capped() {
  setup
  exec_hook 'sleep 3; echo done'
  reqs=("$init")
  for i in 1 2 3 4 5; do
    mkdir -p "$T/roots/allowed/p$i"
    reqs+=("$(call $((i + 1)) delegate "$(with_ws codex t "$T/roots/allowed/p$i")")")
  done
  mcp "${reqs[@]}" > "$T/out"
  assert_eq "$(jq -s -r 'map(select(.id==6))[0].result.content[0].text' "$T/out")" \
    "4 delegated tasks are already running; wait for one with delegation_result"
  assert_not_contains "$T/calls" "create --name dlg-codex-p5"
}

test_sandboxes_are_capped() {
  setup
  mkdir -p "$T/cache/sbx-tools/delegations"
  ws="$(cd "$T/roots/allowed" && pwd -P)"
  jq -n --arg w "$ws" '[range(12)] | map({key: "dlg-omp-p\(.)", value: {agent: "omp", workspace: "\($w)/p\(.)"}}) | from_entries' \
    > "$T/cache/sbx-tools/delegations/delegations.json"
  mcp "$init" "$(call 2 delegate "$(with_ws omp t "$T/roots/allowed/proj")")" > "$T/out"
  assert_contains "$T/out" "this server already has 12 delegated sandboxes; remove one with remove_delegation first"
  [ ! -f "$T/calls" ] || assert_not_contains "$T/calls" create
}

# The answer keeps the end of a long output; the log keeps all of it.
test_long_output_keeps_the_end() {
  setup
  exec_hook 'head -c 3000000 /dev/zero | tr "\\0" x; echo; echo THE END'
  mcp "$init" "$(call 2 delegate '{"agent":"codex","task":"t"}')" "$(result 3 dlg-codex-codex)" > "$T/out"
  answer="$(jq -s -r '.[2].result.content[0].text' "$T/out")"
  assert_eq "${answer##*$'\n'}" "THE END"
  case "$answer" in "[cut; this is the end of the answer"*) ;; *) fail "no cut note" ;; esac
  [ "${#answer}" -lt 100300 ] || fail "answer is ${#answer} long"
  [ "$(wc -c < "$T/cache/sbx-tools/delegations/dlg-codex-codex.log")" -gt 3000000 ] || fail "log is short"
}

# --rex: the pane sees no terminal control sequences, and stops following
# the log when the run ends. The fake rex runs the pane command itself.
test_rex_pane_is_terminal_safe_and_stops() {
  setup
  mkdir -p "$T/bin"
  cat > "$T/bin/rex" <<SH
#!/bin/sh
while [ "\$1" != -- ]; do shift; done; shift
( "\$@" > "$T/pane"; touch "$T/pane.ended" ) > /dev/null 2>&1 &
SH
  chmod +x "$T/bin/rex"
  exec_hook 'printf "a\033]52;c;eA==\007b\033[2Jc\302\233d\304\233e\tf\n"; printf "err\033[31m\n" >&2'
  printf '%s\n' "$init" "$(call 2 delegate '{"agent":"codex","task":"t"}')" "$(result 3 dlg-codex-codex)" \
    | PATH="$T/bin:$PATH" HOME="$T/home" XDG_CACHE_HOME="$T/cache" SBX_BIN="$T/sbx" "$SCRIPT" mcp --rex \
      2>/dev/null > "$T/out"
  for _ in 1 2 3 4 5 6 7 8 9 10; do [ -f "$T/pane.ended" ] && break; sleep 1; done
  assert_file "$T/pane.ended"
  # The caller gets the output as it was; the pane gets it without controls.
  assert_eq "$(jq -s -r '.[2].result.content[0].text' "$T/out" | od -c | head -n 1 | tr -s ' ')" \
    "$(printf 'a\033]52;c;eA==\007b\033[2Jc\302\233d\304\233e\tf' | od -c | head -n 1 | tr -s ' ')"
  assert_contains "$T/pane" "$(printf 'a]52;c;eA==b[2Jcd\304\233e\tf')"
  assert_contains "$T/pane" "err[31m"
  if LC_ALL=C grep -q "$(printf '[\001-\010\013-\037\177]')" "$T/pane"; then fail "control byte in the pane"; fi
  if LC_ALL=C grep -q "$(printf '\302[\200-\237]')" "$T/pane"; then fail "C1 control in the pane"; fi
}

# Stdio limits: a bad line gets an error and the server keeps answering.
test_bad_lines_get_errors_and_the_server_goes_on() {
  setup
  big="$(head -c 5000000 /dev/zero | tr '\0' x)"
  printf '%s\n\377\376\n%s\n{"jsonrpc":"2.0","id":9,"method":"ping"}\n' "$init" "$big" \
    | HOME="$T/home" XDG_CACHE_HOME="$T/cache" SBX_BIN="$T/sbx" "$SCRIPT" mcp 2>/dev/null > "$T/out"
  assert_contains "$T/out" "parse error: invalid UTF-8"
  assert_contains "$T/out" "request too large"
  assert_eq "$(jq -s -c 'map(select(.id==9))[0].result' "$T/out")" "{}"
}

test_too_many_waiting_calls_get_a_busy_error() {
  setup
  exec_hook 'sleep 3; echo done'
  reqs=("$init" "$(call 2 delegate '{"agent":"codex","task":"t"}')")
  for i in $(seq 3 19); do reqs+=("$(result "$i" dlg-codex-codex)"); done
  reqs+=('{"jsonrpc":"2.0","id":99,"method":"ping"}')
  mcp "${reqs[@]}" > "$T/out"
  assert_eq "$(jq -s '[.[] | select(.error.message? // "" | startswith("server busy"))] | length' "$T/out")" 1
  assert_eq "$(jq -s '[.[] | select(.result.content[0].text? == "done")] | length' "$T/out")" 16
  assert_eq "$(jq -s -c 'map(select(.id==99))[0].result' "$T/out")" "{}"
}

# A run still going when the caller goes away is stopped.
test_server_exit_stops_running_tasks() {
  setup
  exec_hook "echo \$\$ > '$T/exec.pid'; exec sleep 30"
  mcp "$init" "$(call 2 delegate '{"agent":"codex","task":"t"}')" "$(call 3 delegation_result '{"name":"dlg-codex-codex","wait_seconds":2}')" > /dev/null
  pid="$(cat "$T/exec.pid")"
  sleep 1
  if kill -0 "$pid" 2>/dev/null; then kill "$pid"; fail "sbx exec still runs"; fi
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
  assert_contains "$T/out" "is not a folder inside the allowed folders"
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
