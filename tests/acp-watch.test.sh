#!/usr/bin/env bash
# Tests for scripts/acp-watch, with a fake gh and fake downloads.
source "$(dirname "$0")/lib.sh"
SCRIPT="$ROOT/scripts/acp-watch"
CAA=agentclientprotocol/claude-agent-acp
X64=claude-agent-acp-linux-x64.tar.gz
ARM=claude-agent-acp-linux-arm64.tar.gz

sha() { if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1; }

# setup: a repo with both descriptors and a bare origin; a fake gh that
# answers `api` from $T/api fixtures and `pr list` / `issue list` from JSON
# files; a fake curl that serves $T/dl/<asset name>.
setup() {
  mkdir -p "$T/bin" "$T/api" "$T/dl" "$T/repo/templates/claude-acp" "$T/repo/templates/codex-acp"
  cp "$ROOT/templates/claude-acp/claude-acp.yaml" "$T/repo/templates/claude-acp/"
  cp "$ROOT/templates/codex-acp/codex-acp.yaml" "$T/repo/templates/codex-acp/"
  git init -q --bare "$T/origin.git"
  (cd "$T/repo" && git init -q -b main && git config user.name t && git config user.email t@example.com \
    && git add -A && git commit -q -m init && git remote add origin "$T/origin.git" && git push -q origin main)
  echo '[]' > "$T/prs.json"
  echo '[]' > "$T/issues.json"
  cat > "$T/bin/gh" <<'SH'
#!/usr/bin/env bash
echo "gh $*" >> "$T/gh-calls"
cmd="$1 ${2:-}"; jqx=""; path=""
shift
while [ $# -gt 0 ]; do
  case "$1" in
    --jq) jqx="$2"; shift ;;
    -H|--state|--limit|--json|--search|--base|--head|--title|--body-file|--body|--comment) shift ;;
    -*) ;;
    *) [ -n "$path" ] || path="$1" ;;
  esac
  shift
done
out() { if [ -n "$jqx" ]; then jq -r "$jqx" "$1"; else cat "$1"; fi; }
case "$cmd" in
  api\ *) f="$T/api/$(printf %s "$path" | tr '/?=&' '____')"
          [ -f "$f" ] || { echo "gh: no fixture for $path" >&2; exit 1; }
          out "$f" ;;
  "pr list") out "$T/prs.json" ;;
  "pr create") echo "https://github.com/o/r/pull/9" ;;
  "issue list") out "$T/issues.json" ;;
esac
SH
  cat > "$T/bin/curl" <<'SH'
#!/bin/sh
echo "curl $*" >> "$T/curl-calls"
while [ $# -gt 1 ]; do [ "$1" = -o ] && out="$2"; shift; done
f="$T/dl/$(basename "$1")"
[ -f "$f" ] || exit 22
cp "$f" "$out"
SH
  chmod +x "$T/bin/gh" "$T/bin/curl"
  echo x64-archive > "$T/dl/$X64"
  echo arm64-archive > "$T/dl/$ARM"
  echo '{"dependencies":{"@anthropic-ai/claude-agent-sdk":"^0.3.400"}}' > "$(fixture_path "repos/$CAA/contents/package.json?ref=v0.119.0")"
  echo '{"dependencies":{"@anthropic-ai/claude-agent-sdk":"0.3.401"}}' > "$(fixture_path "repos/$CAA/contents/package.json?ref=v0.120.0")"
}

fixture_path() { echo "$T/api/$(printf %s "$1" | tr '/?=&' '____')"; }

# release TAG [draft prerelease published digest_x64 digest_arm64]
release() {
  jq -n --arg t "$1" --argjson d "${2:-false}" --argjson p "${3:-false}" --arg pub "${4:-2026-12-01T00:00:00Z}" \
    --arg x "${5:-sha256:$(sha "$T/dl/$X64")}" --arg a "${6:-sha256:$(sha "$T/dl/$ARM")}" \
    --arg xn "$X64" --arg an "$ARM" \
    '{tag_name: $t, draft: $d, prerelease: $p, published_at: $pub,
      assets: [{name: $xn, digest: $x}, {name: $an, digest: $a}]}'
}

# claude_releases RELEASE_JSON...: the release list the fake gh serves.
claude_releases() { jq -s . <<< "$*" > "$(fixture_path "repos/$CAA/releases?per_page=50&page=1")"; }

