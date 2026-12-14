#!/usr/bin/env bash
# Tests for `sbx-tools op-mcp`, the host-side 1Password server, over stdio
# with a fake `op` that records its arguments, environment and stdin.
source "$(dirname "$0")/lib.sh"
SCRIPT="${SBX_TOOLS:-$ROOT/cli/target/debug/sbx-tools}"
TOKEN=ops_test_token_do_not_leak

setup() {
  mkdir -p "$T/bin" "$T/home"
  cat > "$T/bin/op" <<'SH'
#!/bin/sh
# Fake 1Password CLI. The server clears op's environment, so the test dir
# is baked in: it gets calls (argv), envs (OP_* and HOME per call),
# stdin-* (piped input), edit-template (the --template file). Files
# fake-type, fake-stable and fake-fail change its answers; fake-fail makes
# writes fail and echo what they were given, and the token, on stderr;
# fake-bump makes the item's version go up on every read, as if someone
# else edited it. Item i9 (or a link to it) is in vault Other, whatever
# --vault says. `vault create` makes vault v3, which `vault list` shows from
# then on (created-vaults); fake-no-create makes it fail as a service
# account without --can-create-vaults does (or, holding "other", with some
# other error), echoing the token; fake-create-id sets the ID it returns.
d=@DIR@
printf '%s\n' "$*" >> "$d/calls"
{ echo "--- $1 $2"; env | grep -E '^(OP_|HOME=)' | sort; } >> "$d/envs"
echo 'Using configuration at non-standard location "/x"' >&2
fail_echo() { echo "[ERROR] 2026/12/14 15:00:00 rejected: $1 (token $OP_SERVICE_ACCOUNT_TOKEN)" >&2; exit 1; }
case "$1 $2" in
  "whoami --format") printf '{"user_type":"%s"}\n' "$(cat "$d/fake-type" 2>/dev/null || echo SERVICE_ACCOUNT)" ;;
  "read --no-newline")
    if [ -z "${OP_CONFIG_DIR:-}" ]; then printf 'ops_from_ref'   # your own op, for --token-ref
    else printf 'value-of-%s' "$3"; fi ;;
  "vault list")
    if [ "$3" = --permission ]; then echo '[{"id":"v1","name":"Agents"}]'   # write_items: Agents only
    else echo "[{\"id\":\"v1\",\"name\":\"Agents\"},{\"id\":\"v2\",\"name\":\"Other\"}$(cat "$d/created-vaults" 2>/dev/null)]"; fi ;;
  "vault create")
    if [ "$(cat "$d/fake-no-create" 2>/dev/null)" = other ]; then
      echo "[ERROR] 2026/12/14 15:00:00 vault name is reserved (token $OP_SERVICE_ACCOUNT_TOKEN)" >&2; exit 1
    elif [ -f "$d/fake-no-create" ]; then
      echo "[ERROR] 2026/12/14 15:00:00 (403) Forbidden: You aren't authorized to perform this action. (token $OP_SERVICE_ACCOUNT_TOKEN)" >&2; exit 1
    fi
    for name; do :; done   # the last argument
    id="$(cat "$d/fake-create-id" 2>/dev/null || echo v3)"
    echo ",{\"id\":\"$id\",\"name\":\"$name\"}" >> "$d/created-vaults"
    printf '{"id":"%s","name":"%s","content_version":1,"type":"USER_CREATED"}\n' "$id" "$name" ;;
  "item list") echo '[{"id":"i1","title":"Stripe test","category":"API_CREDENTIAL","tags":["staging"]}]' ;;
  "item get")
    case "$3" in
      i9|*v=v2*)
        echo '{"id":"i9","title":"Prod DB","category":"DATABASE","version":1,"vault":{"id":"v2","name":"Other"},"fields":[{"id":"password","label":"password","type":"CONCEALED","value":"other-vault-secret","reference":"op://Other/Prod DB/password"}]}'
        exit 0 ;;
    esac
    ver="$(cat "$d/fake-version" 2>/dev/null || echo 3)"
    [ -f "$d/fake-bump" ] && echo $((ver + 1)) > "$d/fake-version"
    cat <<J
{"id":"i1","title":"Stripe test","category":"API_CREDENTIAL","version":$ver,"vault":{"id":"v1","name":"Agents"},"fields":[
 {"id":"notesPlain","label":"notesPlain","type":"STRING","value":""},
 {"id":"credential","label":"credential","type":"CONCEALED","value":"secret-value","reference":"op://Agents/Stripe test/credential",
  "password_details":{"strength":"FANTASTIC","history":["old-secret-history"]}},
 {"id":"otp","label":"one-time password","type":"OTP","value":"otpauth-secret-seed","totp":"totp-code-246810","reference":"op://Agents/Stripe test/one-time password?attribute=otp"},
 {"id":"abc","label":"region","type":"STRING","value":"eu","section":{"id":"s1","label":"extra"},"reference":"op://Agents/Stripe test/extra/region"}]}
J
    ;;
  "item template") echo '{"title":"","category":"API_CREDENTIAL","fields":[{"id":"notesPlain","type":"STRING","label":"notesPlain","value":""},{"id":"credential","type":"CONCEALED","label":"credential","value":""}]}' ;;
  "item create")
    [ -f "$d/fake-fail" ] && fail_echo "$(cat)"
    cat > "$d/stdin-create"
    jq -c '{id:"new1",title,fields:[.fields[]|. + {reference:("op://Agents/"+.label)}]}' "$d/stdin-create" ;;
  "item edit")
    if [ -f "$d/fake-fail" ]; then while [ "$1" != --template ]; do shift; done; fail_echo "$(cat "$2")"; fi
    while [ $# -gt 0 ]; do [ "$1" = --template ] && cat "$2" > "$d/edit-template"; shift; done
    echo '{}' ;;
  "environment list"|"environment create"|"environment secret")
    if [ -f "$d/fake-stable" ]; then echo '[ERROR] 2026/12/14 15:21:09 unknown command "environment" for "op"' >&2; exit 1; fi
    case "$2 $3" in
      "list --format") echo '[{"id":"e1","name":"staging"},{"id":"e2","name":"prod"}]' ;;
      "create "*) printf '{"id":"e9","name":"%s"}\n' "$3" ;;
      "secret list") echo '[{"name":"API_KEY","value":"env-secret-k1","concealed":true},{"name":"LOG_LEVEL","value":"env-plain-value","concealed":false}]' ;;
      "secret create"|"secret edit")
        [ -f "$d/fake-fail" ] && fail_echo "$(cat)"
        cat > "$d/stdin-env-$4"; echo '{}' ;;
    esac ;;
  *) echo "fake op: unexpected $*" >&2; exit 1 ;;
