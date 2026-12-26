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
  # $T/inspect-hook runs before each inspect. `ls --json` prints
  # $T/ls.json (see user_sandbox), else no sandboxes.
  cat > "$T/sbx" <<SH
#!/bin/sh
printf '%s\n' "\$*" >> "$T/calls"
for a in "\$@"; do printf '[%s]' "\$a"; done >> "$T/argv"
echo >> "$T/argv"
# The config copy and MCP merge (\`exec [-i] NAME sh -c ...\`) run here,
# with \$T/sb/NAME as the sandbox's home and its staging folder mounted.
# Any other \`exec -i\` is an ACP run: tests/fake-acp-agent answers it.
if [ "\$1" = exec ]; then
  shift; i=; [ "\$1" = -i ] && { i=1; shift; }
  if [ "\$2" = sh ] && [ "\$3" = -c ]; then
    n=\$1; shift; mkdir -p "$T/sb/\$n"
    HOME="$T/sb/\$n" SBX_HOST_CONFIG="$T/cache/sbx-tools/\$n/config" exec "\$@"
  fi
  [ -n "\$i" ] && T="$T" exec "$ROOT/tests/fake-acp-agent" "\$@"
  set -- exec "\$@"
fi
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
  ls) cat "$T/ls.json" 2>/dev/null || echo '[]' ;;
  # The chat \`sbx-tools run\` opens: records each line typed into it.
  run) while IFS= read -r line; do printf '%s\n' "\$line" >> "$T/run-stdin"
         [ "\$line" = quit ] && exit 0; done ;;
  exec) echo "ANSWER: \$*" ;;
esac
exit 0
SH
  chmod +x "$T/sbx"
}

# Extra `sbx-tools mcp` flags; a test sets them for its own run.
MCP_FLAGS=()
# OP_TOKEN: the OP_SERVICE_ACCOUNT_TOKEN the server runs with (unset when
# empty, whatever the environment running the tests has). The server must
# never pass it into a sandbox.
OP_TOKEN=
# mcp JSON-LINES...: send requests, print the responses; stderr goes to
# $T/mcp-err.
mcp() {
  printf '%s\n' "$@" | env -u OP_SERVICE_ACCOUNT_TOKEN ${OP_TOKEN:+OP_SERVICE_ACCOUNT_TOKEN="$OP_TOKEN"} \
    HOME="$T/home" XDG_CACHE_HOME="$T/cache" SBX_BIN="$T/sbx" \
    SBX_OMP_KIT=omp-kit SBX_MISE_KIT=mise-kit SBX_CLAUDE_ACP_KIT=claude-acp-kit SBX_CODEX_ACP_KIT=codex-acp-kit \
    "$SCRIPT" mcp --allow-root "$T/roots/allowed" ${MCP_FLAGS[@]+"${MCP_FLAGS[@]}"} 2>>"$T/mcp-err"
}

# user_sandbox NAME AGENT STATUS WORKSPACE...: what `sbx ls --json` shows for
# one sandbox the user made (the shape sbx 0.56 prints).
user_sandbox() {
  local n="$1" a="$2" st="$3"; shift 3
  jq -n --arg n "$n" --arg a "$a" --arg s "$st" \
    '[{name:$n,id:"x",agent:$a,status:$s,workspaces:$ARGS.positional,mounts:[]}]' --args "$@" > "$T/ls.json"
}
# in_box SANDBOX ARGS-JSON: delegate ARGS with sandbox set.
in_box() { jq -cn --arg b "$1" --argjson a "$2" '$a + {sandbox:$b}'; }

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

# exec_argv: the bracketed argv of the first `sbx exec` a delegation ran
# (`exec -i -w` over ACP, `exec -w` headless; not the config copy).
exec_argv() { grep -E '^\[exec\](\[-i\])?\[-w\]' "$T/argv" | head -n 1; }
# prompts: the task text of each session/prompt the fake ACP agent got.
prompts() { jq -r 'select(.method == "session/prompt") | .params.prompt[0].text' "$T/acp-in"; }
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
  exec_hook 'sleep 1; echo "ANSWER: $*"'
  mcp "$init" "$(call 2 delegate "$(with_ws omp 'say hi' "$ws" | jq -c '. + {wait_seconds: 0}')")" "$(result 3 dlg-omp-proj)" > "$T/out"
  assert_eq "$(jq -s -r 'map(select(.id==2))[0].result.content[0].text' "$T/out")" 'Started dlg-omp-proj. Call delegation_result with name "dlg-omp-proj" to get the answer; creating the sandbox the first time takes about a minute.'
  assert_eq "$(jq -s -r 'map(select(.id==3))[0].result.isError' "$T/out")" false
  assert_contains "$T/out" "ANSWER: exec -w $ws dlg-omp-proj sbx-launch omp acp -- say hi"
  assert_contains "$T/calls" "create --name dlg-omp-proj --static-mcp none --kit mise-kit omp-kit $ws "
  assert_file "$T/cache/sbx-tools/dlg-omp-proj/config/.omp/agent/config.yml"
  assert_eq "$(ls -A "$T/cache/sbx-tools/dlg-omp-proj/auth" | wc -l | tr -d ' ')" 0
}

# DL5: delegate waits (30 seconds by default) and answers a short task in
# one call; a longer one still returns the run's name.
test_delegate_answers_a_fast_task_in_one_call() {
  setup
  ws="$(cd "$T/roots/allowed/proj" && pwd -P)"
  mcp "$init" "$(call 2 delegate "$(with_ws omp 'say hi' "$ws")")" > "$T/out"
  assert_eq "$(jq -s -r '.[1].result.content[0].text' "$T/out")" "ANSWER: say hi"
}

test_delegate_returns_the_name_when_the_task_takes_longer() {
  setup
  exec_hook 'sleep 4; echo late'
  ws="$(cd "$T/roots/allowed/proj" && pwd -P)"
  mcp "$init" "$(call 2 delegate "$(with_ws omp t "$ws" | jq -c '. + {wait_seconds: 1}')")" "$(result 3 dlg-omp-proj)" > "$T/out"
  assert_contains "$T/out" 'Started dlg-omp-proj. Call delegation_result'
  assert_eq "$(jq -s -r 'map(select(.id==3))[0].result.content[0].text' "$T/out")" late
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

# Agents whose ACP command was checked run it (DL17): `sbx exec -i -w`, the
# ACP command, and the task only in session/prompt, never on a command line.
test_acp_agents_get_the_task_over_acp() {
  setup
  while IFS='|' read -r agent kit want; do
    rm -f "$T/argv" "$T/calls" "$T/acp-in"
    mcp "$init" "$(call 2 delegate "$(jq -cn --arg g "$agent" --arg t "$TASK" '{agent:$g,task:$t}')")" > "$T/out"
    assert_eq "$(jq -s -r '.[1].result.content[0].text' "$T/out")" "ANSWER: $TASK" "$agent answer"
    ws="$(scratch "$agent")"
    assert_eq "$(exec_argv)" "[exec][-i][-w][$ws][dlg-$agent-$agent]$want" "$agent argv"
    assert_not_contains "$T/argv" "$TASK"
    assert_eq "$(prompts)" "$TASK" "$agent prompt"
    assert_eq "$(jq -r 'select(.method == "session/new") | .params.cwd' "$T/acp-in")" "$ws" "$agent cwd"
    assert_contains "$T/calls" "--kit mise-kit $kit $ws "
    # A dlg- sandbox approves tool use: the approve-all mode is picked.
    assert_eq "$(jq -r 'select(.method == "session/set_mode") | .params.modeId' "$T/acp-in")" bypassPermissions
  done <<ROWS
omp|omp-kit|[sbx-launch][omp][acp]
agy|ghcr.io/ricardodantas/sbx-tools/agy:1|[sbx-launch][agy][acp]
claude|claude-acp-kit|[claude-agent-acp]
codex|codex-acp-kit|[codex-acp]
copilot|copilot|[copilot][--acp][--stdio]
ROWS
}

test_builtin_agents_run_headless_with_the_task_as_one_argument() {
  setup
  while IFS='|' read -r agent want; do
    rm -f "$T/argv" "$T/calls"
    mcp "$init" "$(call 2 delegate "$(jq -cn --arg g "$agent" --arg t "$TASK" '{agent:$g,task:$t}')")" \
        "$(result 3 "dlg-$agent-$agent")" > "$T/out"
    assert_eq "$(jq -s -r '.[2].result.isError' "$T/out")" false "$agent isError"
    ws="$(scratch "$agent")"
    assert_eq "$(exec_argv)" "[exec][-w][$ws][dlg-$agent-$agent]$want" "$agent argv"
    # The way `sbx-tools run AGENT` makes it: mise kit and staging mounts.
    assert_contains "$T/calls" "create --name dlg-$agent-$agent --static-mcp none "
    assert_contains "$T/calls" "--kit mise-kit $agent $ws $T/cache/sbx-tools/dlg-$agent-$agent/config:/run/host-config:ro"
  done <<ROWS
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
  assert_eq "$(exec_argv)" "[exec][-i][-w][$ws][dlg-claude-proj][claude-agent-acp]"
  # The way `sbx-tools run claude-acp` makes it: the template, the mise kit
  # and staging mounts.
  assert_contains "$T/calls" "create --name dlg-claude-proj --static-mcp none --skills off --kit mise-kit claude-acp-kit $ws $T/cache/sbx-tools/dlg-claude-proj/config:/run/host-config:ro"
}

# --- Open chats (plan Phase 6) -------------------------------------------

# The caller claude-proj and a codex chat, codex-proj, both on
# $T/roots/allowed/proj, as `sbx ls --json` shows them.
two_sandboxes() {
  ws="$(cd "$T/roots/allowed/proj" && pwd -P)"
  jq -n --arg w "$ws" '[{name:"claude-proj",agent:"claude",status:"running",workspaces:[$w]},
                        {name:"codex-proj",agent:"codex-acp",status:"running",workspaces:[$w]}]' > "$T/ls.json"
}