watch() { (cd "$T/repo" && env -u ACP_WATCH_PAUSED -u ACP_WATCH_DRY_RUN ACP_WATCH_RETRY_WAIT=0 PATH="$T/bin:$PATH" "$SCRIPT" "$@"); }

arg() { awk -v a="  $2:" '$0 == a { f = 1; next } f && /^    default:/ { gsub(/.*default: *"|"$/, ""); print; exit }' "$T/repo/$1"; }

CLAUDE=templates/claude-acp/claude-acp.yaml
CODEX=templates/codex-acp/codex-acp.yaml

test_opens_one_pr_for_the_oldest_new_version() {
  setup
  claude_releases "$(release v0.118.0)" "$(release v0.120.0)" "$(release v0.119.0)"
  watch check claude-agent-acp > "$T/out"
  assert_contains "$T/gh-calls" "gh pr create --base main --head acp-watch/claude-agent-acp-0.119.0 --title claude-acp: claude-agent-acp 0.119.0"
  assert_contains "$T/gh-calls" "gh pr merge --auto --squash acp-watch/claude-agent-acp-0.119.0"
  assert_eq "$(grep -c 'pr create' "$T/gh-calls")" 1
  git -C "$T/origin.git" show "acp-watch/claude-agent-acp-0.119.0:$CLAUDE" > "$T/pushed"
  assert_contains "$T/pushed" 'default: "0.119.0"'
  assert_contains "$T/pushed" "default: \"$(sha "$T/dl/$X64")\""
  assert_contains "$T/pushed" "default: \"$(sha "$T/dl/$ARM")\""
  assert_contains "$T/pushed" 'default: "0.3.400"'
  assert_eq "$(grep -c 'curl ' "$T/curl-calls")" 2
  assert_no_file "$T/repo/$X64"
}

test_skips_drafts_prereleases_odd_tags_and_older_versions() {
  setup
  claude_releases "$(release v0.118.0)" "$(release v0.118.1)" "$(release v0.121.0 true)" \
    "$(release v0.122.0-preview.1 false true)" "$(release 'v0.123.0;touch x')"
  watch check claude-agent-acp > "$T/out"
  assert_contains "$T/out" "nothing newer than 0.118.1"
  assert_not_contains "$T/gh-calls" "pr create"
  assert_eq "$(git -C "$T/repo" status --porcelain)" ""
}

test_an_open_bump_pr_blocks_the_next() {
  setup
  claude_releases "$(release v0.119.0)" "$(release v0.120.0)"
  echo '[{"headRefName":"acp-watch/claude-agent-acp-0.119.0","state":"OPEN"}]' > "$T/prs.json"
  watch check claude-agent-acp > "$T/out"
  assert_contains "$T/out" "is open; one at a time"
  assert_not_contains "$T/gh-calls" "pr create"
  # codex and codex-acp edit one image: an open codex PR blocks codex-acp.
  echo '[{"headRefName":"acp-watch/codex-0.179.0","state":"OPEN"}]' > "$T/prs.json"
  watch check codex-acp > "$T/out"
  assert_contains "$T/out" "acp-watch/codex-0.179.0 is open"
}

test_a_closed_pr_skips_its_version() {
  setup
  claude_releases "$(release v0.119.0)" "$(release v0.120.0)"
  echo '[{"headRefName":"acp-watch/claude-agent-acp-0.119.0","state":"CLOSED"}]' > "$T/prs.json"
  watch check claude-agent-acp > "$T/out"
  assert_contains "$T/gh-calls" "--head acp-watch/claude-agent-acp-0.120.0"
  git -C "$T/origin.git" show "acp-watch/claude-agent-acp-0.120.0:$CLAUDE" > "$T/pushed"
  assert_contains "$T/pushed" 'default: "0.3.401"'
}

