#!/usr/bin/env bash
# Tests for install.sh, against a fake release served from a local folder.
# `sbx-tools setup` itself is tested in sbx-tools-setup.test.sh.
source "$(dirname "$0")/lib.sh"
SCRIPT="$ROOT/install.sh"

# release [SETUP_EXIT [MEMBERS]]: a fake 9.9.9 release whose binary records
# its arguments; `setup --help` exits SETUP_EXIT (non-zero: an old release).
# The archives are packed as cli-release.yml packs them (`tar -C DIR -czf
# OUT .`, so members are ./sbx-tools, ./LICENSE ...), or with the plain
# member names MEMBERS when given.
release() {
  mkdir -p "$T/home" "$T/rel" "$T/pkg"
  cat > "$T/pkg/sbx-tools" <<SH
#!/bin/sh
[ "\$2" = --help ] && exit ${1:-0}
echo "\$*" >> "$T/args"
SH
  chmod +x "$T/pkg/sbx-tools"
  echo license > "$T/pkg/LICENSE"
  echo readme > "$T/pkg/README.md"
  local target
  for target in aarch64-apple-darwin x86_64-apple-darwin aarch64-unknown-linux-musl x86_64-unknown-linux-musl; do
    # shellcheck disable=SC2086 # MEMBERS is a word list
    tar -C "$T/pkg" -czf "$T/rel/sbx-tools-9.9.9-$target.tar.gz" ${2:-.}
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

test_installs_from_an_archive_without_dot_slash_members() {
  release 0 "sbx-tools LICENSE"
  install > "$T/out"
  assert_file "$T/home/.local/bin/sbx-tools"
  assert_no_file "$T/home/.local/bin/LICENSE"
}

test_installs_only_the_binary() {
  release
  install > "$T/out"
  assert_eq "$(ls -A "$T/home/.local/bin")" "sbx-tools"
}

test_passes_setup_flags() {
  release
  install --dir "$T/bin" --no-modify-rc --no-sbx-settings --no-skill > /dev/null
  assert_eq "$(cat "$T/args")" "setup --path-dir $T/bin --no-modify-rc --no-sbx-settings --no-skill"
}

test_relative_dir_is_passed_to_setup_as_absolute() {
  release
  mkdir -p "$T/cwd"
  (cd "$T/cwd" && install --dir bin) > /dev/null
  assert_file "$T/cwd/bin/sbx-tools"
  assert_eq "$(cat "$T/args")" "setup --path-dir $T/cwd/bin"
}

# Without SBX_TOOLS_BASE_URL every download is from GitHub over https. A
# fake curl records its arguments and serves the files from $T/rel.
test_github_downloads_refuse_other_protocols() {
  release
  mkdir -p "$T/fakebin"
  cat > "$T/fakebin/curl" <<SH
#!/bin/sh
echo "\$*" >> "$T/curl-calls"
out=
while [ \$# -gt 1 ]; do [ "\$1" = -o ] && out="\$2"; shift; done
cp "$T/rel/\$(basename "\$1")" "\$out"
SH
  chmod +x "$T/fakebin/curl"
  HOME="$T/home" PATH="$T/fakebin:/usr/bin:/bin" sh "$SCRIPT" --version 9.9.9 > /dev/null
  assert_file "$T/home/.local/bin/sbx-tools"
  assert_eq "$(grep -c "https://github.com/" "$T/curl-calls")" 2
  assert_eq "$(grep -vc -- "--proto =https --proto-redir =https" "$T/curl-calls")" 0 "calls without https-only:"
}

test_old_release_without_setup() {
  release 2
  install > "$T/out"
  assert_no_file "$T/args"
  assert_contains "$T/out" "has no setup command"
}

test_rejects_bad_checksum() {
  release
  sed -i.bak 's/^[0-9a-f]/x/' "$T/rel/SHA256SUMS.txt"
  if install > /dev/null 2>&1; then fail "install accepted a bad checksum"; fi
  assert_no_file "$T/home/.local/bin/sbx-tools"
}

run_tests
