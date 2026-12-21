#!/bin/bash
# Run on macOS with Xcode command line tools, rustup and Python 3.11+.
set -euo pipefail
cd "$(dirname "$0")/../.."
export MACOSX_DEPLOYMENT_TARGET=13.3
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
if [[ -z "${CARGO_ENCODED_RUSTFLAGS:-}" && -z "${RUSTFLAGS:-}" ]]; then
  export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=build"
fi
out="${1:-$PWD/dist}"
mkdir -p "$out"
out="$(cd "$out" && pwd)"
stage="$(mktemp -d)"
mount=""
cleanup() {
  if [[ -n "$mount" ]]; then
    hdiutil detach "$mount" || return 1
  fi
  rm -rf -- "${stage:?}"
}
trap cleanup EXIT
python3 -m venv "$stage/env"
py="$stage/env/bin/python"
"$py" -m pip install --only-binary=:all: --require-hashes -r packaging/macos/requirements.txt
case "${2:-both}" in
  both) cpus=(arm64 x86_64) ;;
  arm64|x86_64) cpus=("$2") ;;
  *) echo "Use arm64, x86_64 or both" >&2; exit 2 ;;
esac
for cpu in "${cpus[@]}"; do
  case "$cpu" in
    arm64) target=aarch64-apple-darwin; label=Apple-Silicon ;;
    x86_64) target=x86_64-apple-darwin; label=Intel ;;
  esac
  rustup target add "$target"
  cargo build --release --locked --target "$target"
  root="$stage/$cpu"
  version=$("$py" packaging/macos/bundle.py "$cpu" \
    "$CARGO_TARGET_DIR/$target/release/llm-installer" "$root")
  app="$root/LLM Installer.app"
  xcrun swift packaging/macos/artwork.swift "$root" "$version" "${label//-/ }"
  iconutil -c icns "$root/AppIcon.iconset" -o "$app/Contents/Resources/AppIcon.icns"
  codesign --force --sign - "$app"
  codesign --verify --strict --verbose "$app"
  file="$root/LLM-Installer-macOS-$label.dmg"
  "$py" packaging/macos/layout.py "$root" "${label//-/ }" "$file"
  hdiutil verify "$file"
  mkdir "$root/mounted"
  hdiutil attach -nobrowse -readonly -mountpoint "$root/mounted" "$file"
  mount="$root/mounted"
  "$py" packaging/macos/layout.py verify "$mount"
  extracted="$mount/LLM Installer.app"
  codesign --verify --strict --verbose "$extracted"
  cmp "$app/Contents/Info.plist" "$extracted/Contents/Info.plist"
  cmp "$app/Contents/MacOS/llm-installer" "$extracted/Contents/MacOS/llm-installer"
  test -x "$extracted/Contents/MacOS/llm-installer"
  test "$(lipo -archs "$extracted/Contents/MacOS/llm-installer")" = "$cpu"
  hdiutil detach "$mount"
  mount=""
  shasum -a 256 "$file"
  cp "$file" "$out/"
done