# open_chat [AGENT [FLAGS...]]: `sbx-tools run AGENT` (default codex) in the
# project, its relay in test mode, armed (the user pressed Enter once); its
# stdin is fd 4, its registry $CHAT.
open_chat() {
  local agent="${1:-codex}"
  [ $# -gt 0 ] && shift
  CHAT="$T/cache/sbx-tools/chats/$agent-proj.json"
  mkfifo "$T/chat-in"
  (cd "$T/roots/allowed/proj" && env SBX_TOOLS_CHAT_TEST=1 SBX_TOOLS_DELEGATE=1 HOME="$T/home" \
     XDG_CACHE_HOME="$T/cache" SBX_BIN="$T/sbx" SBX_CODEX_ACP_KIT=codex-acp-kit SBX_MISE_KIT=mise-kit \
     "$SCRIPT" run "$agent" "$@" < "$T/chat-in" > "$T/chat-out" 2> "$T/chat-err" || true; : > "$T/chat-done") &
  exec 4> "$T/chat-in"
  # A failed assert ends the test early: stop the relay and close the
  # asking server's input, so neither outlives it.
  trap stop_chat EXIT
  local i
  for ((i = 0; i < 100; i++)); do [ -f "$CHAT" ] && break; sleep 0.1; done
  [ -f "$CHAT" ] || fail "no chat registry: $(cat "$T/chat-err")"
  printf '\r' >&4
}
stop_chat() {
  local p
  exec 4>&- 5>&-
  p="$(jq -r .pid "$CHAT" 2>/dev/null || true)"
  [ -z "$p" ] || kill "$p" 2>/dev/null || true
}

# answer_when_asked CHAT-SANDBOX ANSWER [FILE...]: in the background, wait
# for an ask id in FILEs under $T (default: what the fake sbx ran, argv, and
# what the chat read, run-stdin), then answer it as that sandbox's own
# server.
answer_when_asked() {
  local who="$1" what="$2"; shift 2
  local files=("${@:-argv run-stdin}")
  read -r -a files <<< "${files[*]}"
  (local i id=
   for ((i = 0; i < 150; i++)); do
     id="$(cd "$T" && cat "${files[@]}" 2>/dev/null | sed -n 's/.*asks (id \([0-9a-f]*\)):.*/\1/p' | head -n 1)"
     [ -n "$id" ] && break; sleep 0.1
   done
   as "$who" "$init" "$(call 2 answer_delegation "$(jq -cn --arg i "$id" --arg a "$what" '{id:$i,answer:$a}')")" > "$T/b-out") &
  ANSWERER=$!
}

# --live (plan Phase 7): codex gets the question with `codex queue` on its
# open thread, the message one argument, sanitised; the relay types nothing.
test_live_codex_queues_the_question_on_its_thread() {
  setup; two_sandboxes
  t=019b2c3d-4e5f-7a8b-9c0d-1e2f3a4b5c6d
  mkdir -p "$T/sb/codex-proj/.codex/sessions/2026/12/16"
  : > "$T/sb/codex-proj/.codex/sessions/2026/12/16/rollout-2026-12-16T21-00-00-$t.jsonl"
  open_chat codex --live
  assert_eq "$(jq -r .path "$CHAT")" codex
  answer_when_asked codex-proj 4
  as claude-proj "$init" "$(call 2 delegate '{"agent":"codex","task":"what is\u001b[31m 2+2\u0007","wait_seconds":0}')" \
    "$(result 3 codex-proj)" > "$T/out"
  wait "$ANSWERER"
  assert_eq "$(jq -s -r 'map(select(.id==3))[0].result.content[0].text' "$T/out")" "codex answered in its chat in codex-proj:
4"
  assert_contains "$T/argv" "[exec][-w][$ws][codex-proj][codex][queue][--thread][$t][--message][[sbx-tools] claude-proj asks (id "
  assert_contains "$T/argv" "what is[31m 2+2"
  ! grep -q $'\x1b' "$T/argv" || fail "ESC reached codex queue"
  ! grep -q $'\x07' "$T/argv" || fail "BEL reached codex queue"
  assert_contains "$T/argv" "[--resume]"
  assert_contains "$T/cache/sbx-tools/delegations/codex-proj.log" "delivered through codex's own path (--live)"
  [ "$(cat "$T/run-stdin" 2>/dev/null)" = "" ] || fail "the relay typed it too: $(cat "$T/run-stdin")"
  close_chat
}

test_a_failed_live_delivery_falls_back_to_the_relay() {
  setup; two_sandboxes
  mkdir -p "$T/sb/codex-proj/.codex/sessions/2026/12/16"
  : > "$T/sb/codex-proj/.codex/sessions/2026/12/16/rollout-2026-12-16T21-00-00-019b2c3d-4e5f-7a8b-9c0d-1e2f3a4b5c6d.jsonl"
  exec_hook 'case "$*" in *"codex queue"*) echo "thread not loaded" >&2; exit 1 ;; *) echo "ANSWER: $*" ;; esac'
  open_chat codex --live
  answer_when_asked codex-proj 4 run-stdin
  as claude-proj "$init" "$(call 2 delegate '{"agent":"codex","task":"t","wait_seconds":0}')" \
    "$(result 3 codex-proj)" > "$T/out"
  wait "$ANSWERER"
  assert_contains "$T/out" "codex answered in its chat in codex-proj"
  assert_contains "$T/run-stdin" "claude-proj asks (id "
  assert_contains "$T/cache/sbx-tools/delegations/codex-proj.log" "codex path failed (codex queue failed: thread not loaded); typing it into the chat instead"
  close_chat
}

# claude --live: the chat attaches to a background session; a question
# joins it with `claude --resume SESSION MESSAGE` on a pseudo-terminal.
test_live_claude_attaches_to_a_background_session() {
  setup; two_sandboxes
  exec_hook 'case "$*" in
  *"claude --bg"*) echo "backgrounded · 3d7019fa" ;;
  *"claude agents --json --all"*) echo "[{\"id\":\"3d7019fa\",\"sessionId\":\"3d7019fa-a2cd-4937-8409-c343928b30d1\",\"status\":\"idle\",\"state\":\"done\"}]" ;;
  *) echo "ANSWER: $*" ;;
esac'
  open_chat claude --live
  assert_eq "$(jq -r '.path + " " + .session' "$CHAT")" "claude 3d7019fa-a2cd-4937-8409-c343928b30d1"
  assert_contains "$T/calls" "run --name claude-proj -- attach 3d7019fa"
  assert_contains "$T/argv" "[exec][-w][$ws][claude-proj][claude][--bg]"
  answer_when_asked claude-proj 42
  as codex-proj "$init" "$(call 2 delegate '{"agent":"claude","task":"6 x 7?","wait_seconds":0}')" \
    "$(result 3 claude-proj)" > "$T/out"
  wait "$ANSWERER"
  assert_contains "$T/out" "claude answered in its chat in claude-proj:"
  assert_contains "$T/argv" "[exec][-t][-w][$ws][claude-proj][claude][--resume][3d7019fa-a2cd-4937-8409-c343928b30d1][[sbx-tools] codex-proj asks (id "
  close_chat
}
close_chat() {
  printf 'quit\r' >&4
  local i
  for ((i = 0; i < 100; i++)); do [ -f "$T/chat-done" ] && break; sleep 0.1; done
  exec 4>&-
}