esac
SH
  sed -i.bak "s|@DIR@|'$T'|" "$T/bin/op" && rm "$T/bin/op.bak"
  chmod +x "$T/bin/op"
}

init='{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"0"}}}'
list='{"jsonrpc":"2.0","id":2,"method":"tools/list"}'
# call ID TOOL ARGS-JSON: one tools/call request.
call() {
  jq -cn --argjson i "$1" --arg n "$2" --argjson a "$3" \
    '{jsonrpc:"2.0",id:$i,method:"tools/call",params:{name:$n,arguments:$a}}'
}

# opmcp [SERVER-ARGS...] -- JSON-LINES...: run the server, responses to
# $T/out, stderr to $T/err, exit code to $T/rc.
opmcp() {
  local args=()
  while [ "$1" != -- ]; do args+=("$1"); shift; done
  shift
  set +e
  printf '%s\n' "$@" | env HOME="$T/home" XDG_CACHE_HOME="$T/cache" PATH="$T/bin:$PATH" \
    OP_SERVICE_ACCOUNT_TOKEN="$TOKEN" OP_SESSION_abc=session OP_ACCOUNT=me \
    "$SCRIPT" op-mcp ${args[@]+"${args[@]}"} > "$T/out" 2> "$T/err"
  echo $? > "$T/rc"
  set -e
}
# reply ID: the result of request ID.
reply() { jq -c --argjson i "$1" 'select(.id==$i).result' "$T/out"; }
reply_text() { jq -r --argjson i "$1" 'select(.id==$i).result.content[0].text' "$T/out"; }
is_error() { jq -r --argjson i "$1" 'select(.id==$i).result.isError' "$T/out"; }
audit() { cat "$T/cache/sbx-tools/op-mcp/audit.log"; }
# no_leak FILE...: neither the token nor any value the fake op holds is
# in FILE.
no_leak() {
  local f v
  for f in "$@"; do
    [ -f "$f" ] || continue
    for v in "$TOKEN" secret-value env-secret-k1 env-plain-value value-of- \
      old-secret-history totp-code-246810 otpauth-secret-seed other-vault-secret; do
      assert_not_contains "$f" "$v"
    done
  done
}

# --- phase 1: read-only server

test_default_tools() {
  setup
  opmcp -- "$init" "$list"
  assert_eq "$(reply 2 | jq -r '.tools|map(.name)|join(",")')" \
    op_list_vaults,op_list_items,op_describe_item,op_list_environments,op_describe_environment,op_create_vault,op_create_item,op_update_item
  assert_eq "$(reply 1 | jq -r .serverInfo.name)" sbx-tools
}

# D-OP11: no tool returns a secret value, with any flags.
test_no_tool_returns_a_value() {
  setup
  opmcp --allow-write --write-vault Agents --allow-create-environment -- "$init" "$list" \
    "$(call 3 op_read_secret '{"references":["op://Agents/Stripe test/credential"]}')" \
    "$(call 4 op_read_environment '{"environment":"staging"}')" \
    "$(call 5 op_describe_item '{"vault":"Agents","item":"Stripe test"}')" \
    "$(call 6 op_describe_environment '{"environment":"staging"}')" \
    "$(call 7 op_list_items '{"vault":"Agents"}')" \
    "$(call 8 op_update_item '{"reference":"op://Agents/Stripe test/credential","generate":true}')"
  assert_eq "$(reply 2 | jq -r '[.tools[].name|select(test("read"))]|length')" 0
  assert_eq "$(is_error 3)$(is_error 4)" truetrue
  assert_contains "$T/out" "unknown tool op_read_secret"
  assert_not_contains "$T/calls" "read --no-newline"
  assert_not_contains "$T/calls" "--reveal"
  no_leak "$T/out" "$T/err" "$T/cache/sbx-tools/op-mcp/audit.log"
}

test_token_reaches_op_and_nothing_else() {
  setup
  opmcp -- "$init" "$(call 2 op_list_items '{"vault":"Agents"}')"
  assert_eq "$(is_error 2)" false
  assert_contains "$T/envs" "OP_SERVICE_ACCOUNT_TOKEN=$TOKEN"
  assert_contains "$T/envs" "OP_BIOMETRIC_UNLOCK_ENABLED=false"
  assert_not_contains "$T/envs" OP_SESSION_abc
  assert_not_contains "$T/envs" OP_ACCOUNT=
  # HOME and OP_CONFIG_DIR are the private run dir, not the real home.
  cfg="$(grep -m1 '^OP_CONFIG_DIR=' "$T/envs" | cut -d= -f2-)"
  assert_contains "$T/envs" "HOME=$cfg"
  case "$cfg" in "$T/cache/sbx-tools/op-mcp/run-"*) ;; *) fail "config dir $cfg" ;; esac
  assert_no_file "$cfg"   # removed when the server exits
  assert_not_contains "$T/calls" "$TOKEN"
  assert_not_contains "$T/out" "$TOKEN"
  assert_not_contains "$T/err" "$TOKEN"
  assert_not_contains "$T/cache/sbx-tools/op-mcp/audit.log" "$TOKEN"
  assert_eq "$(stat -c %a "$T/cache/sbx-tools/op-mcp/audit.log" 2>/dev/null || stat -f %Lp "$T/cache/sbx-tools/op-mcp/audit.log")" 600
}

test_token_ref_uses_your_own_op() {
  setup
  opmcp --token-ref "op://Private/sa/credential" -- "$init" "$(call 2 op_list_vaults '{}')"
  assert_eq "$(is_error 2)" false
  assert_eq "$(head -1 "$T/calls")" "read --no-newline op://Private/sa/credential"
  # The first call (yours) has no service account token; the rest use the
  # token it read.
  first="$(awk '/^---/{n++} n==1' "$T/envs")"
  case "$first" in *OP_SERVICE_ACCOUNT_TOKEN*) fail "token-ref read ran as the service account" ;; esac
  assert_contains "$T/envs" "OP_SERVICE_ACCOUNT_TOKEN=ops_from_ref"
}

