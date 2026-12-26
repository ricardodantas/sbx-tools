#!/usr/bin/env bash
# Tests for `sbx-tools mcp refresh` and the setup step that runs it: sbx
# registrations of `sbx-tools mcp` that run an old binary are registered
# again, with the same arguments; nothing else is touched.
source "$(dirname "$0")/lib.sh"
SCRIPT="${SBX_TOOLS:-$ROOT/cli/target/debug/sbx-tools}"
ROOTS='/h/dev, shared'

setup() {
  mkdir -p "$T/home" "$T/bin" "$T/reg" "$T/old"
  # The stable path to this binary, as Homebrew's link or mise's `latest`.
  ln -s "$SCRIPT" "$T/bin/sbx-tools"
  # Fake sbx: records calls; `mcp ls` prints $T/ls.json (built from the
  # registrations in $T/reg), `mcp inspect NAME` prints $T/reg/NAME.json,
  # `mcp add` exits with $T/add-exit (default 0). A sandbox exists while
  # $T/sandboxes/NAME does (`inspect NAME`).
  cat > "$T/sbx" <<SH
#!/bin/sh
echo "\$*" >> "$T/sbx-calls"
[ "\$1" = inspect ] && { [ -f "$T/sandboxes/\$2" ]; exit; }
case "\$1 \$2" in
  "mcp ls") [ -f "$T/ls-fails" ] && { echo "daemon not running" >&2; exit 1; }; cat "$T/ls.json" ;;
  "mcp inspect") cat "$T/reg/\$3.json" ;;
  "mcp add") exit "\$(cat "$T/add-exit" 2>/dev/null || echo 0)" ;;
  "settings get") echo '["ghcr.io/ricardodantas/sbx-tools/"]' ;;
esac
exit 0
SH
  chmod +x "$T/sbx"
  echo '[]' > "$T/ls.json"
}

