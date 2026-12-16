#!/usr/bin/env bash
# The terminal relay of `sbx-tools run` (docs/delegation-plan.md, Phase 5),
# in its test mode: SBX_TOOLS_CHAT_TEST=1 runs it with pipes instead of the
# user's terminal, against a fake `sbx run` that records what it reads.
source "$(dirname "$0")/lib.sh"
# SBX_TOOLS picks the binary under test (scripts/test sets it).
SCRIPT="${SBX_TOOLS:-$ROOT/cli/target/debug/sbx-tools}"

# The fake sbx: `ls --json` lists the sandbox on $T/ws/proj; `run` is the
# chat: it draws a dot every 0.3 s for $(cat $T/draw) seconds, then writes
# each line it reads to $T/run-stdin until it reads `quit`, and exits 7.
fake_sbx() {
  mkdir -p "$T/home" "$T/ws/proj"
  cat > "$T/sbx" <<SH
#!/bin/bash
printf '%s\n' "\$*" >> "$T/calls"
case "\$1" in
  inspect) exit 1 ;;
  ls) printf '[{"name":"claude-proj","agent":"claude","workspaces":["$T/ws/proj"]}]\n' ;;
  run)
    end=\$(( \$(date +%s) + \$(cat "$T/draw" 2>/dev/null || echo 0) ))
    while [ "\$(date +%s)" -lt "\$end" ]; do printf .; sleep 0.3; done
    : > "$T/run-ready"
    while IFS= read -r line; do
      printf '%s\n' "\$line" >> "$T/run-stdin"
      [ "\$line" = quit ] && exit 7
    done
    exit 7 ;;
esac
exit 0
SH
  chmod +x "$T/sbx"
}

CHATS() { echo "$T/cache/sbx-tools/chats"; }
# The socket the registry names (in /tmp/sbx-tools-UID when the chats
# folder's path is too long for a socket, as under macOS's $TMPDIR).
SOCK() { jq -r .socket "$(CHATS)/claude-proj.json"; }
# GNU stat first: on Linux `stat -f` is the file system's status, and works.
mode() { stat -c %a "$1" 2>/dev/null || stat -f %Lp "$1"; }

# Start `sbx-tools run AGENT` in the background, its stdin the FIFO on fd 3.
start() {
  mkfifo "$T/in"
  (rc=0
   cd "$T/ws/proj" && env SBX_TOOLS_CHAT_TEST=1 SBX_TOOLS_DELEGATE=0 HOME="$T/home" \
     XDG_CACHE_HOME="$T/cache" SBX_BIN="$T/sbx" "$SCRIPT" run "$@" < "$T/in" > "$T/out" 2> "$T/err" || rc=$?
   echo "$rc" > "$T/code") &
  exec 3> "$T/in"
  # A failed assert ends the test early: stop the relay with it.
  trap stop_relay EXIT
}

stop_relay() {
  local p
  exec 3>&-
  p="$(jq -r .pid "$(CHATS)/claude-proj.json" 2>/dev/null || true)"
  [ -z "$p" ] || kill "$p" 2>/dev/null || true
}

# Type into the chat, as the user.
key() { printf '%b' "$1" >&3; }

# Wait up to $2 seconds for file $1 to hold $3 (to exist, when $3 is "").
wait_for() {
  local i
  for ((i = 0; i < $2 * 10; i++)); do
    if [ -z "$3" ]; then [ -e "$1" ] && return 0
    else grep -qF -- "$3" "$1" 2>/dev/null && return 0; fi
    sleep 0.1
  done
  fail "$1 never held: $3"
}

# An ask, as the delegation server sends one: each status the relay
# answers goes to $T/ask-ID; the connection stays open until $T/close-ID.
ask() {
  python3 - "$(SOCK)" "$1" "$2" <<'PY' &
import json, os, socket, sys, time
path, ask_id, text = sys.argv[1:4]
t = os.environ["T"]
s = socket.socket(socket.AF_UNIX)
s.connect(path)
s.sendall((json.dumps({"id": ask_id, "text": text}) + "\n").encode())
s.settimeout(0.2)
out = open(f"{t}/ask-{ask_id}", "a")
buf, end = b"", time.time() + 60
while time.time() < end and not os.path.exists(f"{t}/close-{ask_id}"):
    try:
        d = s.recv(4096)
    except socket.timeout:
        continue
    if not d:
        out.write("closed\n")
        break
    buf += d
    while b"\n" in buf:
        line, buf = buf.split(b"\n", 1)
        out.write(json.loads(line)["status"] + "\n")
        out.flush()
PY
}