test_token_file_must_be_private() {
  setup
  printf '%s\n' "$TOKEN" > "$T/tok"
  chmod 644 "$T/tok"
  opmcp --token-file "$T/tok" -- "$init"
  assert_eq "$(cat "$T/rc")" 2
  assert_contains "$T/err" "can be read by others"
  chmod 600 "$T/tok"
  opmcp --token-file "$T/tok" -- "$init" "$(call 2 op_list_vaults '{}')"
  assert_eq "$(is_error 2)" false
}

test_refuses_a_non_service_account() {
  setup
  echo USER > "$T/fake-type"
  opmcp -- "$init"
  assert_eq "$(cat "$T/rc")" 2
  assert_contains "$T/err" "not a 1Password service account (whoami says USER)"
  assert_eq "$(wc -l < "$T/calls" | tr -d ' ')" 1
}

test_unknown_vault_flag_stops_the_server() {
  setup
  opmcp --vault Nope -- "$init"
  assert_eq "$(cat "$T/rc")" 2
  assert_contains "$T/err" "--vault Nope: the service account can't see"
}

test_vault_outside_allowlist_is_denied_before_op() {
  setup
  opmcp --vault Agents -- "$init" \
    "$(call 2 op_describe_item '{"vault":"Other","item":"x"}')" \
    "$(call 3 op_list_vaults '{}')"
  assert_eq "$(is_error 2)" true
  assert_contains "$T/out" "vault Other is not allowed here (allowed: Agents)"
  assert_not_contains "$T/calls" "item get"
  assert_eq "$(reply_text 3)" "Agents (v1)"
  assert_eq "$(audit | jq -r 'select(.tool=="op_describe_item").result')" denied
}

test_rejects_malformed_references() {
  setup
  opmcp --allow-write --write-vault Agents -- "$init" \
    "$(call 2 op_update_item '{"reference":"Agents/a/b","value":"x"}')" \
    "$(call 3 op_update_item '{"reference":"op://Agents/a/b?ssh-format=openssh","value":"x"}')" \
    "$(call 4 op_update_item '{"reference":"op://Agents/a/b?attribute=otp","value":"x"}')"
  assert_eq "$(is_error 2)$(is_error 3)$(is_error 4)" truetruetrue
  assert_not_contains "$T/calls" "item get"
}

test_list_and_describe_show_no_values() {
  setup
  opmcp -- "$init" "$(call 2 op_list_items '{"vault":"Agents","tag":"staging"}')" \
    "$(call 3 op_describe_item '{"vault":"Agents","item":"Stripe test"}')"
  assert_eq "$(reply_text 2)" "Stripe test (i1) API_CREDENTIAL tags: staging"
  assert_contains "$T/calls" "item list --vault v1 --format json --tags=staging"
  reply_text 3 > "$T/desc"
  assert_contains "$T/desc" "credential (CONCEALED) op://Agents/Stripe test/credential"
  assert_contains "$T/desc" "region (STRING, section extra) op://Agents/Stripe test/extra/region"
  no_leak "$T/out" "$T/cache/sbx-tools/op-mcp/audit.log"
}

# --- phase 2: writes

test_write_flags_need_each_other() {
  setup
  opmcp --write-vault Agents -- "$init"
  assert_eq "$(cat "$T/rc")" 2
  assert_contains "$T/err" "need --allow-write"
  opmcp --allow-write -- "$init"
  assert_eq "$(cat "$T/rc")" 2
  assert_contains "$T/err" "--allow-write needs --write-vault"
  opmcp --allow-write --write-vault Other --vault Agents -- "$init"
  assert_eq "$(cat "$T/rc")" 2
  assert_contains "$T/err" "--write-vault Other: not one of the allowed vaults"
  # Allowed, but the service account can only read it.
  opmcp --allow-write --write-vault Other -- "$init"
  assert_eq "$(cat "$T/rc")" 2
  assert_contains "$T/err" "can't write items in Other (it needs write_items there"
  assert_contains "$T/calls" "vault list --permission write_items --format json"
}

test_writes_refused_without_flags_or_outside_write_vaults() {
  setup
  create='{"vault":"Agents","title":"t","category":"api_credential","fields":[{"label":"credential","value":"v"}]}'
  opmcp -- "$init" "$(call 2 op_create_item "$create")" \
    "$(call 3 op_update_item '{"reference":"op://Agents/Stripe test/credential","value":"v"}')"
  assert_eq "$(is_error 2)$(is_error 3)" truetrue
  assert_contains "$T/out" "writes to vault Agents are off"
  opmcp --allow-write --write-vault Agents -- "$init" "$list" \
    "$(call 3 op_create_item "$(echo "$create" | jq -c '.vault="Other"')")"
  assert_eq "$(reply 2 | jq -r '[.tools[].name|select(test("^op_(create|update)_item$"))]|join(",")')" op_create_item,op_update_item
  assert_eq "$(is_error 3)" true
  assert_contains "$T/out" "writes to vault Other are off"
  assert_not_contains "$T/calls" "item create"
}

test_create_item_sends_values_on_stdin_only() {
  setup
  opmcp --allow-write --write-vault Agents -- "$init" "$(call 2 op_create_item '{"vault":"Agents","title":"Stripe live","category":"api_credential","tags":["prod"],"fields":[{"label":"credential","value":"given-value-123"},{"label":"region","value":"eu","concealed":false},{"label":"webhook","generate":true}]}')"
  assert_eq "$(is_error 2)" false
  assert_contains "$T/calls" "item template get API Credential --format json"
  assert_contains "$T/calls" "item create --vault v1 --format json -"
  # Built-in field filled, custom fields added, tags set.
  assert_eq "$(jq -c '[.title,.tags,(.fields[]|select(.id=="credential").value),(.fields[]|select(.label=="region").type)]' "$T/stdin-create")" '["Stripe live",["prod"],"given-value-123","STRING"]'
  gen="$(jq -r '.fields[]|select(.label=="webhook").value' "$T/stdin-create")"
  assert_eq "${#gen}" 32
  assert_eq "$(jq -r '.fields[]|select(.label=="webhook").type' "$T/stdin-create")" CONCEALED
  assert_eq "$(reply_text 2)" "Created Stripe live (new1) in Agents. References:
op://Agents/credential
op://Agents/region
op://Agents/webhook"
  for f in "$T/calls" "$T/out" "$T/cache/sbx-tools/op-mcp/audit.log"; do
    assert_not_contains "$f" given-value-123
    assert_not_contains "$f" "$gen"
  done
  assert_eq "$(audit | jq -c 'select(.tool=="op_create_item")|.fields')" '["credential","region","webhook"]'
}

