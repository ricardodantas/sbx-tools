#!/bin/sh
# Install sbx-tools: download the release binary and check its checksum,
# then run `sbx-tools setup`, which adds `eval "$(sbx-tools shell-init)"` to
# your shell's rc file and allows the sbx-tools kit images in sbx.
#
#   curl -fsSL https://raw.githubusercontent.com/ricardodantas/sbx-tools/main/install.sh | sh
#
# Options (after `sh -s --` when piped):
#   --version X.Y.Z   install that version (default: the latest release)
#   --dir DIR         where the binary goes (default: ~/.local/bin)
#   --no-modify-rc    leave your shell rc file alone
#   --no-sbx-settings leave sbx's kit.allowedSources alone
#   --no-skill        skip the agent skill (npx skills add)
set -eu

REPO=ricardodantas/sbx-tools
version="${SBX_TOOLS_VERSION:-}"
dir="${SBX_TOOLS_DIR:-$HOME/.local/bin}"
no_rc=0
no_settings=0
no_skill=0

say() { printf '%s\n' "$*"; }
die() { printf 'sbx-tools install: %s\n' "$*" >&2; exit 1; }

while [ $# -gt 0 ]; do
  case "$1" in
    --version) version="${2:?--version needs a value}"; shift 2 ;;
    --dir) dir="${2:?--dir needs a value}"; shift 2 ;;
    --no-modify-rc) no_rc=1; shift ;;
    --no-sbx-settings) no_settings=1; shift ;;
    --no-skill) no_skill=1; shift ;;
    -h|--help) sed -n '2,13p' "$0" 2>/dev/null | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) die "unknown option: $1" ;;
  esac
done

command -v curl >/dev/null 2>&1 || die "needs curl"
command -v tar >/dev/null 2>&1 || die "needs tar"

# 1. Which build.
case "$(uname -s)" in
  Darwin) os=apple-darwin ;;
  Linux) os=unknown-linux-musl ;;
  *) die "no build for $(uname -s); try: cargo install sbx-tools" ;;
esac
case "$(uname -m)" in
  arm64|aarch64) arch=aarch64 ;;
  x86_64|amd64) arch=x86_64 ;;
  *) die "no build for $(uname -m); try: cargo install sbx-tools" ;;
esac

if [ -z "$version" ]; then
  # The repo also releases images (omp-v…), so pick the newest cli-v tag.
  version="$(curl --proto '=https' --proto-redir '=https' -fsSL \
    "https://api.github.com/repos/$REPO/releases?per_page=100" \
    | sed -n 's/.*"tag_name": *"cli-v\([0-9][0-9.]*\)".*/\1/p' | head -n 1)"
  [ -n "$version" ] || die "couldn't find the latest release; pass --version X.Y.Z"
fi
version="${version#v}"

# 2. Download and check.
asset="sbx-tools-$version-$arch-$os.tar.gz"
# SBX_TOOLS_BASE_URL serves the release from elsewhere (the tests use
# file://); downloads from GitHub refuse anything but https.
base="${SBX_TOOLS_BASE_URL:-https://github.com/$REPO/releases/download/cli-v$version}"
proto='=https'
case "$base" in file://*) proto='=file' ;; esac
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

say "Installing sbx-tools $version ($arch-$os) into $dir"
curl --proto "$proto" --proto-redir '=https' -fsSL -o "$tmp/$asset" "$base/$asset" \
  || die "download failed: $base/$asset"
curl --proto "$proto" --proto-redir '=https' -fsSL -o "$tmp/SHA256SUMS.txt" "$base/SHA256SUMS.txt" \
  || die "download failed: SHA256SUMS.txt"
want="$(awk -v f="$asset" '$2 == f { print $1 }' "$tmp/SHA256SUMS.txt")"
if command -v sha256sum >/dev/null 2>&1; then
  got="$(sha256sum "$tmp/$asset" | cut -d' ' -f1)"
else
  got="$(shasum -a 256 "$tmp/$asset" | cut -d' ' -f1)"
fi
[ -n "$want" ] && [ "$want" = "$got" ] || die "checksum mismatch for $asset"

# The release archives hold ./sbx-tools (cli-release.yml packs `.`); GNU tar
# only extracts a member by its exact name, so look the name up first.
member="$(tar -tzf "$tmp/$asset" | grep -E '^(\./)?sbx-tools$' | head -n 1)" || true
[ -n "$member" ] || die "$asset has no sbx-tools binary"
tar -xzf "$tmp/$asset" -C "$tmp" "$member"
mkdir -p "$dir"
# Absolute, so setup never writes a PATH entry relative to the folder each
# new shell starts in.
dir="$(CDPATH='' cd -- "$dir" && pwd)" || die "can't use $dir"
mv "$tmp/sbx-tools" "$dir/sbx-tools"
chmod 0755 "$dir/sbx-tools"
say "  binary: $dir/sbx-tools"

# 3. One-time setup: shell rc and sbx's kit.allowedSources.
set -- --path-dir "$dir"
[ "$no_rc" = 0 ] || set -- "$@" --no-modify-rc
[ "$no_settings" = 0 ] || set -- "$@" --no-sbx-settings
[ "$no_skill" = 0 ] || set -- "$@" --no-skill
if "$dir/sbx-tools" setup --help >/dev/null 2>&1; then
  # setup ends with the "open a new terminal" message.
  "$dir/sbx-tools" setup "$@"
else
  # Releases before 1.3.0 have no `setup`.
  say "  sbx-tools $version has no setup command; add eval \"\$(sbx-tools shell-init)\" to your shell rc"
  say "  and allow ghcr.io/ricardodantas/sbx-tools/ in sbx's kit.allowedSources (see the README)."
fi