# as CALLER JSON-LINES...: a `--caller CALLER` server, one request batch;
# AS_FLAGS adds server flags.
AS_FLAGS=()
as() {
  local c="$1"; shift
  printf '%s\n' "$@" | env HOME="$T/home" XDG_CACHE_HOME="$T/cache" SBX_BIN="$T/sbx" \
    SBX_MISE_KIT=mise-kit SBX_CODEX_ACP_KIT=codex-acp-kit SBX_CLAUDE_ACP_KIT=claude-acp-kit \
    "$SCRIPT" mcp --caller "$c" ${AS_FLAGS[@]+"${AS_FLAGS[@]}"} 2>>"$T/mcp-err"
}

# Phase 8 (DL11): with --rex on the caller's server, mode chat with no open
# chat opens one for the user in a Rex tab. The fake rex records its argv
# and, like Rex, runs the command after `--` (the relay in test mode, its
# input the FIFO on fd 6).
test_mode_chat_opens_a_chat_in_a_rex_tab_on_a_mac() {
  setup; two_sandboxes
  mkdir -p "$T/bin"; mkfifo "$T/tab-in"
  cat > "$T/bin/rex" <<SH
#!/bin/bash
printf '%s\n' "\$*" >> "$T/rex-calls"
while [ \$# -gt 0 ] && [ "\$1" != -- ]; do shift; done
shift
(cd / && SBX_TOOLS_CHAT_TEST=1 SBX_TOOLS_DELEGATE=1 "\$@" < "$T/tab-in" > "$T/tab-out" 2> "$T/tab-err"; : > "$T/tab-done") > /dev/null 2>&1 &
exit 0
SH
  chmod +x "$T/bin/rex"
  exec 6<> "$T/tab-in"
  CHAT="$T/cache/sbx-tools/chats/codex-proj.json"
  trap 'exec 6>&-; stop_chat' EXIT
  AS_FLAGS=(--rex)
  if [ "$(uname -s)" != Darwin ]; then
    PATH="$T/bin:$PATH" as claude-proj "$init" "$(call 2 delegate '{"agent":"codex","task":"t","mode":"chat"}')" > "$T/out"
    assert_contains "$T/out" "no chat of codex that this agent may ask is open"
    [ ! -e "$T/rex-calls" ] || fail "rex ran on $(uname -s)"
    return 0
  fi
  ( for ((i = 0; i < 200; i++)); do [ -f "$CHAT" ] && break; sleep 0.1; done
    printf '\r' > "$T/tab-in" ) &
  answer_when_asked codex-proj 4 run-stdin
  PATH="$T/bin:$PATH" as claude-proj "$init" "$(call 2 delegate '{"agent":"codex","task":"what is 2+2","mode":"chat","wait_seconds":0}')" \
    "$(call 3 delegation_result '{"name":"codex-proj","wait_seconds":40}')" > "$T/out"
  wait "$ANSWERER"
  assert_eq "$(jq -s -r 'map(select(.id==2))[0].result.content[0].text' "$T/out")" \
    'Opening a codex chat for the user in a Rex tab (codex-proj, in the sbx-tools session); the question is typed there once the chat is ready and the user has pressed Enter in it once. Call delegation_result with name "codex-proj" to get the answer.'
  assert_contains "$T/out" "codex answered in its chat in codex-proj:"
  assert_eq "$(head -n 1 "$T/rex-calls")" "window new -s sbx-tools --focus=false --shell=none codex-proj -- $SCRIPT run codex $ws"
  assert_not_contains "$T/rex-calls" "send"
  assert_not_contains "$T/rex-calls" "capture"
  printf 'quit\r' > "$T/tab-in"
}

test_a_question_goes_to_the_open_chat_and_its_answer_comes_back() {
  setup; two_sandboxes; open_chat
  assert_eq "$(jq -r '.answers' "$T/cache/sbx-tools/chats/codex-proj.json")" true
  # The asking server stays up: requests go in through a FIFO.
  mkfifo "$T/a-in"
  (env HOME="$T/home" XDG_CACHE_HOME="$T/cache" SBX_BIN="$T/sbx" SBX_MISE_KIT=mise-kit \
     SBX_CODEX_ACP_KIT=codex-acp-kit "$SCRIPT" mcp --caller claude-proj < "$T/a-in" > "$T/a-out" 2>>"$T/mcp-err"; : > "$T/a-done") &
  exec 5> "$T/a-in"
  printf '%s\n' "$init" '{"jsonrpc":"2.0","id":9,"method":"tools/list"}' \
    "$(call 2 delegate '{"agent":"codex","task":"what is 2+2","wait_seconds":0}')" >&5
  local i id=
  for ((i = 0; i < 150; i++)); do
    id="$(sed -n 's/.*claude-proj asks (id \([0-9a-f]*\)):.*/\1/p' "$T/run-stdin" 2>/dev/null | head -n 1)"
    [ -n "$id" ] && break; sleep 0.1
  done
  [ -n "$id" ] || fail "the question never reached the chat"
  for ((i = 0; i < 50; i++)); do grep -q 'answer_delegation tool' "$T/run-stdin" && break; sleep 0.1; done
  assert_contains "$T/run-stdin" "what is 2+2"
  assert_contains "$T/run-stdin" "call the answer_delegation tool with id \"$id\""
  # The caller's server has answer_delegation too (it is a chat's server).
  assert_eq "$(jq -s -r 'map(select(.id==9))[0].result.tools | map(.name) | join(",")' "$T/a-out")" \
    "delegate,delegation_result,list_delegations,remove_delegation,answer_delegation"
  # Only the chat it was asked to may answer, once.
  ans() { jq -cn --arg i "$id" --arg a "$1" '{id:$i,answer:$a}'; }
  as claude-proj "$init" "$(call 2 answer_delegation "$(ans 5)")" > "$T/wrong"
  assert_contains "$T/wrong" "was not asked to this chat"
  as codex-proj "$init" "$(call 2 answer_delegation "$(ans 4)")" "$(call 3 answer_delegation "$(ans again)")" > "$T/b-out"
  assert_eq "$(jq -s -r 'map(select(.id==2))[0].result.content[0].text' "$T/b-out")" "Sent your answer to claude-proj."
  assert_contains "$T/b-out" "answered already"
  printf '%s\n' "$(result 3 codex-proj)" "$(call 4 list_delegations '{}')" >&5
  exec 5>&-
  for ((i = 0; i < 100; i++)); do [ -f "$T/a-done" ] && break; sleep 0.1; done
  assert_eq "$(jq -s -r 'map(select(.id==2))[0].result.content[0].text' "$T/a-out")" \
    'Sent the question to the open codex chat in codex-proj, where the user sees it; codex answers there. Call delegation_result with name "codex-proj" to get the answer.'
  assert_eq "$(jq -s -r 'map(select(.id==3))[0].result.content[0].text' "$T/a-out")" "codex answered in its chat in codex-proj:
4"
  assert_contains "$T/a-out" "codex-proj  open chat of codex"
  assert_contains "$T/cache/sbx-tools/delegations/codex-proj.log" "delivered"
  # No dlg- sandbox was made, and nothing ran over ACP.
  assert_not_contains "$T/calls" "create --name dlg-"
  [ ! -e "$T/acp-in" ] || fail "an ACP run happened"
  close_chat
}

test_without_an_open_chat_it_runs_headless_and_says_how_to_follow() {
  setup; two_sandboxes
  as claude-proj "$init" "$(call 2 delegate '{"agent":"codex","task":"t"}')" \
    "$(call 3 delegate '{"agent":"codex","task":"t","mode":"chat"}')" \
    "$(call 4 delegate '{"agent":"docker-agent","task":"t"}')" > "$T/out"
  jq -s -r 'map(select(.id==2))[0].result.content[0].text' "$T/out" > "$T/a2"
  assert_contains "$T/a2" "ANSWER: t"
  assert_contains "$T/a2" "(No codex chat is open on this project, so it ran in dlg-codex-proj. To follow the next question in a chat, the user can open \`sbx run codex\` in $ws.)"
  assert_eq "$(jq -s -r 'map(select(.id==3))[0].result.content[0].text' "$T/out")" \
    "no chat of codex that this agent may ask is open; the user can open one with \`sbx run codex\` in $ws (chats on the same project may be asked), or leave out mode to run it in a sandbox of its own"
  # docker-agent has no chat: headless, and no hint about one.
  jq -s -r 'map(select(.id==4))[0].result.content[0].text' "$T/out" > "$T/a4"
  assert_contains "$T/a4" "ANSWER: exec -w $ws dlg-docker-agent-proj docker-agent run"
  assert_not_contains "$T/a4" "chat is open"
}

test_mode_headless_skips_an_open_chat() {
  setup; two_sandboxes; open_chat
  as claude-proj "$init" "$(call 2 delegate '{"agent":"codex","task":"t","mode":"headless"}')" > "$T/out"
  assert_contains "$T/out" "ANSWER: t"
  assert_contains "$T/calls" "create --name dlg-codex-proj"
  [ ! -e "$T/run-stdin" ] || [ "$(cat "$T/run-stdin")" = "" ] || fail "typed into the chat: $(cat "$T/run-stdin")"
  # "scratch" (no files needed) still goes to the chat; a model doesn't.
  as claude-proj "$init" "$(call 2 delegate '{"agent":"codex","task":"t","workspace":"scratch","wait_seconds":0}')" \
    "$(call 3 delegate '{"agent":"codex","task":"t","model":"gpt-6","mode":"chat"}')" > "$T/out"
  assert_contains "$T/out" "Sent the question to the open codex chat in codex-proj"
  assert_contains "$T/out" "an open chat works with its own model"
  close_chat
}

# --- ACP runs (plan Phase 4) ---------------------------------------------

acp_mode() { echo "$1" > "$T/acp-mode"; }
log_of() { cat "$T/cache/sbx-tools/delegations/$1.log"; }

# The transcript (DL21): the task, tool lines, the answer as text, the stop
# reason; the raw JSON-RPC beside it.
test_acp_run_writes_a_transcript_and_a_raw_log() {
  setup
  mcp "$init" "$(call 2 delegate '{"agent":"omp","task":"what is 17 x 23"}')" > "$T/out"
  assert_eq "$(jq -s -r '.[1].result.content[0].text' "$T/out")" "ANSWER: what is 17 x 23"
  log_of dlg-omp-omp > "$T/log"
  assert_contains "$T/log" "task: what is 17 x 23"
  assert_contains "$T/log" "> tool: Read files [completed]"
  assert_contains "$T/log" "ANSWER: what is 17 x 23"
  assert_contains "$T/log" "stop: end_turn"
  raw="$T/cache/sbx-tools/delegations/dlg-omp-omp.acp.jsonl"
  assert_eq "$(jq -r '.out.method // empty' "$raw" | head -n 4 | tr '\n' ' ')" "initialize session/new session/set_mode session/prompt "
}

# A full message replaces the chunks before it.
test_acp_snapshot_replaces_chunks() {
  setup; acp_mode snapshot
  mcp "$init" "$(call 2 delegate '{"agent":"copilot","task":"t"}')" > "$T/out"
  assert_eq "$(jq -s -r '.[1].result.content[0].text' "$T/out")" "ANSWER: t"
}

# DL18: a permission request is approved in a dlg- sandbox, denied (and
# listed in the answer) in the user's own sandbox.
test_acp_permissions_follow_the_sandbox() {
  setup; acp_mode permission
  mcp "$init" "$(call 2 delegate '{"agent":"omp","task":"t"}')" > "$T/out"
  assert_eq "$(cat "$T/acp-perm")" ok
  assert_eq "$(jq -s -r '.[1].result.content[0].text' "$T/out")" "ANSWER: t"
  assert_contains "$T/cache/sbx-tools/delegations/dlg-omp-omp.log" "> permission: run \`npm install\` -> allowed"
  rm -f "$T/acp-perm" "$T/acp-in"
  user_sandbox my-box omp running "$T/elsewhere/proj"
  MCP_FLAGS=(--allow-sandbox my-box)
  mcp "$init" "$(call 2 delegate '{"sandbox":"my-box","task":"t"}')" > "$T/out"
  assert_eq "$(cat "$T/acp-perm")" no
  jq -s -r '.[1].result.content[0].text' "$T/out" > "$T/answer"
  assert_contains "$T/answer" "Denied permission requests"
  assert_contains "$T/answer" "omp asked to run \`npm install\`; denied"
  # The user's own sandbox keeps its own mode: no approve-all mode is set.
  assert_not_contains "$T/acp-in" session/set_mode
}

# No fs or terminal capability: an agent's request for a host file is
# refused with "method not found".
test_acp_file_requests_are_refused() {
  setup; acp_mode fs
  mcp "$init" "$(call 2 delegate '{"agent":"omp","task":"t"}')" > "$T/out"
  assert_eq "$(cat "$T/acp-fs")" -32601
  assert_eq "$(jq -s -r '.[1].result.isError' "$T/out")" false
  assert_eq "$(jq -r 'select(.method == "initialize") | .params.clientCapabilities | [.fs.readTextFile, .terminal] | @csv' "$T/acp-in")" "false,false"
}

test_acp_initialize_error_says_how_to_sign_in() {
  setup; acp_mode init-error
  mcp "$init" "$(call 2 delegate '{"agent":"copilot","task":"t"}')" > "$T/out"
  assert_eq "$(jq -s -r '.[1].result.isError' "$T/out")" true
  assert_contains "$T/out" "initialize failed: Authentication required"
  assert_contains "$T/out" "sbx secret set github --command 'gh auth token'"
}

test_acp_garbage_ends_the_run_with_the_raw_log() {
  setup; acp_mode garbage
  mcp "$init" "$(call 2 delegate '{"agent":"agy","task":"t"}')" > "$T/out"
  assert_eq "$(jq -s -r '.[1].result.isError' "$T/out")" true
  assert_contains "$T/out" "a line that isn't JSON: Please sign in at https://example.com/device"
  assert_contains "$T/out" "session/prompt"
}

# A hang: at the time limit the turn is cancelled, then the exec killed.
test_acp_hang_is_cancelled_then_killed() {
  setup; acp_mode hang
  SBX_TOOLS_TEST_TIMEOUT_SECS=2 mcp "$init" "$(call 2 delegate '{"agent":"omp","task":"t"}')" > "$T/out"
  assert_eq "$(jq -s -r '.[1].result.isError' "$T/out")" true
  assert_contains "$T/out" "did not finish within"
  assert_contains "$T/out" "the turn was cancelled"
  assert_contains "$T/cache/sbx-tools/delegations/dlg-omp-omp.acp.jsonl" '"method":"session/cancel"'
}

# An ACP command that isn't there: the run says so and runs headless.
test_missing_acp_command_falls_back_to_headless() {
  setup; acp_mode exit
  mcp "$init" "$(call 2 delegate '{"agent":"omp","task":"t"}')" > "$T/out"
  assert_contains "$T/out" "ANSWER: exec -w"
  assert_contains "$T/out" "sbx-launch omp -p t"
  assert_contains "$T/cache/sbx-tools/delegations/dlg-omp-omp.log" "ACP: sbx-launch omp acp exited before it spoke ACP"
}

# follow_up (DL17): the next turn goes to the same session, kept open.
test_follow_up_reaches_the_same_session() {
  setup
  # The caller sends the follow-up once the first answer is back.
  { printf '%s\n' "$init" "$(call 2 delegate '{"agent":"codex","task":"first"}')"; sleep 3
    printf '%s\n' "$(call 3 delegate '{"follow_up":"dlg-codex-codex","task":"second"}')"; sleep 2; } \
    | env HOME="$T/home" XDG_CACHE_HOME="$T/cache" SBX_BIN="$T/sbx" SBX_MISE_KIT=mise-kit SBX_CODEX_ACP_KIT=codex-acp-kit \
      "$SCRIPT" mcp --allow-root "$T/roots/allowed" 2>>"$T/mcp-err" > "$T/out"
  assert_eq "$(jq -s -r 'map(select(.id==2))[0].result.content[0].text' "$T/out")" "ANSWER: first"
  assert_eq "$(jq -s -r 'map(select(.id==3))[0].result.content[0].text' "$T/out")" \
    "turn 2 in $(jq -r 'select(.method == "session/prompt") | .params.sessionId' "$T/acp-in" | head -n 1): ANSWER: second"
  assert_eq "$(grep -c '"method":"initialize"' "$T/acp-in")" 1
  assert_eq "$(prompts | tr '\n' ' ')" "first second "
  assert_eq "$(grep -c '^exec -i -w' "$T/calls")" 1
  assert_contains "$T/cache/sbx-tools/delegations/dlg-codex-codex.log" "--- follow-up ---"
  # A follow-up of a run that never ran, or that ran headless, is refused.
  mcp "$init" "$(call 2 delegate '{"follow_up":"dlg-x","task":"t"}')" \
      "$(call 3 delegate '{"agent":"kiro","task":"t"}')" \
      "$(call 4 delegate '{"follow_up":"dlg-kiro-kiro","task":"t"}')" > "$T/out"
  assert_contains "$T/out" "no task for dlg-x in this session"
  assert_contains "$T/out" "dlg-kiro-kiro has no ACP session to continue"
}

# A dlg-claude sandbox made from sbx's own claude image (before the
# templates) has no adapter: the task runs headless and the log says why.
test_an_old_claude_sandbox_runs_headless() {
  setup
  ws="$(cd "$T/roots/allowed/proj" && pwd -P)"
  mkdir -p "$T/sandboxes"; printf '%s' "$ws" > "$T/sandboxes/dlg-claude-proj"
  user_sandbox dlg-claude-proj claude running "$ws"
  mcp "$init" "$(call 2 delegate "$(with_ws claude t "$ws")")" > "$T/out"
  assert_eq "$(exec_argv)" "[exec][-w][$ws][dlg-claude-proj][claude][-p][--dangerously-skip-permissions][--][t]"
  assert_contains "$T/cache/sbx-tools/delegations/dlg-claude-proj.log" "sbx rm dlg-claude-proj"
}

# A delegated codex gets the user's Codex config the way `sbx-tools run
# codex` brings it: staged, mounted, copied in and its MCP servers merged
# next to sbx's gateway, before the task runs. The delegation server itself
# never comes along (no loops).
test_delegated_codex_is_staged_mounted_and_synced() {
  setup
  mkdir -p "$T/home/.codex/skills/s" "$T/sb/dlg-codex-codex/.codex"
  echo '# s' > "$T/home/.codex/skills/s/SKILL.md"
  printf '[mcp_servers.docs]\ncommand = "npx"\nargs = ["-y", "docs-mcp"]\n[mcp_servers.self]\ncommand = "sbx-tools"\nargs = ["mcp"]\n' > "$T/home/.codex/config.toml"
  printf '[mcp_servers.mcp-gateway]\nurl = "http://gw/mcp"\n' > "$T/sb/dlg-codex-codex/.codex/config.toml"
  mcp "$init" "$(call 2 delegate '{"agent":"codex","task":"t"}')" "$(result 3 dlg-codex-codex)" > "$T/out"
  assert_eq "$(jq -s -r '.[2].result.isError' "$T/out")" false
  ws="$(scratch codex)"
  assert_contains "$T/calls" "create --name dlg-codex-codex --static-mcp none --skills off --kit mise-kit codex-acp-kit $ws $T/cache/sbx-tools/dlg-codex-codex/config:/run/host-config:ro $T/cache/sbx-tools/dlg-codex-codex/auth:/run/host-auth:ro"
  assert_contains "$T/calls" "exec dlg-codex-codex sh -c"
  assert_contains "$T/calls" "exec -i dlg-codex-codex sh -c"
  f="$T/sb/dlg-codex-codex/.codex/config.toml"
  assert_file "$T/sb/dlg-codex-codex/.codex/skills/s/SKILL.md"
  assert_contains "$f" "[mcp_servers.mcp-gateway]"
  assert_contains "$f" "[mcp_servers.docs]"
  assert_not_contains "$f" "sbx-tools"
  # The sync ran before the task.
  assert_eq "$(grep -n '^exec' "$T/calls" | tail -n 1 | grep -c -- '-w')" 1 "task runs last"
}

test_builtin_agent_reuses_its_sandbox() {
  setup
  mcp "$init" "$(call 2 delegate '{"agent":"codex","task":"t"}')" "$(result 3 dlg-codex-codex)" > /dev/null
  rm "$T/calls"
  # The sandbox exists now, for the same folder: it is not created again.
  mcp "$init" "$(call 2 delegate '{"agent":"codex","task":"t"}')" "$(result 3 dlg-codex-codex)" > "$T/out"
  assert_eq "$(jq -s -r '.[2].result.isError' "$T/out")" false
  assert_not_contains "$T/calls" "create"
  assert_contains "$T/calls" "exec -i -w"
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
    "4 delegated tasks are already running on this host; wait for one with delegation_result"
  assert_not_contains "$T/calls" "create --name dlg-codex-p5"
}

# The limits hold across server processes (each sandbox has its own server
# now, plan DL4): two servers together can't run a fifth task.
test_running_tasks_are_capped_across_servers() {
  setup
  exec_hook 'sleep 6; echo done'
  for i in 1 2 3 4 5; do mkdir -p "$T/roots/allowed/p$i"; done
  # serve SECONDS REQUESTS...: a server whose stdin stays open that long.
  serve() {
    local hold="$1"; shift
    { printf '%s\n' "$@"; sleep "$hold"; } | env HOME="$T/home" XDG_CACHE_HOME="$T/cache" SBX_BIN="$T/sbx" \
      SBX_OMP_KIT=omp-kit SBX_MISE_KIT=mise-kit \
      "$SCRIPT" mcp --allow-root "$T/roots/allowed" 2>>"$T/mcp-err"
  }
  serve 8 "$init" "$(call 2 delegate "$(with_ws codex t "$T/roots/allowed/p1")")" \
    "$(call 3 delegate "$(with_ws codex t "$T/roots/allowed/p2")")" \
    "$(call 4 delegate "$(with_ws codex t "$T/roots/allowed/p3")")" > "$T/out-a" &
  sleep 2
  serve 4 "$init" "$(call 2 delegate "$(with_ws codex t "$T/roots/allowed/p4")")" \
    "$(call 3 delegate "$(with_ws codex t "$T/roots/allowed/p5")")" > "$T/out-b"
  wait
  assert_eq "$(jq -s -r 'map(select(.id==2))[0].result.isError' "$T/out-b")" false
  assert_eq "$(jq -s -r 'map(select(.id==3))[0].result.content[0].text' "$T/out-b")" \
    "4 delegated tasks are already running on this host; wait for one with delegation_result"
  assert_not_contains "$T/calls" "create --name dlg-codex-p5"
}

test_sandboxes_are_capped() {
  setup
  mkdir -p "$T/cache/sbx-tools/delegations"
  ws="$(cd "$T/roots/allowed" && pwd -P)"
  jq -n --arg w "$ws" '[range(12)] | map({key: "dlg-omp-p\(.)", value: {agent: "omp", workspace: "\($w)/p\(.)"}}) | from_entries' \
    > "$T/cache/sbx-tools/delegations/delegations.json"
  mcp "$init" "$(call 2 delegate "$(with_ws omp t "$T/roots/allowed/proj")")" > "$T/out"
  assert_contains "$T/out" "there are already 12 delegated sandboxes on this host; remove one with remove_delegation first"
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

# rex_fake: a fake `rex` in $T/bin that acts like Rex 1.0.1 for the calls
# --rex makes. $T/rex-calls gets one line per call: the words before `--`.
# Sessions are lines "ID LABEL" in $T/rex-sessions: `new` adds one (labels
# needn't be unique, as in Rex), and `window new -s S` fails with exit 3
# when S matches no session or several. A pane runs detached from rex's
# output, as a real Rex server runs it; its pid goes to $T/rex-panes. An
# executable $T/rex-hook replaces all of this.
rex_fake() {
  mkdir -p "$T/bin"
  cat > "$T/bin/rex" <<SH
#!/bin/sh
w=; for a in "\$@"; do [ "\$a" = -- ] && break; w="\$w\${w:+ }\$a"; done
printf '%s\n' "\$w" >> "$T/rex-calls"
[ -x "$T/rex-hook" ] && exec "$T/rex-hook" "\$@"
pane() {
  while [ "\$1" != -- ]; do shift; done; shift
  ( "\$@" > "$T/pane"; touch "$T/pane.ended" ) < /dev/null > /dev/null 2>&1 &
  echo \$! >> "$T/rex-panes"
}
touch "$T/rex-sessions"
case "\$1" in
  window) s=; prev=
    for a in "\$@"; do [ "\$prev" = -s ] && s=\$a; prev=\$a; done
    n=\$(awk -v s="\$s" '\$1 == s || \$2 == s' "$T/rex-sessions" | wc -l)
    [ "\$n" -eq 0 ] && { echo "Error: session target \\"\$s\\" not found" >&2; exit 3; }
    [ "\$n" -gt 1 ] && { printf 'Error: session target "%s" is ambiguous\n  %s  x\n' "\$s" "\$s" >&2; exit 3; }
    pane "\$@" ;;
  new) [ -f "$T/rex-slow-new" ] && sleep 1
    echo "session:\$(wc -l < "$T/rex-sessions" | tr -d ' ')new \$2" >> "$T/rex-sessions"
    pane "\$@" ;;
  ls) jq -Rn '{sessions: [inputs | split(" ") | {session_id: .[0], label: .[1]}]}' < "$T/rex-sessions" ;;
  *) echo "Error: unexpected call" >&2; exit 2 ;;
