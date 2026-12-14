#!/usr/bin/env bash
# Tests for install.sh, against a fake release served from a local folder.
# `sbx-tools setup` itself is tested in sbx-tools-setup.test.sh.
source "$(dirname "$0")/lib.sh"
SCRIPT="$ROOT/install.sh"

# release [SETUP_EXIT]: a fake 9.9.9 release whose binary records its
# arguments; `setup --help` exits SETUP_EXIT (non-zero: an old release).
release() {
  mkdir -p "$T/home" "$T/rel" "$T/pkg"
  cat > "$T/pkg/sbx-tools" <<SH
#!/bin/sh
[ "\$2" = --help ] && exit ${1:-0}
echo "\$*" >> "$T/args"
SH
  chmod +x "$T/pkg/sbx-tools"
  local target
  for target in aarch64-apple-darwin x86_64-apple-darwin aarch64-unknown-linux-musl x86_64-unknown-linux-musl; do
    tar -czf "$T/rel/sbx-tools-9.9.9-$target.tar.gz" -C "$T/pkg" sbx-tools
  done
  (cd "$T/rel" && if command -v sha256sum >/dev/null; then sha256sum ./*.tar.gz; else shasum -a 256 ./*.tar.gz; fi \
    | sed 's#  \./#  #' > SHA256SUMS.txt)
}

install() {
  HOME="$T/home" PATH="/usr/bin:/bin" SBX_TOOLS_BASE_URL="file://$T/rel" \
    sh "$SCRIPT" --version 9.9.9 "$@"
}

test_installs_binary_and_runs_setup() {
  release
  install > "$T/out"
  assert_file "$T/home/.local/bin/sbx-tools"
  assert_eq "$(cat "$T/args")" "setup --path-dir $T/home/.local/bin"
}

test_passes_setup_flags() {
  release
  install --dir "$T/bin" --no-modify-rc --no-sbx-settings --no-skill > /dev/null
  assert_eq "$(cat "$T/args")" "setup --path-dir $T/bin --no-modify-rc --no-sbx-settings --no-skill"
}

test_old_release_without_setup() {
  release 2
  install > "$T/out"
  assert_no_file "$T/args"
  assert_contains "$T/out" "has no setup command"
}

test_rejects_bad_checksum() {
  release
  sed -i.bak 's/^[0-9a-f]/0/' "$T/rel/SHA256SUMS.txt"
  if install > /dev/null 2>&1; then fail "install accepted a bad checksum"; fi
  assert_no_file "$T/home/.local/bin/sbx-tools"
}

run_tests
