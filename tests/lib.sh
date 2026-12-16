# Tiny test helpers. Each test file sources this, defines test_* functions,
# and ends with `run_tests`.
set -u
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
_failures=0
_count=0

fail() { printf '    FAIL: %s\n' "$*" >&2; return 1; }
assert_eq() { [ "$1" = "$2" ] || fail "${3:-expected} '$2', got '$1'"; }
assert_file() { [ -f "$1" ] || fail "missing file $1"; }
assert_no_file() { [ ! -e "$1" ] || fail "unexpected file $1"; }
assert_contains() { grep -qF -- "$2" "$1" || fail "$1 does not contain: $2"; }
assert_not_contains() { ! grep -qF -- "$2" "$1" || fail "$1 contains: $2"; }

# A fresh temp dir per test, removed afterwards.
setup_tmp() { T="$(mktemp -d)"; export T; }

run_tests() {
  local t
  # TEST_ONLY=REGEX runs only the matching tests.
  for t in $(declare -F | awk '{print $3}' | grep '^test_' | grep -E -- "${TEST_ONLY:-.}"); do
    _count=$((_count + 1))
    setup_tmp
    # Not inside `if`: bash ignores `set -e` in an if condition, which would
    # let a failed assert in the middle of a test go unnoticed.
    ( set -e; "$t" )
    if [ $? -eq 0 ]; then
      printf '  ok   %s\n' "$t"
    else
      printf '  FAIL %s\n' "$t"
      _failures=$((_failures + 1))
    fi
    rm -rf "$T"
  done
  printf '%s: %d tests, %d failed\n' "$(basename "$0")" "$_count" "$_failures"
  [ "$_failures" -eq 0 ]
}