esac
SH
  chmod +x "$T/bin/rex"
}

# wait_pane_end: wait up to 20 seconds for the fake pane to end. It ends a
# second or two after the run (REX_PANE checks once a second); a loaded
# machine (the full suite) can take several more.
wait_pane_end() {
  local i
  for ((i = 0; i < 40; i++)); do [ -f "$T/pane.ended" ] && return 0; sleep 0.5; done
  return 0
}

# mcp_rex JSON-LINES...: like mcp, with --rex and the fake rex first on PATH.
mcp_rex() {
  printf '%s\n' "$@" | PATH="$T/bin:$PATH" HOME="$T/home" XDG_CACHE_HOME="$T/cache" SBX_BIN="$T/sbx" \
    "$SCRIPT" mcp --rex --allow-root "$T/roots/allowed" 2>/dev/null
}

# rex_line LOG: wait up to 5 seconds for a `rex:` note in LOG, then print
# each note, from `rex:` to the end of its line. The pane opens beside the
# run, not before it, so a note can land inside an answer that is still
# streaming ("ANSrex: ..."): don't expect it at the start of a line.
rex_line() {
  for _ in 1 2 3 4 5 6 7 8 9 10; do grep -q 'rex: ' "$1" 2>/dev/null && break; sleep 0.5; done
  grep -o 'rex: .*' "$1" || true
}