test_missing_assets_wait_then_fail_after_a_day() {
  setup
  claude_releases "$(release v0.119.0)"
  jq '.[0].assets |= .[:1]' "$(fixture_path "repos/$CAA/releases?per_page=50&page=1")" > "$T/r" \
    && cat "$T/r" > "$(fixture_path "repos/$CAA/releases?per_page=50&page=1")"
  ACP_WATCH_NOW=$(( $(date -u -j -f %Y-%m-%dT%H:%M:%SZ 2026-12-01T01:00:00Z +%s 2>/dev/null \
    || date -u -d 2026-12-01T01:00:00Z +%s) )) watch check claude-agent-acp > "$T/out"
  assert_contains "$T/out" "assets not attached yet: $ARM"
  assert_not_contains "$T/gh-calls" "pr create"
  set +e
  ACP_WATCH_NOW=$(( $(date -u -j -f %Y-%m-%dT%H:%M:%SZ 2026-12-02T01:00:00Z +%s 2>/dev/null \
    || date -u -d 2026-12-02T01:00:00Z +%s) )) watch check claude-agent-acp > "$T/out" 2>&1
  rc=$?
  set -e
  assert_eq "$rc" 1
  assert_contains "$T/out" "assets still missing after 24 hours: $ARM"
}

test_a_digest_mismatch_fails_and_writes_nothing() {
  setup
  claude_releases "$(release v0.119.0 false false 2026-12-01T00:00:00Z "sha256:$(printf '%064d' 0)")"
  set +e; watch check claude-agent-acp > "$T/out" 2>&1; rc=$?; set -e
  assert_eq "$rc" 1
  assert_contains "$T/out" "$X64 digest mismatch"
  assert_eq "$(git -C "$T/repo" status --porcelain)" ""
  assert_not_contains "$T/gh-calls" "pr create"
}

test_a_bad_digest_string_is_refused_before_any_download() {
  setup
  claude_releases "$(release v0.119.0 false false 2026-12-01T00:00:00Z 'sha256:../../x')"
  set +e; watch check claude-agent-acp > "$T/out" 2>&1; rc=$?; set -e
  assert_eq "$rc" 1
  assert_contains "$T/out" "has no valid sha256 digest"
  assert_no_file "$T/curl-calls"
  assert_eq "$(git -C "$T/repo" status --porcelain)" ""
}

test_codex_acp_pins_the_tags_commit() {
  setup
  jq -n '[{name: "v2.17.0-preview.1", commit: {sha: "1111111111111111111111111111111111111111"}},
          {name: "v2.17.0", commit: {sha: "abcdefabcdefabcdefabcdefabcdefabcdefabcd"}},
          {name: "v2.16.1", commit: {sha: "39db6945183e308712631e1f2ecec94f2ce4139c"}}]' \
    > "$(fixture_path "repos/agentclientprotocol/codex-acp/tags?per_page=100")"
  watch check codex-acp > "$T/out"
  git -C "$T/origin.git" show "acp-watch/codex-acp-2.17.0:$CODEX" > "$T/pushed"
  assert_contains "$T/pushed" 'default: "2.17.0"'
  assert_contains "$T/pushed" 'default: "abcdefabcdefabcdefabcdefabcdefabcdefabcd"'
  assert_contains "$T/pushed" 'default: "0.178.0"'
  assert_contains "$T/gh-calls" "--title codex-acp: codex-acp 2.17.0"
  assert_no_file "$T/curl-calls"
}

test_codex_releases_pin_the_package_digests() {
  setup
  echo amd > "$T/dl/codex-package-x86_64-unknown-linux-musl.tar.gz"
  echo arm > "$T/dl/codex-package-aarch64-unknown-linux-musl.tar.gz"
  jq -n --arg x "sha256:$(sha "$T/dl/codex-package-x86_64-unknown-linux-musl.tar.gz")" \
        --arg a "sha256:$(sha "$T/dl/codex-package-aarch64-unknown-linux-musl.tar.gz")" '
    def r($t; $p): {tag_name: $t, draft: false, prerelease: $p, published_at: "2026-12-01T00:00:00Z",
      assets: [{name: "codex-package-x86_64-unknown-linux-musl.tar.gz", digest: $x},
               {name: "codex-package-aarch64-unknown-linux-musl.tar.gz", digest: $a}]};
    [r("rust-v0.180.0-alpha.1"; true), r("rust-v0.179.0"; false), r("rust-v0.178.0"; false)]' \
    > "$(fixture_path "repos/openai/codex/releases?per_page=50&page=1")"
  watch check codex > "$T/out"
  git -C "$T/origin.git" show "acp-watch/codex-0.179.0:$CODEX" > "$T/pushed"
  assert_contains "$T/pushed" 'default: "0.179.0"'
  assert_contains "$T/pushed" "default: \"$(sha "$T/dl/codex-package-aarch64-unknown-linux-musl.tar.gz")\""
  assert_contains "$T/pushed" 'default: "2.16.1"'
  assert_contains "$T/curl-calls" "https://github.com/openai/codex/releases/download/rust-v0.179.0/codex-package-x86_64-unknown-linux-musl.tar.gz"
}