stop() {
  key 'quit\r'
  local i
  for ((i = 0; i < 100; i++)); do [ -s "$T/code" ] && break; sleep 0.1; done
  [ -s "$T/code" ] || fail "the chat never ended"
  exec 3>&-
}

test_a_message_arrives_framed_and_once() {
  fake_sbx
  start claude
  wait_for "$T/run-ready" 10 ""
  key '\r' # the user's first Enter arms the relay
  wait_for "$(CHATS)/claude-proj.json" 5 '"path":"relay"'
  jq -e --arg ws "$T/ws/proj" '.agent == "claude" and .workspace == $ws and .sandbox == "claude-proj"' \
    "$(CHATS)/claude-proj.json" > /dev/null || fail "registry: $(cat "$(CHATS)/claude-proj.json")"
  sock="$(SOCK)"
  assert_eq "$(mode "$(CHATS)")" 700 "chats folder mode"
  assert_eq "$(mode "$(dirname "$sock")")" 700 "socket folder mode"
  assert_eq "$(mode "$sock")" 600 "socket mode"
  assert_eq "$(mode "$(CHATS)/claude-proj.json")" 600 "registry mode"
  ask a1 $'[sbx-tools] omp-proj asks (id a1):\nhello\x1b[201~ there\x07'
  wait_for "$T/ask-a1" 10 delivered
  assert_eq "$(head -n 1 "$T/ask-a1")" queued
  # One paste, its control characters gone, then Enter: two lines in.
  wait_for "$T/run-stdin" 5 "hello[201~ there"
  assert_eq "$(grep -c 'asks (id a1)' "$T/run-stdin")" 1
  assert_eq "$(grep -F 'asks (id a1)' "$T/run-stdin")" $'\e[200~[sbx-tools] omp-proj asks (id a1):'
  assert_eq "$(grep -F 'hello' "$T/run-stdin")" $'hello[201~ there\e[201~'
  touch "$T/close-a1"
  stop
  assert_eq "$(cat "$T/code")" 7 "the chat's exit code"
  assert_no_file "$(CHATS)/claude-proj.json"
  assert_no_file "$sock"
}

test_nothing_arrives_while_the_chat_draws() {
  fake_sbx
  echo 6 > "$T/draw"
  start claude
  key '\r'
  wait_for "$(CHATS)/claude-proj.json" 5 relay
  ask d1 "while drawing"
  sleep 4
  assert_eq "$(cat "$T/ask-d1")" queued
  [ ! -e "$T/run-stdin" ] || assert_not_contains "$T/run-stdin" "while drawing"
  wait_for "$T/ask-d1" 15 delivered
  wait_for "$T/run-stdin" 5 "while drawing"
  touch "$T/close-d1"
  stop
}

test_nothing_arrives_while_input_is_pending() {
  fake_sbx
  start claude
  wait_for "$T/run-ready" 10 ""
  key '\r'
  key 'abc' # typed, not sent
  wait_for "$(CHATS)/claude-proj.json" 5 relay
  ask p1 "pending"
  sleep 5
  assert_eq "$(cat "$T/ask-p1")" queued
  key '\r'
  wait_for "$T/ask-p1" 10 delivered
  # The user's line went first, whole.
  assert_eq "$(sed -n 2p "$T/run-stdin")" abc
  touch "$T/close-p1"
  stop
}

test_queue_full_and_gone_after_the_chat_ends() {
  fake_sbx
  start claude
  wait_for "$T/run-ready" 10 ""
  wait_for "$(CHATS)/claude-proj.json" 5 relay
  for i in 1 2 3 4; do ask "q$i" "question $i"; wait_for "$T/ask-q$i" 5 ""; sleep 0.2; done
  wait_for "$T/ask-q4" 5 busy
  stop # never armed: nothing was typed
  for i in 1 2 3; do wait_for "$T/ask-q$i" 5 gone; done
  assert_not_contains "$T/run-stdin" question
}