# no_leftovers: every pane has ended and no process still uses $T: fails,
# after killing them, if any is left.
no_leftovers() {
  for _ in 1 2 3 4 5 6 7 8 9 10; do pgrep -f "$T/" > /dev/null || return 0; sleep 0.5; done
  pkill -f "$T/" || true
  fail "processes left behind: $(pgrep -fl "$T/" | head -n 3)"
}

# The run's log.
run_log() { echo "$T/cache/sbx-tools/delegations/$1.log"; }

# Without $PATH entries that hold a rex.
path_without_rex() {
  local d out=
  local IFS=:
  for d in $PATH; do [ -x "$d/rex" ] || out="${out:+$out:}$d"; done
  printf '%s' "$out"
}

# --rex: the pane sees no terminal control sequences, and stops following
# the log when the run ends. The fake rex runs the pane command itself.
test_rex_pane_is_terminal_safe_and_stops() {
  setup
  rex_fake
  exec_hook 'printf "a\033]52;c;eA==\007b\033[2Jc\302\233d\304\233e\tf\n"; printf "err\033[31m\n" >&2'
  mcp_rex "$init" "$(call 2 delegate '{"agent":"codex","task":"t"}')" "$(result 3 dlg-codex-codex)" > "$T/out"
  wait_pane_end
  assert_file "$T/pane.ended"
  no_leftovers
  # The caller gets the output as it was; the pane gets it without controls.
  assert_eq "$(jq -s -r '.[2].result.content[0].text' "$T/out" | od -c | head -n 1 | tr -s ' ')" \
    "$(printf 'a\033]52;c;eA==\007b\033[2Jc\302\233d\304\233e\tf' | od -c | head -n 1 | tr -s ' ')"
  assert_contains "$T/pane" "$(printf 'a]52;c;eA==b[2Jcd\304\233e\tf')"
  assert_contains "$T/pane" "err[31m"
  if LC_ALL=C grep -q "$(printf '[\001-\010\013-\037\177]')" "$T/pane"; then fail "control byte in the pane"; fi
  if LC_ALL=C grep -q "$(printf '\302[\200-\237]')" "$T/pane"; then fail "C1 control in the pane"; fi
}