test_update_item_goes_through_a_named_pipe() {
  setup
  opmcp --allow-write --write-vault Agents -- "$init" \
    "$(call 2 op_update_item '{"reference":"op://Agents/Stripe test/extra/region","value":"us-new"}')" \
    "$(call 3 op_update_item '{"reference":"op://Agents/Stripe test/credential","generate":true}')" \
    "$(call 4 op_update_item '{"reference":"op://Agents/Stripe test/missing","value":"x"}')"
  assert_eq "$(reply_text 2)" "Updated op://Agents/Stripe test/extra/region."
  assert_eq "$(is_error 4)" true
  assert_contains "$T/out" "no such field"
  assert_contains "$T/calls" "item edit i1 --vault v1 --template $T/cache/sbx-tools/op-mcp/run-"
  # The last edit template: the credential was regenerated, the other
  # fields kept.
  gen="$(jq -r '.fields[]|select(.id=="credential").value' "$T/edit-template")"
  assert_eq "${#gen}" 32
  assert_eq "$(jq -r '.fields[]|select(.label=="region").value' "$T/edit-template")" eu
  assert_not_contains "$T/calls" us-new
  assert_not_contains "$T/calls" "$gen"
  assert_not_contains "$T/out" "$gen"
  assert_eq "$(find "$T/cache" -name 'edit-*' | wc -l | tr -d ' ')" 0
}

# no_token_piece FILE: no 16-character piece of $TOKEN is in FILE.
no_token_piece() {
  awk -v tok="$TOKEN" '{ text = text $0 "\n" } END {
    for (i = 1; i + 15 <= length(tok); i++)
      if (index(text, substr(tok, i, 16))) { print "token piece at " i; exit 1 }
  }' "$1" || fail "$1 holds part of the token"
}

# op's error text reaches the agent only with the values the call handled
# (given, generated, the item's own, nested ones too: password history,
# the TOTP code) and the token cut out, even a token long enough to cross
# the 500-character cut (N16, N17).
test_errors_never_carry_values() {
  setup
  TOKEN="ops_$(seq 1000 1200 | tr -d '\n')"
  touch "$T/fake-fail"
  opmcp --allow-write --write-vault Agents --write-environment staging -- "$init" \
    "$(call 2 op_create_item '{"vault":"Agents","title":"t","category":"api_credential","fields":[{"label":"credential","value":"given-value-123"},{"label":"w","generate":true}]}')" \
    "$(call 3 op_update_item '{"reference":"op://Agents/Stripe test/extra/region","value":"us-new-777"}')" \
    "$(call 4 op_set_environment_variable '{"environment":"staging","name":"API_KEY","value":"new-key-456"}')"
  assert_eq "$(is_error 2)$(is_error 3)$(is_error 4)" truetruetrue
  for i in 2 3 4; do
    reply_text "$i" > "$T/e$i"
    assert_contains "$T/e$i" "rejected:"
    assert_contains "$T/e$i" "[hidden]"
  done
  for v in given-value-123 us-new-777 new-key-456; do assert_not_contains "$T/out" "$v"; done
  # The item's other values, nested ones included, were in the edit
  # template op echoed.
  no_leak "$T/out" "$T/err"
  no_token_piece "$T/out"
  for i in 2 3 4; do
    [ "$(reply_text "$i" | wc -m | tr -d ' ')" -le 502 ] || fail "reply $i is longer than the cut"
  done
}

# N6: a selector (an ID, a link) that op resolves to an item in another
# vault is refused before anything is shown or written.
test_items_outside_the_allowed_vault_are_refused() {
  setup
  opmcp --vault Agents --allow-write --write-vault Agents -- "$init" \
    "$(call 2 op_describe_item '{"vault":"Agents","item":"i9"}')" \
    "$(call 3 op_describe_item '{"vault":"Agents","item":"https://start.1password.com/open/i?a=ACCT&v=v2&i=i9&h=example"}')" \
    "$(call 4 op_update_item '{"reference":"op://Agents/i9/password","value":"x"}')" \
    "$(call 5 op_describe_item '{"vault":"Agents","item":"--vault=v2"}')" \
    "$(call 6 op_update_item '{"reference":"op://Agents/-i9/password","value":"x"}')"
  assert_eq "$(is_error 2)$(is_error 3)$(is_error 4)$(is_error 5)$(is_error 6)" truetruetruetruetrue
  for i in 2 3 4; do
    assert_eq "$(reply_text "$i")" "that item is not in vault Agents; only items in the allowed vaults can be used"
  done
  assert_not_contains "$T/out" "Prod DB"
  assert_not_contains "$T/out" "op://Other"
  assert_not_contains "$T/calls" "item edit"
  assert_not_contains "$T/calls" "item get --vault=v2"
  assert_not_contains "$T/calls" "item get -i9"
  assert_eq "$(audit | jq -r 'select(.tool=="op_describe_item").result' | sort -u)" denied
  no_leak "$T/out" "$T/err"
}

# N7: the edit sends the whole item, so the item's version is checked
# again right before writing; a change in between stops the update.
test_update_item_refuses_an_item_changed_meanwhile() {
  setup
  opmcp --allow-write --write-vault Agents -- "$init" \
    "$(call 2 op_update_item '{"reference":"op://Agents/Stripe test/extra/region","value":"us"}')"
  assert_eq "$(is_error 2)" false
  assert_eq "$(grep -c '^item get' "$T/calls")" 2
  assert_contains "$T/calls" "item get i1 --vault v1 --format json"
  rm -f "$T/calls"
  touch "$T/fake-bump"
  opmcp --allow-write --write-vault Agents -- "$init" \
    "$(call 2 op_update_item '{"reference":"op://Agents/Stripe test/extra/region","value":"us"}')"
  assert_eq "$(is_error 2)" true
  assert_contains "$T/out" "the item changed in 1Password while it was being updated; nothing was written"
  assert_not_contains "$T/calls" "item edit"
}

