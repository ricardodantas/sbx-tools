#!/usr/bin/env bash
# Tests for shared/bin/sbx-agent, the `omp` and `agy` on PATH in the
# templates (links to it; the real binaries are in libexec).
source "$(dirname "$0")/lib.sh"
SHIM="$ROOT/shared/bin/sbx-agent"

# $T/bin: omp and agy linked to the shim, and a copy of the real
# sbx-launch. $T/libexec: fake real binaries that record their arguments.
setup() {
  mkdir -p "$T/bin" "$T/libexec" "$T/home" "$T/store"
  ln -s "$SHIM" "$T/bin/omp"
  ln -s "$SHIM" "$T/bin/agy"
  cp "$ROOT/shared/bin/sbx-launch" "$T/bin/sbx-launch"
  for a in omp agy; do
    printf '#!/bin/sh\necho "real-%s $*" >> "%s/events"\n' "$a" "$T" > "$T/libexec/$a"
    chmod +x "$T/libexec/$a"
  done
  printf '#!/bin/sh\necho synced >> "%s/events"\n' "$T" > "$T/bin/fake-sync"
  chmod +x "$T/bin/fake-sync"
  printf '%s\n' "@omp" > "$T/auth-files"
  echo boot-1 > "$T/boot_id"
}

# agent NAME [ARGS...]: run the linked NAME as `sbx exec SANDBOX NAME` would.
agent() {
  local name="$1"; shift
  env -u SBX_LAUNCHED -u SBX_LAUNCH_SYNC -u ANTHROPIC_API_KEY -u ANTHROPIC_OAUTH_TOKEN \
    -u SBX_CRED_ANTHROPIC_MODE -u MCP_GATEWAY_URL \
    HOME="$T/home" PATH="$T/bin:$PATH" SBX_AGENT_LIBEXEC="$T/libexec" \
    SBX_AUTH_DIR="$T/store" SBX_HOST_AUTH="$T/hostauth" SBX_AUTH_FILES="$T/auth-files" \
    SBX_CONFIG_SYNC=fake-sync SBX_AGENT_ENV="$T/agent.env" SBX_ANTHROPIC_PROBE=off \
    SBX_LAUNCH_RUN="$T/run" SBX_BOOT_ID_FILE="$T/boot_id" "$T/bin/$name" "$@"
}

# Outside sbx-launch: the shim starts sbx-launch for its own name, which
# runs the setup once and then the real binary with the arguments.
test_runs_the_agent_through_sbx_launch() {
  setup
  printf 'ANTHROPIC_OAUTH_TOKEN=placeholder\n' > "$T/agent.env"
  printf '#!/bin/sh\necho "real-omp $* key=$ANTHROPIC_OAUTH_TOKEN launched=$SBX_LAUNCHED" >> "%s/events"\n' "$T" > "$T/libexec/omp"
  agent omp -p "two words"
  assert_eq "$(head -n 2 "$T/events" | tr '\n' '|')" "synced|real-omp -p two words key=placeholder launched=1|"
}

# sbx-launch's own `omp auth export` (and import) reach the real binary,
# not a second launch.
test_omp_calls_inside_launch_reach_the_real_binary() {
  setup
  agent omp --version
  assert_eq "$(grep -c synced "$T/events")" 1
  assert_contains "$T/events" "real-omp --version"
  assert_contains "$T/events" "real-omp auth export"
}

# `cat f | sbx exec -i NAME omp -p ...`: the setup (config sync, omp auth
# import) leaves stdin alone, so the agent reads the piped input.
test_piped_stdin_reaches_the_agent_through_the_shim() {
  setup
  printf '#!/bin/sh\ncat > /dev/null\necho synced >> "%s/events"\n' "$T" > "$T/bin/fake-sync"
  cat > "$T/libexec/omp" <<SH
#!/bin/sh
case "\$1" in
  auth) cat > /dev/null ;;
  *) cat > "$T/seen" ;;
esac
SH
  echo creds > "$T/store/omp-auth.json"
  printf 'from a pipe\n' | agent omp -p task
  assert_eq "$(cat "$T/seen")" "from a pipe"
}

test_inside_a_launch_runs_the_real_binary() {
  setup
  SBX_LAUNCHED=1 HOME="$T/home" SBX_AGENT_LIBEXEC="$T/libexec" PATH="$T/bin:$PATH" "$T/bin/agy" -p hi
  assert_eq "$(cat "$T/events")" "real-agy -p hi"
}

test_passes_the_exit_code() {
  setup
  printf '#!/bin/sh\nexit 5\n' > "$T/libexec/agy"
  set +e
  agent agy
  rc=$?
  set -e
  assert_eq "$rc" 5
}

# `sbx exec` beside a running session: config sync already ran this boot,
# so it is skipped; after a restart (new boot id) it runs again.
test_syncs_once_per_boot() {
  setup
  agent omp --version
  agent agy --version
  assert_eq "$(grep -c synced "$T/events")" 1
  echo boot-2 > "$T/boot_id"
  agent omp --version
  assert_eq "$(grep -c synced "$T/events")" 2
}

test_entrypoint_sync_counts_for_the_boot() {
  setup
  # What the entrypoint runs: sbx-launch omp (sync: always).
  env -u SBX_LAUNCHED HOME="$T/home" PATH="$T/bin:$PATH" SBX_AGENT_LIBEXEC="$T/libexec" \
    SBX_AUTH_DIR="$T/store" SBX_AUTH_FILES="$T/auth-files" SBX_CONFIG_SYNC=fake-sync \
    SBX_AGENT_ENV="$T/agent.env" SBX_ANTHROPIC_PROBE=off SBX_LAUNCH_RUN="$T/run" \
    SBX_BOOT_ID_FILE="$T/boot_id" "$T/bin/sbx-launch" omp
  agent omp --version
  assert_eq "$(grep -c synced "$T/events")" 1
  assert_contains "$T/events" "real-omp --version"
}

test_missing_binary_fails_with_127() {
  setup
  rm "$T/libexec/agy"
  set +e
  agent agy 2> "$T/err"
  rc=$?
  set -e
  assert_eq "$rc" 127
  assert_contains "$T/err" "agy is not installed"
  assert_no_file "$T/events"
}

# Each template links exactly the agents it installs to the shim.
test_dockerfiles_link_each_agent_to_the_shim() {
  setup
  assert_contains "$ROOT/templates/omp/omp.dockerfile" "ln -s sbx-agent /out/omp/bin/omp"
  assert_contains "$ROOT/templates/omp/omp.dockerfile" "ln -s sbx-agent /out/agy/bin/agy"
  assert_contains "$ROOT/templates/agy/agy.dockerfile" "ln -s sbx-agent /out/agy/bin/agy"
  assert_not_contains "$ROOT/templates/agy/agy.dockerfile" "/out/omp"
}

run_tests