# --rex: panes go to a session of their own, sbx-tools, made by the first
# run and reused by the next, one tab per run named for the sandbox, opened
# without taking focus.
test_rex_makes_its_session_then_reuses_it() {
  setup
  rex_fake
  mcp_rex "$init" "$(call 2 delegate '{"agent":"codex","task":"t"}')" "$(result 3 dlg-codex-codex)" > /dev/null
  wait_pane_end
  rm -f "$T/pane.ended"
  # The next run, here from a new server process, finds the session.
  mcp_rex "$init" "$(call 2 delegate '{"agent":"codex","task":"u"}')" "$(result 3 dlg-codex-codex)" > "$T/out"
  case "$(jq -s -r '.[2].result.content[0].text' "$T/out")" in
    "ANSWER: u") ;;
    *) fail "second run: $(jq -s -c '.[2]' "$T/out")" ;;
  esac
  wait_pane_end
  assert_eq "$(cat "$T/rex-calls")" "window new -s sbx-tools --focus=false --shell=none dlg-codex-codex
new sbx-tools --window dlg-codex-codex --shell=none
window new -s sbx-tools --focus=false --shell=none dlg-codex-codex"
  assert_eq "$(awk '{print $2}' "$T/rex-sessions")" sbx-tools
  assert_eq "$(rex_line "$(run_log dlg-codex-codex)")" ""
  no_leftovers
}

# The user's own sessions, however many, play no part.
test_rex_ignores_other_sessions() {
  setup
  rex_fake
  printf 'session:a work\nsession:b play\n' > "$T/rex-sessions"
  mcp_rex "$init" "$(call 2 delegate '{"agent":"codex","task":"t"}')" "$(result 3 dlg-codex-codex)" > /dev/null
  wait_pane_end
  assert_file "$T/pane.ended"
  assert_eq "$(cat "$T/rex-calls")" "window new -s sbx-tools --focus=false --shell=none dlg-codex-codex
new sbx-tools --window dlg-codex-codex --shell=none"
  no_leftovers
}

# Rex lets two sessions share a label, so two servers that both made the
# session leave two: the pane goes to the oldest, by ID, the one every
# server picks.
test_rex_picks_one_of_two_sbx_tools_sessions() {
  setup
  rex_fake
  printf 'session:02 sbx-tools\nsession:01 sbx-tools\n' > "$T/rex-sessions"
  mcp_rex "$init" "$(call 2 delegate '{"agent":"codex","task":"t"}')" "$(result 3 dlg-codex-codex)" > /dev/null
  wait_pane_end
  assert_eq "$(cat "$T/rex-calls")" "window new -s sbx-tools --focus=false --shell=none dlg-codex-codex
ls --json
window new -s session:01 --focus=false --shell=none dlg-codex-codex"
  assert_eq "$(wc -l < "$T/rex-sessions" | tr -d ' ')" 2
  no_leftovers
}

# Runs that start together in one server make the session once.
test_rex_concurrent_runs_make_one_session() {
  setup
  rex_fake
  touch "$T/rex-slow-new"
  exec_hook 'sleep 2; echo done'
  mkdir -p "$T/roots/allowed/p1" "$T/roots/allowed/p2" "$T/roots/allowed/p3"
  mcp_rex "$init" \
    "$(call 2 delegate "$(with_ws codex t "$T/roots/allowed/p1" | jq -c '. + {wait_seconds: 0}')")" \
    "$(call 3 delegate "$(with_ws codex t "$T/roots/allowed/p2" | jq -c '. + {wait_seconds: 0}')")" \
    "$(call 4 delegate "$(with_ws codex t "$T/roots/allowed/p3" | jq -c '. + {wait_seconds: 0}')")" \
    "$(call 5 delegation_result '{"name":"dlg-codex-p1","wait_seconds":40}')" \
    "$(call 6 delegation_result '{"name":"dlg-codex-p2","wait_seconds":40}')" \
    "$(call 7 delegation_result '{"name":"dlg-codex-p3","wait_seconds":40}')" > "$T/out"
  assert_eq "$(jq -s '[.[] | select(.result.content[0].text? == "done")] | length' "$T/out")" 3
  for _ in 1 2 3 4 5 6 7 8 9 10; do [ "$(grep -c '^window' "$T/rex-calls")" -ge 3 ] && break; sleep 0.5; done
  assert_eq "$(grep -c '^new ' "$T/rex-calls")" 1
  assert_eq "$(wc -l < "$T/rex-sessions" | tr -d ' ')" 1
  no_leftovers
}

# No rex on PATH: one line in the run's log, and the run answers as usual.
test_rex_missing_is_logged_and_the_run_answers() {
  setup
  printf '%s\n' "$init" "$(call 2 delegate '{"agent":"codex","task":"t"}')" "$(result 3 dlg-codex-codex)" \
    | PATH="$(path_without_rex)" HOME="$T/home" XDG_CACHE_HOME="$T/cache" SBX_BIN="$T/sbx" \
      "$SCRIPT" mcp --rex 2>/dev/null > "$T/out"
  assert_contains "$T/out" "ANSWER: t"
  assert_eq "$(jq -s -r '.[2].result.isError' "$T/out")" false
  assert_eq "$(rex_line "$(run_log dlg-codex-codex)")" "rex: not found on PATH"
}