# A full page of newer releases (alphas included) reads the next page; a
# page that reaches the pin is the last one read.
test_reads_release_pages_until_the_pin() {
  setup
  jq -n '[range(50) | {tag_name: "v0.200.\(.)-alpha", draft: false, prerelease: true, assets: []}]' \
    > "$(fixture_path "repos/$CAA/releases?per_page=50&page=1")"
  jq -s '. + [range(48) | {tag_name: "v0.100.\(.)", draft: false, prerelease: false, assets: []}]' \
    <<< "$(release v0.119.0) $(release v0.118.1)" > "$(fixture_path "repos/$CAA/releases?per_page=50&page=2")"
  watch check claude-agent-acp > "$T/out"
  assert_contains "$T/gh-calls" "page=2"
  assert_not_contains "$T/gh-calls" "page=3"
  assert_contains "$T/gh-calls" "--head acp-watch/claude-agent-acp-0.119.0"
}

test_an_api_failure_fails_the_run() {
  setup
  set +e; watch check claude-agent-acp > "$T/out" 2>&1; rc=$?; set -e
  assert_eq "$rc" 1
  assert_contains "$T/out" "cannot read the releases of $CAA"
  assert_eq "$(grep -c 'releases?per_page' "$T/gh-calls")" 3
}

# A patch release of a 2.x adapter (keys past awk's exact number range).
test_a_patch_release_of_a_major_version_counts() {
  setup
  sed -i.bak '/  adapter_version:/{n;s/default: .*/default: "2.16.0"/;}' "$T/repo/$CODEX"
  rm -f "$T/repo/$CODEX.bak"
  git -C "$T/repo" commit -q -am "pin 2.16.0"
  jq -n '[{name: "v2.16.1", commit: {sha: "39db6945183e308712631e1f2ecec94f2ce4139c"}},
          {name: "v2.16.0", commit: {sha: "1111111111111111111111111111111111111111"}}]' \
    > "$(fixture_path "repos/agentclientprotocol/codex-acp/tags?per_page=100")"
  watch check codex-acp > "$T/out"
  assert_contains "$T/gh-calls" "--head acp-watch/codex-acp-2.16.1"
}

test_a_bad_tag_commit_is_refused() {
  setup
  jq -n '[{name: "v2.17.0", commit: {sha: "not-a-sha"}}]' \
    > "$(fixture_path "repos/agentclientprotocol/codex-acp/tags?per_page=100")"
  set +e; watch check codex-acp > "$T/out" 2>&1; rc=$?; set -e
  assert_eq "$rc" 1
  assert_contains "$T/out" "has no valid commit"
  assert_eq "$(git -C "$T/repo" status --porcelain)" ""
}

test_paused_and_dry_run_write_nothing() {
  setup
  claude_releases "$(release v0.119.0)"
  (cd "$T/repo" && ACP_WATCH_PAUSED=1 PATH="$T/bin:$PATH" "$SCRIPT" check claude-agent-acp) > "$T/out"
  assert_contains "$T/out" "paused"
  assert_no_file "$T/gh-calls"
  (cd "$T/repo" && ACP_WATCH_DRY_RUN=1 PATH="$T/bin:$PATH" "$SCRIPT" check claude-agent-acp) > "$T/out"
  assert_contains "$T/out" "dry run: would open acp-watch/claude-agent-acp-0.119.0"
  assert_not_contains "$T/gh-calls" "pr create"
  assert_eq "$(git -C "$T/repo" status --porcelain)" ""
}

test_report_opens_comments_on_and_closes_the_issue() {
  setup
  watch report failure https://run/1
  assert_contains "$T/gh-calls" "gh issue create --title acp-watch failing"
  echo '[{"number":7,"title":"acp-watch failing"}]' > "$T/issues.json"
  watch report failure https://run/2
  assert_contains "$T/gh-calls" "gh issue comment 7 --body acp-watch failed again (failure): https://run/2"
  watch report success https://run/3
  assert_contains "$T/gh-calls" "gh issue close 7 --comment acp-watch passed again: https://run/3"
  : > "$T/gh-calls"; echo '[]' > "$T/issues.json"
  watch report success https://run/4
  assert_not_contains "$T/gh-calls" "issue close"
}

run_tests