# N5: whoever resolves a stored op:// reference later does it with their
# own access, so a stored value may only point into the allowed vaults.
test_stored_references_stay_in_allowed_vaults() {
  setup
  opmcp --vault Agents --allow-write --write-vault Agents --write-environment staging -- "$init" \
    "$(call 2 op_set_environment_variable '{"environment":"staging","name":"DB","value":"op://Other/Prod DB/password"}')" \
    "$(call 3 op_create_item '{"vault":"Agents","title":"t","category":"secure_note","fields":[{"label":"tpl","value":"pw: {{ op://Private/Bank/password }}"}]}')" \
    "$(call 4 op_update_item '{"reference":"op://Agents/Stripe test/extra/region","value":"op://Other/i9/password"}')" \
    "$(call 5 op_set_environment_variable '{"environment":"staging","name":"KEY","value":"op://Agents/Stripe test/credential"}')"
  assert_eq "$(is_error 2)$(is_error 3)$(is_error 4)$(is_error 5)" truetruetruefalse
  assert_contains "$T/out" 'reference to vault \"Other\", which is not allowed here (allowed: Agents)'
  assert_contains "$T/out" 'reference to vault \"Private\"'
  assert_not_contains "$T/calls" "secret create DB"
  assert_not_contains "$T/calls" "item create"
  assert_not_contains "$T/calls" "item get"
  assert_contains "$T/calls" "secret create KEY"
}

# Tag and category filters are one argv entry each and can't be a flag.
test_list_filters_cant_be_flags() {
  setup
  opmcp -- "$init" "$(call 2 op_list_items '{"vault":"Agents","tag":"--vault=v2"}')" \
    "$(call 3 op_list_items '{"vault":"Agents","category":"Login"}')" \
    "$(call 4 op_create_item '{"vault":"Agents","title":"t","category":"password","tags":["-x"],"fields":[{"label":"password","generate":true}]}')"
  assert_eq "$(is_error 2)$(is_error 3)$(is_error 4)" truefalsetrue
  assert_not_contains "$T/calls" "--vault=v2"
  assert_contains "$T/calls" "item list --vault v1 --format json --categories=Login"
}

# N20: a budget of op runs per server; past it, a clear wait time.
test_op_runs_are_rate_limited() {
  setup
  local reqs=("$init") i
  for i in $(seq 2 41); do reqs+=("$(call "$i" op_list_items '{"vault":"Agents"}')"); done
  opmcp -- "${reqs[@]}"
  assert_eq "$(is_error 2)" false
  assert_eq "$(is_error 41)" true
  assert_contains "$T/out" "rate limited: this server makes at most 30 1Password requests a minute"
  reply_text 41 | grep -qE 'retry in [0-9]+s' || fail "no retry time"
  [ "$(grep -c '^item list' "$T/calls")" -le 30 ] || fail "too many op runs"
}

# N20 and the Environment allowlist: names resolve to IDs at start, so
# allowed and denied calls make no extra `op environment list`, and the
# full list is reused for a while.
test_environment_allowlist_resolves_at_start() {
  setup
  opmcp --environment staging --write-environment staging --allow-write -- "$init" \
    "$(call 2 op_describe_environment '{"environment":"staging"}')" \
    "$(call 3 op_describe_environment '{"environment":"prod"}')" \
    "$(call 4 op_describe_environment '{"environment":"prod"}')" \
    "$(call 5 op_set_environment_variable '{"environment":"e1","name":"A","value":"v"}')"
  assert_eq "$(is_error 2)$(is_error 3)$(is_error 4)$(is_error 5)" falsetruetruefalse
  assert_eq "$(grep -c '^environment list' "$T/calls")" 1
  rm -f "$T/calls"
  opmcp -- "$init" "$(call 2 op_list_environments '{}')" "$(call 3 op_list_environments '{}')" \
    "$(call 4 op_describe_environment '{"environment":"prod"}')"
  assert_eq "$(is_error 4)" false
  assert_eq "$(grep -c '^environment list' "$T/calls")" 1
  opmcp --environment nope -- "$init"
  assert_eq "$(cat "$T/rc")" 2
  assert_contains "$T/err" "--environment nope: the service account can't see an Environment by that name or ID"
}

# A server ended by a signal leaves its run folder; the next start removes
# folders whose process is gone.
test_stale_run_folders_are_removed() {
  setup
  mkdir -p "$T/cache/sbx-tools/op-mcp/run-999999" "$T/cache/sbx-tools/op-mcp/run-$$"
  opmcp -- "$init"
  assert_no_file "$T/cache/sbx-tools/op-mcp/run-999999"
  [ -d "$T/cache/sbx-tools/op-mcp/run-$$" ] || fail "a live server's folder was removed"
}

# --- phase 3: Environments

test_lists_and_describes_environments() {
  setup
  opmcp --environment staging -- "$init" "$(call 2 op_list_environments '{}')" \
    "$(call 3 op_describe_environment '{"environment":"staging"}')" \
    "$(call 4 op_describe_environment '{"environment":"prod"}')"
  assert_eq "$(reply_text 2)" "staging (e1)"
  assert_eq "$(reply_text 3)" "staging (e1):
  API_KEY
  LOG_LEVEL"
  assert_contains "$T/calls" "environment secret list e1 --format json"
  assert_not_contains "$T/calls" "--reveal"
  no_leak "$T/out"
  assert_eq "$(is_error 4)" true
  assert_contains "$T/out" "Environment prod is not allowed here (allowed: staging)"
}

test_environments_need_the_cli_beta() {
  setup
  touch "$T/fake-stable"
  opmcp -- "$init" "$(call 2 op_list_environments '{}')"
  assert_eq "$(is_error 2)" true
  assert_contains "$T/out" "need the 1Password CLI beta"
  assert_contains "$T/out" "--op-bin"
}

test_environment_writes_need_flags() {
  setup
  opmcp -- "$init" "$(call 2 op_create_environment '{"name":"x"}')" \
    "$(call 3 op_set_environment_variable '{"environment":"staging","name":"A","value":"v"}')"
  assert_eq "$(is_error 2)$(is_error 3)" truetrue
  assert_contains "$T/out" "creating Environments is off"
  assert_contains "$T/out" "writes to Environment staging are off"
  opmcp --allow-write --write-environment staging -- "$init" "$list" \
    "$(call 3 op_set_environment_variable '{"environment":"prod","name":"A","value":"v"}')"
  assert_eq "$(reply 2 | jq -r '[.tools[].name|select(test("environment"))]|join(",")')" \
    op_list_environments,op_describe_environment,op_set_environment_variable
  assert_contains "$T/out" "writes to Environment prod are off"
  assert_not_contains "$T/calls" "secret create"
}

test_sets_environment_variables_through_stdin() {
  setup
  opmcp --allow-write --write-environment staging -- "$init" \
    "$(call 2 op_set_environment_variable '{"environment":"staging","name":"API_KEY","value":"new-key-456"}')" \
    "$(call 3 op_set_environment_variable '{"environment":"staging","name":"WEBHOOK_SECRET","generate":true,"concealed":true}')" \
    "$(call 4 op_set_environment_variable '{"environment":"staging","name":"bad-name","value":"x"}')"
  assert_eq "$(reply_text 2)" "Changed API_KEY in Environment staging."
  assert_eq "$(reply_text 3)" "Added WEBHOOK_SECRET in Environment staging to a generated value."
  assert_eq "$(is_error 4)" true
  assert_contains "$T/calls" "environment secret edit API_KEY - --environment e1 --concealed=true --format json"
  assert_contains "$T/calls" "environment secret create WEBHOOK_SECRET - --environment e1 --concealed=true --format json"
  assert_eq "$(jq -r .value "$T/stdin-env-API_KEY")" new-key-456
  gen="$(jq -r .value "$T/stdin-env-WEBHOOK_SECRET")"
  assert_eq "${#gen}" 32
  for f in "$T/calls" "$T/out" "$T/cache/sbx-tools/op-mcp/audit.log"; do
    assert_not_contains "$f" new-key-456
    assert_not_contains "$f" "$gen"
  done
}

test_created_environment_becomes_writable() {
  setup
  opmcp --allow-write --allow-create-environment --environment staging -- "$init" \
    "$(call 2 op_create_environment '{"name":"preview"}')" \
    "$(call 3 op_set_environment_variable '{"environment":"preview","name":"A","value":"v"}')" \
    "$(call 4 op_list_environments '{}')" \
    "$(call 5 op_create_environment '{"name":"--help"}')"
  assert_eq "$(reply_text 2)" "Created Environment preview (e9)."
  assert_eq "$(is_error 3)" false
  assert_contains "$T/calls" "environment secret create A - --environment e9"
  assert_eq "$(reply_text 4)" "staging (e1)
preview (e9) [write]"
  assert_eq "$(is_error 5)" true
  assert_not_contains "$T/calls" "create --help"
}

# --- vaults the agent creates (op_create_vault: always listed, no flag; the
# service account's own permissions are the control)

test_create_vault_and_item_tools_are_always_listed() {
  setup
  opmcp -- "$init" "$list"
  assert_eq "$(reply 2 | jq -r '[.tools[].name|select(test("^op_create_(vault|item)$|^op_update_item$"))]|join(",")')" \
    op_create_vault,op_create_item,op_update_item
}

# No flags: the agent creates a vault and writes items into it. Existing
# vaults stay read-only.
test_created_vault_is_writable_without_allow_write() {
  setup
  opmcp --vault Agents -- "$init" \
    "$(call 2 op_create_vault '{"name":"Agent scratch","description":"made by an agent","icon":"vault-door"}')" \
    "$(call 3 op_create_item '{"vault":"Agent scratch","title":"Webhook","category":"password","fields":[{"label":"password","generate":true}]}')" \
    "$(call 4 op_list_vaults '{}')" \
    "$(call 5 op_list_items '{"vault":"v3"}')" \
    "$(call 6 op_create_item '{"vault":"Agents","title":"t","category":"password","fields":[{"label":"password","generate":true}]}')" \
    "$(call 7 op_update_item '{"reference":"op://Agents/Stripe test/credential","generate":true}')" \
    "$(call 8 op_list_items '{"vault":"Other"}')"
  assert_eq "$(reply_text 2)" "Created vault Agent scratch (v3)."
  assert_contains "$T/calls" "vault create --format json --description=made by an agent --icon=vault-door -- Agent scratch"
  assert_not_contains "$T/calls" "allow-admins-to-manage"
  # The duplicate check ran on a fresh list, right before the create.
  assert_eq "$(grep -E '^vault (list --format|create)' "$T/calls" | cut -d' ' -f1-2 | tr '\n' ';')" "vault list;vault list;vault create;"
  assert_eq "$(is_error 3)" false
  assert_contains "$T/calls" "item create --vault v3 --format json -"
  assert_eq "$(grep -c '^item create' "$T/calls")" 1
  assert_eq "$(reply_text 4)" "Agents (v1)
Agent scratch (v3) [write]"
  assert_eq "$(is_error 5)" false
  assert_contains "$T/calls" "item list --vault v3 --format json"
  # A vault the user didn't make writable stays read-only; Other stays out.
  assert_eq "$(is_error 6)$(is_error 7)$(is_error 8)" truetruetrue
  assert_contains "$T/out" "writes to vault Agents are off"
  assert_not_contains "$T/calls" "item edit"
  assert_contains "$T/out" "vault Other is not allowed here (allowed: Agents, Agent scratch)"
  assert_eq "$(audit | jq -c 'select(.tool=="op_create_vault")|[.name,.description,.icon,.result]')" \
    '["Agent scratch","made by an agent","vault-door","ok"]'
  no_leak "$T/out" "$T/cache/sbx-tools/op-mcp/audit.log"
}

# With --allow-write the --write-vault vaults are writable too, as before,
# and still nothing else.
test_created_vault_and_write_vaults_with_allow_write() {
  setup
  opmcp --allow-write --write-vault Agents -- "$init" \
    "$(call 2 op_create_vault '{"name":"Agent scratch"}')" \
    "$(call 3 op_create_item '{"vault":"Agent scratch","title":"a","category":"password","fields":[{"label":"password","generate":true}]}')" \
    "$(call 4 op_create_item '{"vault":"Agents","title":"b","category":"password","fields":[{"label":"password","generate":true}]}')" \
    "$(call 5 op_create_item '{"vault":"Other","title":"c","category":"password","fields":[{"label":"password","generate":true}]}')" \
    "$(call 6 op_list_vaults '{}')"
  assert_eq "$(is_error 3)$(is_error 4)$(is_error 5)" falsefalsetrue
  assert_contains "$T/calls" "vault create --format json -- Agent scratch"
  assert_contains "$T/out" "writes to vault Other are off"
  assert_eq "$(reply_text 6)" "Agents (v1) [write]
Other (v2)
Agent scratch (v3) [write]"
}

# An agent can't "create" its way into a vault that exists: a name (or ID)
# the service account already sees is refused before `op vault create`.
test_create_vault_refuses_an_existing_name() {
  setup
  opmcp --vault Agents -- "$init" \
    "$(call 2 op_create_vault '{"name":"other"}')" \
    "$(call 3 op_create_vault '{"name":"v2"}')" \
    "$(call 4 op_create_vault '{"name":"AGENTS"}')" \
    "$(call 5 op_create_vault '{"name":"Scratch"}')" \
    "$(call 6 op_create_vault '{"name":"scratch"}')" \
    "$(call 7 op_list_vaults '{}')"
  assert_eq "$(is_error 2)$(is_error 3)$(is_error 4)$(is_error 5)$(is_error 6)" truetruetruefalsetrue
  assert_eq "$(reply_text 2)" "a vault called other already exists; op_create_vault only makes new vaults, so pick another name"
  assert_eq "$(grep -c '^vault create' "$T/calls")" 1
  assert_eq "$(reply_text 7)" "Agents (v1)
Scratch (v3) [write]"
  assert_eq "$(audit | jq -r 'select(.tool=="op_create_vault").result' | tr '\n' ,)" denied,denied,denied,ok,denied,
}

test_create_vault_arguments_cant_be_flags() {
  setup
  opmcp -- "$init" \
    "$(call 2 op_create_vault '{"name":"-x"}')" \
    "$(call 3 op_create_vault '{"name":"--allow-admins-to-manage=true"}')" \
    "$(call 4 op_create_vault '{"name":"a\nb"}')" \
    "$(call 5 op_create_vault "$(jq -cn '{name:("x"*201)}')")" \
    "$(call 6 op_create_vault '{"name":"ok","icon":"--help"}')" \
    "$(call 7 op_create_vault '{"name":"ok","description":"a\u0000b"}')" \
    "$(call 8 op_create_vault '{}')"
  assert_eq "$(is_error 2)$(is_error 3)$(is_error 4)$(is_error 5)$(is_error 6)$(is_error 7)$(is_error 8)" \
    truetruetruetruetruetruetrue
  assert_contains "$T/out" "name must be 1 to 200 printable characters, not starting with -"
  assert_contains "$T/out" "icon must be one of airplane,"
  assert_not_contains "$T/calls" "vault create"
}

# A service account made without --can-create-vaults: a clear error, op's
# text scrubbed of the token, and no vault added.
test_create_vault_without_the_permission() {
  setup
  touch "$T/fake-no-create"
  opmcp -- "$init" \
    "$(call 2 op_create_vault '{"name":"Scratch"}')" \
    "$(call 3 op_list_vaults '{}')" \
    "$(call 4 op_create_item '{"vault":"Scratch","title":"t","category":"password","fields":[{"label":"password","generate":true}]}')"
  assert_eq "$(is_error 2)" true
  reply_text 2 > "$T/e2"
  assert_contains "$T/e2" "this service account token has no permission to create vaults"
  assert_contains "$T/e2" "op service-account create NAME --can-create-vaults"
  assert_contains "$T/e2" "(403) Forbidden"
  assert_contains "$T/e2" "[hidden]"
  no_leak "$T/out" "$T/err" "$T/cache/sbx-tools/op-mcp/audit.log"
  assert_eq "$(reply_text 3)" "Agents (v1)
Other (v2)"
  assert_eq "$(is_error 4)" true
  assert_not_contains "$T/calls" "item create"
  assert_eq "$(audit | jq -r 'select(.tool=="op_create_vault").result')" error
}

# Only the ID op returns is allowed, and never one that already existed.
test_create_vault_never_takes_over_an_existing_id() {
  setup
  echo v1 > "$T/fake-create-id"
  opmcp --vault Agents -- "$init" \
    "$(call 2 op_create_vault '{"name":"Fresh"}')" \
    "$(call 3 op_create_item '{"vault":"Agents","title":"t","category":"password","fields":[{"label":"password","generate":true}]}')" \
    "$(call 4 op_list_vaults '{}')"
  assert_eq "$(is_error 2)$(is_error 3)" truetrue
  assert_contains "$T/out" "op returned the ID of a vault that already existed; it was not made writable"
  assert_eq "$(reply_text 4)" "Agents (v1)"
  assert_not_contains "$T/calls" "item create"
}

# Any other op failure is shown as op said it, scrubbed, without the hint.
test_create_vault_other_errors_pass_through() {
  setup
  echo other > "$T/fake-no-create"
  opmcp -- "$init" "$(call 2 op_create_vault '{"name":"Scratch"}')"
  assert_eq "$(is_error 2)" true
  assert_contains "$T/out" "vault name is reserved"
  assert_not_contains "$T/out" "can-create-vaults"
  assert_not_contains "$T/out" "$TOKEN"
}

# --- op-mcp add: register with sbx

# fake_sbx [REGISTERED-NAME...]: an sbx that records its calls in
# $T/sbx-calls and lists the given servers.
fake_sbx() {
  local names
  names=$(printf '%s\n' "$@" | jq -R . | jq -sc 'map(select(length>0)|{name:.})')
  cat > "$T/bin/sbx" <<SH
#!/bin/sh
printf '%s\n' "\$*" >> '$T/sbx-calls'
[ "\$1 \$2" = "mcp ls" ] && echo '$names'
exit 0
SH
  chmod +x "$T/bin/sbx"
  ln -sf "$SCRIPT" "$T/bin/sbx-tools"
}

# add ARGS...: run `op-mcp add`, stdout to $T/out, stderr to $T/err. The
# caller's OP_SERVICE_ACCOUNT_TOKEN is removed; set ADD_TOKEN to pass one.
add() {
  local tok=()
  if [ -n "${ADD_TOKEN+x}" ]; then tok=("OP_SERVICE_ACCOUNT_TOKEN=$ADD_TOKEN"); fi
  set +e
  env -u OP_SERVICE_ACCOUNT_TOKEN HOME="$T/home" XDG_CACHE_HOME="$T/cache" PATH="$T/bin:$PATH" \
    SBX_BIN="$T/bin/sbx" ${tok[@]+"${tok[@]}"} \
    "$SCRIPT" op-mcp add "$@" > "$T/out" 2> "$T/err" < /dev/null
  echo $? > "$T/rc"
  set -e
}
# token_nowhere: the token is in no output, sbx call or file sbx-tools
# wrote (the fake op's own record, $T/envs, is where it should be).
token_nowhere() {
  local f
  for f in "$T/out" "$T/err" "$T/sbx-calls"; do
    [ -f "$f" ] && assert_not_contains "$f" "$TOKEN"
  done
  if grep -rqF -- "$TOKEN" "$T/cache" "$T/home" 2>/dev/null; then fail "token written to disk"; fi
}

REF='op://Private/sbx agents/credential'

test_add_checks_then_registers() {
  setup; fake_sbx
  add --token-ref "$REF" --vault Agents --write-vault Agents
  assert_eq "$(cat "$T/rc")" 0
  assert_contains "$T/err" "OK: signed in as a service account. Vaults: Agents (read and write)."
  assert_contains "$T/sbx-calls" "mcp add 1password --command $T/bin/sbx-tools --args op-mcp,--allow-write,--token-ref,$REF,--vault,Agents,--write-vault,Agents"
  assert_contains "$T/out" "sbx run claude --static-mcp 1password"
  # The check signs in as the service account read with your own op.
  assert_contains "$T/calls" "read --no-newline $REF"
  assert_contains "$T/calls" "whoami --format json"
  for f in "$T/out" "$T/err" "$T/sbx-calls"; do assert_not_contains "$f" ops_from_ref; done
}

test_add_write_vault_joins_the_allowed_vaults() {
  setup; fake_sbx
  add --dry-run --token-ref "$REF" --vault Other --write-vault Agents --name web
  assert_eq "$(cat "$T/rc")" 0
  assert_contains "$T/out" "--vault,Other,--vault,Agents,--write-vault,Agents,--name,web'"
  assert_no_file "$T/sbx-calls"
  assert_no_file "$T/calls"
}

test_add_quotes_commas_for_sbx() {
  setup; fake_sbx
  add --dry-run --token-ref 'op://Private/a,b/credential'
  assert_contains "$T/out" '--args '"'"'op-mcp,--token-ref,"op://Private/a,b/credential"'"'"
}

test_add_stops_when_the_check_fails() {
  setup; fake_sbx
  add --token-ref "$REF" --vault Missing
  assert_eq "$(cat "$T/rc")" 2
  assert_contains "$T/err" "--vault Missing: the service account can't see a vault"
  assert_not_contains "$T/sbx-calls" "mcp add"
}

test_add_keeps_an_existing_registration_unless_replace() {
  setup; fake_sbx 1password
  add --token-ref "$REF"
  assert_eq "$(cat "$T/rc")" 2
  assert_contains "$T/err" "already has an MCP server called 1password"
  assert_not_contains "$T/sbx-calls" "mcp add"
  assert_no_file "$T/calls"
  add --token-ref "$REF" --replace
  assert_eq "$(cat "$T/rc")" 0
  assert_eq "$(grep -E '^mcp (rm|add)' "$T/sbx-calls" | cut -d' ' -f1-4 | tr '\n' ';')" "mcp rm --force 1password;mcp add 1password --command;"
  assert_contains "$T/out" "sbx mcp unload 1password --sandbox NAME"
}

test_add_needs_a_token_source() {
  setup; fake_sbx
  add --vault Agents
  assert_eq "$(cat "$T/rc")" 2
  for w in --token-ref --token-file OP_SERVICE_ACCOUNT_TOKEN; do assert_contains "$T/err" "$w"; done
  assert_no_file "$T/calls"
  assert_no_file "$T/sbx-calls"
  # Set but empty counts as unset.
  ADD_TOKEN="" add --vault Agents --dry-run
  assert_eq "$(cat "$T/rc")" 2
  assert_contains "$T/err" OP_SERVICE_ACCOUNT_TOKEN
  assert_no_file "$T/sbx-calls"
}

test_add_token_flags_exclude_each_other() {
  setup; fake_sbx
  printf '%s\n' "$TOKEN" > "$T/tok"; chmod 600 "$T/tok"
  add --token-ref "$REF" --token-file "$T/tok"
  assert_eq "$(cat "$T/rc")" 2
  assert_contains "$T/err" "cannot be used with"
  assert_no_file "$T/sbx-calls"
}

# With no token flag, add checks with OP_SERVICE_ACCOUNT_TOKEN and
# registers no token flag: the server reads the variable from sbx's daemon.
test_add_uses_the_environment_token() {
  setup; fake_sbx
  ADD_TOKEN="$TOKEN" add --vault Agents
  assert_eq "$(cat "$T/rc")" 0
  assert_contains "$T/err" "OK: signed in as a service account. Vaults: Agents (read)."
  assert_contains "$T/envs" "OP_SERVICE_ACCOUNT_TOKEN=$TOKEN"   # the check used it
  assert_eq "$(grep '^mcp add' "$T/sbx-calls")" "mcp add 1password --command $T/bin/sbx-tools --args op-mcp,--vault,Agents"
  assert_not_contains "$T/sbx-calls" "--token"
  assert_contains "$T/err" "sbx's daemon"
  assert_contains "$T/err" "--token-ref or --token-file"
  token_nowhere
}

test_add_dry_run_with_the_environment_token() {
  setup; fake_sbx
  ADD_TOKEN="$TOKEN" add --dry-run --vault Agents
  assert_eq "$(cat "$T/rc")" 0
  assert_contains "$T/out" "--args op-mcp,--vault,Agents"
  assert_not_contains "$T/out" "--token"
  assert_contains "$T/err" "sbx's daemon"
  assert_no_file "$T/calls"
  assert_no_file "$T/sbx-calls"
  token_nowhere
}

test_add_with_a_token_flag_has_no_daemon_note() {
  setup; fake_sbx
  ADD_TOKEN="$TOKEN" add --dry-run --token-ref "$REF"
  assert_eq "$(cat "$T/rc")" 0
  assert_not_contains "$T/err" "daemon"
  assert_not_contains "$T/out" "$TOKEN"
}

test_add_summary_mentions_vault_creation() {
  setup; fake_sbx
  add --token-ref "$REF" --vault Agents
  assert_eq "$(cat "$T/rc")" 0
  assert_contains "$T/err" "Agents may create vaults, if the service account can, and write items in them."
}

run_tests