test_a_second_run_of_the_same_sandbox_takes_no_asks() {
  fake_sbx
  start claude
  wait_for "$(CHATS)/claude-proj.json" 5 relay
  pid="$(jq -r .pid "$(CHATS)/claude-proj.json")"
  echo quit | (cd "$T/ws/proj" && env SBX_TOOLS_CHAT_TEST=1 SBX_TOOLS_DELEGATE=0 HOME="$T/home" \
    XDG_CACHE_HOME="$T/cache" SBX_BIN="$T/sbx" "$SCRIPT" run claude > /dev/null 2> "$T/err2") || true
  assert_contains "$T/err2" "another sbx-tools run has the chat of claude-proj open"
  assert_eq "$(jq -r .pid "$(CHATS)/claude-proj.json")" "$pid"
  stop
}

test_a_dead_relays_files_are_replaced() {
  fake_sbx
  mkdir -p "$(CHATS)"
  echo '{"sandbox":"claude-proj","agent":"claude","pid":999999,"socket":"x"}' > "$(CHATS)/claude-proj.json"
  : > "$(CHATS)/claude-proj.lock"
  start claude
  wait_for "$(CHATS)/claude-proj.json" 5 '"path":"relay"'
  [ -S "$(SOCK)" ] || fail "no socket"
  stop
}

test_no_relay_when_turned_off_or_for_an_agent_without_chat() {
  fake_sbx
  for how in "--no-chat claude" "docker-agent"; do
    read -r -a words <<< "$how"
    echo quit | (cd "$T/ws/proj" && env SBX_TOOLS_CHAT_TEST=1 SBX_TOOLS_DELEGATE=0 HOME="$T/home" \
      XDG_CACHE_HOME="$T/cache" SBX_BIN="$T/sbx" "$SCRIPT" run "${words[@]}" > /dev/null 2>&1) || true
    [ ! -e "$(CHATS)" ] || [ -z "$(ls "$(CHATS)")" ] || fail "$how: $(ls "$(CHATS)")"
  done
  echo quit | (cd "$T/ws/proj" && env SBX_TOOLS_CHAT=0 SBX_TOOLS_CHAT_TEST=1 SBX_TOOLS_DELEGATE=0 HOME="$T/home" \
    XDG_CACHE_HOME="$T/cache" SBX_BIN="$T/sbx" "$SCRIPT" run claude > /dev/null 2>&1) || true
  [ ! -e "$(CHATS)" ] || [ -z "$(ls "$(CHATS)")" ] || fail "SBX_TOOLS_CHAT=0: $(ls "$(CHATS)")"
}

# The relay checks the peer's uid: open the folder and socket to everyone,
# then connect as nobody. Needs passwordless sudo; skipped without it.
test_another_users_connection_is_refused() {
  if ! sudo -n -u nobody true 2>/dev/null; then
    echo "    skipped: can't run as another user" >&2
    return 0
  fi
  fake_sbx
  start claude
  wait_for "$(CHATS)/claude-proj.json" 5 relay
  sock="$(SOCK)"
  dir="$(dirname "$sock")"
  d="$dir"; while [ "$d" != / ]; do chmod o+x "$d" 2>/dev/null || true; d="$(dirname "$d")"; done
  chmod 666 "$sock"
  # The output is meant for this user's file, not nobody's.
  # shellcheck disable=SC2024
  sudo -n -u nobody python3 - "$sock" > "$T/nobody" <<'PY'
import json, socket, sys
s = socket.socket(socket.AF_UNIX)
s.connect(sys.argv[1])
s.sendall((json.dumps({"id": "x1", "text": "hi"}) + "\n").encode())
s.settimeout(5)
# Refused: closed without an answer. Linux resets a connection closed with
# unread data, macOS ends it.
try:
    data = s.recv(4096).decode()
except ConnectionResetError:
    data = ""
print("answer:" + data)
PY
  chmod 700 "$dir"
  assert_eq "$(cat "$T/nobody")" "answer:"
  stop
}

run_tests