# reg NAME TYPE COMMAND [ARGS...]: a registration as sbx mcp inspect shows it.
reg() {
  local name="$1" type="$2"; shift 2
  # Through jq -R, since jq's --args takes words like --vault as options.
  { [ $# -eq 0 ] || printf '%s\n' "$@"; } | jq -R . | jq -s --arg n "$name" --arg t "$type" \
    'if . == [] then {name: $n, type: $t}
     else {name: $n, type: $t, command: ., requires_oauth: false, resolved_command: .[0]} end' \
    > "$T/reg/$name.json"
  jq --arg n "$name" --arg t "$type" '. + [{name: $n, transport: "local stdio", status: "ready", type: $t}]' \
    "$T/ls.json" > "$T/ls.tmp" && mv "$T/ls.tmp" "$T/ls.json"
}

sbxt() {
  env HOME="$T/home" PATH="$T/bin:/usr/bin:/bin" SBX_BIN="$T/sbx" "$SCRIPT" "$@"
}

adds() { grep '^mcp add' "$T/sbx-calls" || true; }

# A versioned binary of another release, as mise's installs/<tool>/<version>.
old_binary() { mkdir -p "$T/old/1.9.0"; cp "$SCRIPT" "$T/old/1.9.0/sbx-tools"; echo "$T/old/1.9.0/sbx-tools"; }

test_reregisters_an_old_binary_with_the_same_args() {
  setup
  old="$(old_binary)"
  reg sbx-tools local "$old" mcp --allow-root "$ROOTS" --rex
  sbxt mcp refresh > "$T/out"
  # A comma in an argument is quoted, as sbx reads --args as CSV.
  assert_eq "$(adds)" "mcp add sbx-tools --command $T/bin/sbx-tools --args mcp,--allow-root,\"$ROOTS\",--rex"
  assert_contains "$T/out" "sbx-tools: registered again to run $T/bin/sbx-tools (was $old)"
  assert_contains "$T/out" "sbx mcp load sbx-tools --sandbox SANDBOX"
  # The server's own flags are never printed.
  assert_not_contains "$T/out" "$ROOTS"
  assert_not_contains "$T/sbx-calls" "mcp rm"
}

# --rex does nothing now, but the registrations that `run --rex` made keep
# it: refresh changes no arguments, and the server accepts the flag.
test_a_registration_with_rex_is_refreshed_like_any_other() {
  setup
  mkdir -p "$T/sandboxes"; touch "$T/sandboxes/claude-app" "$T/sandboxes/omp-app"
  reg sbx-tools-claude-app local "$(old_binary)" mcp --caller claude-app --rex
  reg sbx-tools-omp-app local "$T/bin/sbx-tools" mcp --caller omp-app --rex
  reg sbx-tools-omp-old local "$T/bin/sbx-tools" mcp --caller omp-old --rex
  sbxt mcp refresh > "$T/out"
  assert_eq "$(adds)" "mcp add sbx-tools-claude-app --command $T/bin/sbx-tools --args mcp,--caller,claude-app,--rex"
  assert_contains "$T/sbx-calls" "mcp load sbx-tools-claude-app --sandbox claude-app"
  assert_contains "$T/out" "sbx-tools-omp-app: up to date"
  assert_eq "$(grep '^mcp rm' "$T/sbx-calls")" "mcp rm --force sbx-tools-omp-old"
}

# The registrations `sbx-tools run` makes, one per sandbox (plan 1.3).
test_removes_a_sandboxs_registration_once_the_sandbox_is_gone() {
  setup
  mkdir -p "$T/sandboxes"; touch "$T/sandboxes/claude-app"
  reg sbx-tools-claude-app local "$T/bin/sbx-tools" mcp --caller claude-app
  reg sbx-tools-omp-old local "$T/bin/sbx-tools" mcp --caller omp-old
  # Not one sbx-tools run made: the name and the --caller differ.
  reg mine local "$T/bin/sbx-tools" mcp --caller omp-old
  reg sbx-tools local "$T/bin/sbx-tools" mcp --allow-root "$T/home/dev"
  sbxt mcp refresh --dry-run > "$T/out"
  assert_contains "$T/out" "sbx-tools-omp-old: would remove it (its sandbox omp-old is gone)"
  assert_not_contains "$T/sbx-calls" "mcp rm"
  sbxt mcp refresh > "$T/out"
  assert_eq "$(grep '^mcp rm' "$T/sbx-calls")" "mcp rm --force sbx-tools-omp-old"
  assert_contains "$T/out" "sbx-tools-omp-old: removed (its sandbox omp-old is gone)"
  assert_contains "$T/out" "sbx-tools-claude-app: up to date"
}

test_loads_a_sandboxs_registration_again_after_registering_it_again() {
  setup
  mkdir -p "$T/sandboxes"; touch "$T/sandboxes/claude-app"
  reg sbx-tools-claude-app local "$(old_binary)" mcp --caller claude-app
  sbxt mcp refresh > "$T/out"
  assert_eq "$(adds)" "mcp add sbx-tools-claude-app --command $T/bin/sbx-tools --args mcp,--caller,claude-app"
  assert_contains "$T/sbx-calls" "mcp load sbx-tools-claude-app --sandbox claude-app"
  assert_contains "$T/out" "sbx-tools-claude-app: loaded into claude-app again"
  # Loaded already, so no hint to load it by hand.
  assert_not_contains "$T/out" "--sandbox SANDBOX"
}

test_reregisters_a_binary_that_is_gone() {
  setup
  reg sbx-tools local "$T/old/1.8.0/sbx-tools" mcp --allow-root "$T/home/dev"
  sbxt mcp refresh > "$T/out"
  assert_eq "$(adds)" "mcp add sbx-tools --command $T/bin/sbx-tools --args mcp,--allow-root,$T/home/dev"
  assert_contains "$T/out" "$T/old/1.8.0/sbx-tools no longer exists"
}

test_leaves_current_by_name_and_launcher_registrations_alone() {
  setup
  reg current-one local "$T/bin/sbx-tools" mcp
  reg by-name local sbx-tools mcp --allow-root "$T/home/dev"
  mkdir -p "$T/shims"
  printf '#!/bin/sh\nexec sbx-tools "$@"\n' > "$T/shims/sbx-tools"
  chmod +x "$T/shims/sbx-tools"
  reg shim-one local "$T/shims/sbx-tools" mcp
  sbxt mcp refresh > "$T/out"
  assert_eq "$(adds)" ""
  assert_contains "$T/out" "current-one: up to date ($T/bin/sbx-tools)"
  assert_contains "$T/out" "by-name: registered by name (sbx-tools), so sbx finds the upgraded one"
  assert_contains "$T/out" "shim-one: runs $T/shims/sbx-tools, which picks the sbx-tools to start"
  assert_not_contains "$T/out" "sbx mcp load"
}

test_never_touches_other_servers() {
  setup
  old="$(old_binary)"
  reg other-server local /usr/local/bin/other-server mcp
  reg run-not-mcp local "$old" run omp
  reg remote-one remote
  sbxt mcp refresh > "$T/out"
  assert_eq "$(adds)" ""
  assert_not_contains "$T/sbx-calls" "inspect remote-one"
  assert_contains "$T/out" "No sbx-tools servers are registered"
}

test_dry_run_changes_nothing() {
  setup
  old="$(old_binary)"
  reg sbx-tools local "$old" mcp --allow-root "$ROOTS"
  sbxt mcp refresh --dry-run > "$T/out"
  assert_eq "$(adds)" ""
  assert_contains "$T/out" "sbx-tools: would register it again to run $T/bin/sbx-tools (was $old)"
  assert_not_contains "$T/out" "$ROOTS"
}

test_names_limit_what_is_refreshed() {
  setup
  old="$(old_binary)"
  reg one-box local "$old" mcp
  reg two-box local "$old" mcp
  reg other-server local /usr/local/bin/other-server
  sbxt mcp refresh two-box other-server > "$T/out"
  assert_eq "$(adds)" "mcp add two-box --command $T/bin/sbx-tools --args mcp"
  assert_contains "$T/out" "other-server: not an sbx-tools server; left alone"
  if sbxt mcp refresh no-such-box > "$T/out" 2>&1; then fail "refresh accepted an unknown name"; fi
  assert_contains "$T/out" "no local MCP server called no-such-box"
}

test_without_a_stable_path_registers_the_running_binary() {
  setup
  old="$(old_binary)"
  # The sbx-tools on PATH is another copy, so it isn't this binary.
  rm "$T/bin/sbx-tools"
  cp "$SCRIPT" "$T/bin/sbx-tools"
  reg sbx-tools local "$old" mcp
  sbxt mcp refresh > "$T/out"
  assert_eq "$(adds)" "mcp add sbx-tools --command $SCRIPT --args mcp"
}

test_a_failed_add_is_reported() {
  setup
  old="$(old_binary)"
  reg sbx-tools local "$old" mcp
  echo 1 > "$T/add-exit"
  if sbxt mcp refresh > "$T/out" 2>&1; then fail "refresh hid a failed sbx mcp add"; fi
  assert_contains "$T/out" "sbx-tools: couldn't register it again"
  assert_not_contains "$T/out" "sbx mcp load sbx-tools"
}

test_the_mcp_server_still_starts() {
  setup
  # `mcp` with server flags and no subcommand is still the server.
  printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}' \
    | sbxt mcp --allow-root "$T/home" > "$T/out"
  assert_contains "$T/out" '"serverInfo"'
}

run_setup() {
  sbxt setup --no-modify-rc --no-skill "$@"
}

test_setup_registers_old_binaries_again() {
  setup
  old="$(old_binary)"
  reg delegate local "$old" mcp --allow-root "$ROOTS"
  reg sbx-tools local sbx-tools mcp
  run_setup > "$T/out"
  assert_eq "$(adds)" "mcp add delegate --command $T/bin/sbx-tools --args mcp,--allow-root,\"$ROOTS\""
  assert_contains "$T/out" "mcp: delegate: registered again"
  assert_contains "$T/out" "mcp: sbx-tools: registered by name (sbx-tools)"
  assert_contains "$T/out" "keeps the old version until you load it again"
  assert_not_contains "$T/out" "$ROOTS"
  assert_not_contains "$T/sbx-calls" "mcp rm"
}

test_setup_says_nothing_without_sbx_tools_servers() {
  setup
  reg other-server local /usr/local/bin/other-server
  run_setup > "$T/out"
  assert_not_contains "$T/out" "mcp:"
}

test_setup_only_warns_when_sbx_cant_list_servers() {
  setup
  touch "$T/ls-fails"
  run_setup > "$T/out"
  assert_contains "$T/out" "mcp: couldn't check sbx's MCP registrations"
  assert_contains "$T/out" "run: sbx-tools mcp refresh"
  assert_contains "$T/out" "Done. Open a new terminal"
}

test_setup_flag_skips_the_step() {
  setup
  old="$(old_binary)"
  reg sbx-tools local "$old" mcp
  run_setup --no-mcp-refresh > "$T/out"
  assert_not_contains "$T/sbx-calls" "mcp "
}

run_tests