# rex fails: the first line of its error goes to the run's log, and the run
# answers as usual.
test_rex_failure_is_logged_and_the_run_answers() {
  setup
  rex_fake
  printf '#!/bin/sh\necho "Error: no Rex server is running at /x/rex.sock, and autostart is disabled" >&2\necho "  more detail" >&2\nexit 4\n' \
    > "$T/rex-hook"
  chmod +x "$T/rex-hook"
  mcp_rex "$init" "$(call 2 delegate '{"agent":"codex","task":"t"}')" "$(result 3 dlg-codex-codex)" > "$T/out"
  assert_contains "$T/out" "ANSWER: t"
  assert_eq "$(jq -s -r '.[2].result.isError' "$T/out")" false
  assert_eq "$(rex_line "$(run_log dlg-codex-codex)")" \
    "rex: no Rex server is running at /x/rex.sock, and autostart is disabled"
  # One try only: a failure that isn't about the session ends it.
  assert_eq "$(cat "$T/rex-calls")" "window new -s sbx-tools --focus=false --shell=none dlg-codex-codex"
}

# The server goes away mid-run (the caller quit): the pane stops anyway.
test_rex_pane_stops_when_the_server_exits() {
  setup
  rex_fake
  exec_hook 'exec sleep 30'
  mcp_rex "$init" "$(call 2 delegate '{"agent":"codex","task":"t"}')" \
    "$(call 3 delegation_result '{"name":"dlg-codex-codex","wait_seconds":2}')" > /dev/null
  wait_pane_end
  assert_file "$T/pane.ended"
  no_leftovers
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
  reqs=("$init" "$(call 2 delegate '{"agent":"codex","task":"t","wait_seconds":0}')")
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

# Over ACP the model is the session's model option; headless, `--model`.
test_delegate_passes_model() {
  setup
  mcp "$init" "$(call 2 delegate '{"agent":"agy","task":"t","model":"claude-sonnet-5-5-low"}')" "$(result 3 dlg-agy-agy)" > "$T/out"
  assert_eq "$(jq -s -r '.[2].result.isError' "$T/out")" false
  assert_eq "$(jq -c 'select(.method == "session/set_config_option") | .params | {configId, value}' "$T/acp-in")" \
    '{"configId":"model","value":"claude-sonnet-5-5-low"}'
  mcp "$init" "$(call 2 delegate '{"agent":"opencode","task":"t","model":"anthropic/claude-sonnet-5"}')" "$(result 3 dlg-opencode-opencode)" > "$T/out"
  assert_contains "$T/calls" "opencode run --auto --model anthropic/claude-sonnet-5 -- t"
}

test_delegate_without_workspace_uses_scratch() {
  setup
  mcp "$init" "$(call 2 delegate '{"agent":"agy","task":"t"}')" "$(result 3 dlg-agy-agy)" > "$T/out"
  assert_eq "$(jq -s -r '.[2].result.isError' "$T/out")" false
  assert_eq "$(exec_argv)" "[exec][-i][-w][$(scratch agy)][dlg-agy-agy][sbx-launch][agy][acp]"
}

# --caller (plan Phase 1, DL2): the caller's read-write workspaces are the
# roots and its primary workspace the default; "scratch" asks for the
# scratch folder.
test_caller_defaults_to_its_own_workspace() {
  setup
  mkdir -p "$T/proj/sub" "$T/ref"
  ws="$(cd "$T/proj" && pwd -P)"
  user_sandbox claude-proj claude running "$T/proj" "$T/ref:ro" "$T/cache/x/config:/run/host-config:ro"
  MCP_FLAGS=(--caller claude-proj)
  mcp "$init" "$(call 2 delegate '{"agent":"codex","task":"t"}')" "$(result 3 dlg-codex-proj)" > "$T/out"
  assert_eq "$(jq -s -r '.[2].result.isError' "$T/out")" false
  assert_eq "$(exec_argv)" "[exec][-i][-w][$ws][dlg-codex-proj][codex-acp]"
  # A folder inside it is allowed; the read-only mount is not a root.
  mcp "$init" "$(call 2 delegate "$(with_ws omp t "$T/proj/sub")")" "$(result 3 dlg-omp-sub)" \
      "$(call 4 delegate "$(with_ws omp t "$T/ref")")" > "$T/out"
  assert_eq "$(jq -s -r 'map(select(.id==3))[0].result.isError' "$T/out")" false
  assert_contains "$T/out" "$T/ref is not a folder inside the allowed folders"
}

test_caller_scratch_keyword_picks_the_scratch_folder() {
  setup
  mkdir -p "$T/proj"
  user_sandbox claude-proj claude running "$T/proj"
  MCP_FLAGS=(--caller claude-proj)
  mcp "$init" "$(call 2 delegate '{"agent":"agy","task":"t","workspace":"scratch"}')" "$(result 3 dlg-agy-agy)" > "$T/out"
  assert_eq "$(jq -s -r '.[2].result.isError' "$T/out")" false
  assert_eq "$(exec_argv | cut -d']' -f1-5)" "[exec][-i][-w][$(scratch agy)][dlg-agy-agy"
}

test_without_caller_scratch_is_still_the_default() {
  setup
  user_sandbox claude-proj claude running "$T/roots/allowed/proj"
  mcp "$init" "$(call 2 delegate '{"agent":"agy","task":"t"}')" "$(result 3 dlg-agy-agy)" > "$T/out"
  assert_eq "$(exec_argv | cut -d']' -f1-5)" "[exec][-i][-w][$(scratch agy)][dlg-agy-agy"
}

test_caller_must_be_a_sandbox_name() {
  setup
  MCP_FLAGS=(--caller --allow-root)
  rc=0; mcp "$init" > "$T/out" || rc=$?
  [ "$rc" != 0 ] || fail "server started with a bad --caller"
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
  # A slow agent: the first wait returns progress (the transcript so far),
  # a longer one the answer.
  exec_hook 'sleep 3; echo "the answer"'
  mcp "$init" "$(call 2 delegate '{"agent":"agy","task":"t","wait_seconds":0}')" \
      "$(call 3 delegation_result '{"name":"dlg-agy-agy","wait_seconds":1}')" "$(result 4 dlg-agy-agy)" > "$T/out"
  assert_contains "$T/out" "is still working"
  assert_contains "$T/out" "task: t"
  assert_eq "$(jq -s -r 'map(select(.id==4))[0].result.content[0].text' "$T/out")" "the answer"
}

test_result_for_unknown_run_is_an_error() {
  setup
  mcp "$init" "$(result 2 nope)" > "$T/out"
  assert_contains "$T/out" "no task for nope in this session"
}

# --- Existing sandboxes the user allowed with --allow-sandbox -------------

test_named_sandbox_is_refused_without_allow_sandbox() {
  setup; : > "$T/calls"
  user_sandbox omp-sbx omp running "$T/roots/other"
  mcp "$init" "$(call 2 delegate "$(in_box omp-sbx '{"agent":"omp","task":"t"}')")" > "$T/out"
  assert_eq "$(jq -s -r '.[1].result.isError' "$T/out")" true
  assert_contains "$T/out" "--allow-sandbox omp-sbx"
  # Never a new sandbox instead.
  jq -s -r '.[1].result.content[0].text' "$T/out" > "$T/reply"
  assert_not_contains "$T/reply" "dlg-"
  assert_not_contains "$T/calls" create
  assert_not_contains "$T/calls" exec
}

test_unlisted_sandbox_is_refused() {
  setup; : > "$T/calls"
  user_sandbox box-b omp running "$T/roots/other"
  MCP_FLAGS=(--allow-sandbox box-a)
  mcp "$init" "$(call 2 delegate "$(in_box box-b '{"task":"t"}')")" > "$T/out"
  assert_eq "$(jq -s -r '.[1].result.isError' "$T/out")" true
  assert_contains "$T/out" "box-b is not a sandbox this server may use (allowed: box-a)"
  assert_contains "$T/out" "--allow-sandbox box-b"
  assert_not_contains "$T/calls" create
  assert_not_contains "$T/calls" exec
}

test_allowed_sandbox_that_is_gone_is_not_recreated() {
  setup; : > "$T/calls"
  MCP_FLAGS=(--allow-sandbox box-a)
  mcp "$init" "$(call 2 delegate "$(in_box box-a '{"agent":"omp","task":"t"}')")" > "$T/out"
  assert_contains "$T/out" "sandbox box-a doesn't exist"
  assert_not_contains "$T/calls" create
  assert_not_contains "$T/calls" exec
}

test_agent_that_differs_from_the_sandbox_is_refused() {
  setup; : > "$T/calls"
  user_sandbox omp-sbx omp running "$T/roots/other"
  MCP_FLAGS=(--allow-sandbox omp-sbx)
  mcp "$init" "$(call 2 delegate "$(in_box omp-sbx '{"agent":"copilot","task":"t"}')")" > "$T/out"
  assert_eq "$(jq -s -r '.[1].result.isError' "$T/out")" true
  assert_contains "$T/out" "sandbox omp-sbx runs omp, not copilot"
  assert_not_contains "$T/calls" exec
}

# The agent comes from sbx's agent column (a template's name, or its image
# reference), the task runs in the sandbox's own primary workspace (not one
# under --allow-root), the task stays one argument, and a stopped sandbox is
# left to `sbx exec`, which starts it.
test_agent_and_workspace_come_from_the_sandbox() {
  setup; : > "$T/calls"
  MCP_FLAGS=(--allow-sandbox my-box)
  while IFS='|' read -r column st flags want; do
    rm -f "$T/argv" "$T/calls"
    user_sandbox my-box "$column" "$st" "$T/elsewhere/proj" "$T/cache:/run/host-config:ro"
    mcp "$init" "$(call 2 delegate "$(in_box my-box "$(jq -cn --arg t "$TASK" '{task:$t, wait_seconds:0}')")")" \
        "$(result 3 my-box)" > "$T/out"
    assert_eq "$(jq -s -r '.[1].result.isError' "$T/out")" false "$column isError"
    assert_contains "$T/out" "the user's own sandbox; it runs with that sandbox's config, sign-ins and MCP servers"
    if [ "$flags" = "[-i][-w]" ]; then
      # Over ACP: the task only in the prompt.
      assert_eq "$(jq -s -r '.[2].result.content[0].text' "$T/out")" "ANSWER: $TASK" "$column answer"
      assert_not_contains "$T/argv" "$TASK"
    else
      # sbx's own claude has no adapter: headless.
      assert_eq "$(jq -s -r '.[2].result.content[0].text' "$T/out" | head -n 1)" \
        "ANSWER: exec -w $T/elsewhere/proj my-box $(echo "$want" | sed 's/^\[//; s/\]\[/ /g; s/\]$//')" "$column answer"
    fi
    assert_eq "$(exec_argv)" "[exec]${flags}[$T/elsewhere/proj][my-box]$want" "$column argv"
    assert_eq "$(grep -cv '^ls --json$' "$T/calls")" 1 "$column: only ls and exec"
  done <<ROWS
copilot|stopped|[-i][-w]|[copilot][--acp][--stdio]
omp|running|[-i][-w]|[sbx-launch][omp][acp]
ghcr.io/ricardodantas/sbx-tools/omp:1|running|[-i][-w]|[sbx-launch][omp][acp]
claude-acp|running|[-i][-w]|[claude-agent-acp]
claude|running|[-w]|[claude][-p][--dangerously-skip-permissions][--][$TASK]
ROWS
}

test_shell_and_unknown_sandbox_agents_are_refused() {
  setup; : > "$T/calls"
  MCP_FLAGS=(--allow-sandbox my-box)
  for column in shell ghcr.io/someone/copilot:1 gemini; do
    user_sandbox my-box "$column" running "$T/roots/other"
    mcp "$init" "$(call 2 delegate "$(in_box my-box '{"task":"t"}')")" > "$T/out"
    assert_eq "$(jq -s -r '.[1].result.isError' "$T/out")" true "$column"
  done
  assert_not_contains "$T/calls" exec
}

# A given workspace: inside --allow-root and mounted in the sandbox at the
# same path, named the way the sandbox mounted it.
test_given_workspace_must_be_mounted_in_the_sandbox() {
  setup; : > "$T/calls"
  mkdir -p "$T/roots/allowed/proj/sub"
  ws="$(cd "$T/roots/allowed/proj/sub" && pwd -P)"
  MCP_FLAGS=(--allow-sandbox my-box)
  user_sandbox my-box copilot running "$T/roots/other" "$T/roots/allowed:ro"
  mcp "$init" "$(call 2 delegate "$(in_box my-box "$(jq -cn --arg w "$ws" '{task:"t",workspace:$w}')")")" \
      "$(result 3 my-box)" > "$T/out"
  assert_eq "$(jq -s -r '.[2].result.isError' "$T/out")" false
  assert_eq "$(exec_argv)" "[exec][-i][-w][$T/roots/allowed/proj/sub][my-box][copilot][--acp][--stdio]"

  # Not mounted, or mounted somewhere else in the sandbox: refused.
  for mount in "$T/roots/other" "$T/roots/allowed:/work"; do
    rm -f "$T/calls"
    user_sandbox my-box copilot running "$T/roots/other" "$mount"
    mcp "$init" "$(call 2 delegate "$(in_box my-box "$(jq -cn --arg w "$ws" '{task:"t",workspace:$w}')")")" > "$T/out"
    assert_contains "$T/out" "is not mounted in sandbox my-box"
    assert_not_contains "$T/calls" exec
  done
  # Outside --allow-root: the same answer as for a new sandbox.
  user_sandbox my-box copilot running "$T/roots/other"
  mcp "$init" "$(call 2 delegate "$(in_box my-box "$(jq -cn --arg w "$T/roots/other" '{task:"t",workspace:$w}')")")" > "$T/out"
  assert_contains "$T/out" "is not a folder inside the allowed folders"
  assert_not_contains "$T/calls" exec
}

test_user_sandbox_is_listed_but_never_removed() {
  setup; : > "$T/calls"
  MCP_FLAGS=(--allow-sandbox my-box)
  user_sandbox my-box copilot running "$T/roots/other"
  mcp "$init" "$(call 2 delegate "$(in_box my-box '{"task":"t"}')")" "$(result 3 my-box)" \
      "$(call 4 list_delegations '{}')" "$(call 5 remove_delegation '{"name":"my-box"}')" > "$T/out"
  # delegation_result answers in the background: pick replies by id.
  # (The task may still be finishing when the list is made.)
  jq -s -r 'map(select(.id == 4))[0].result.content[0].text' "$T/out" > "$T/list"
  grep -qE '^my-box  user sandbox \(allowed with --allow-sandbox; not removable here\)  agent=copilot  last task: (working|done)$' "$T/list" \
    || fail "list: $(cat "$T/list")"
  assert_eq "$(jq -s -r 'map(select(.id == 5))[0].result.isError' "$T/out")" true
  assert_contains "$T/out" "my-box is the user's own sandbox"
  assert_not_contains "$T/calls" "rm"
  # It never enters the state of sandboxes this server created.
  state="$T/cache/sbx-tools/delegations/delegations.json"
  [ ! -f "$state" ] || assert_not_contains "$state" my-box
}

test_allow_sandbox_refuses_names_of_its_own_sandboxes() {
  setup; : > "$T/calls"
  for bad in dlg-omp-proj --help 'a b'; do
    if HOME="$T/home" XDG_CACHE_HOME="$T/cache" SBX_BIN="$T/sbx" \
        "$SCRIPT" mcp "--allow-sandbox=$bad" < /dev/null > /dev/null 2> "$T/err"; then
      fail "--allow-sandbox $bad was accepted"
    fi
  done
  assert_contains "$T/err" "not a sandbox name"
}

# The server never passes a 1Password token into the sandboxes it creates,
# even when its own environment has one (docs/secrets.md).
test_delegate_never_passes_the_servers_op_token() {
  setup
  local tok='ops_DUMMY-TOKEN-0123456789'
  ws="$(cd "$T/roots/allowed/proj" && pwd -P)"
  OP_TOKEN="$tok" mcp "$init" "$(call 2 delegate "$(with_ws omp t "$ws")")" "$(result 3 dlg-omp-proj)" > "$T/out"
  assert_contains "$T/calls" "create --name dlg-omp-proj --static-mcp none --kit mise-kit omp-kit $ws "
  OP_TOKEN="$tok" mcp "$init" "$(call 2 delegate '{"agent":"codex","task":"t"}')" "$(result 3 dlg-codex-codex)" >> "$T/out"
  assert_contains "$T/calls" "create --name dlg-codex-codex --static-mcp none --skills off --kit mise-kit codex-acp-kit "
  assert_not_contains "$T/calls" OP_SERVICE_ACCOUNT_TOKEN
  assert_not_contains "$T/mcp-err" OP_SERVICE_ACCOUNT_TOKEN
  ! grep -qF -- DUMMY-TOKEN "$T/calls" "$T/out" "$T/mcp-err" || fail "the token value leaked"
}

run_tests
