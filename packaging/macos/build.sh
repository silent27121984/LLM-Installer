#!/bin/bash
# Run on macOS with the Xcode command line tools, rustup and Python 3.
set -euo pipefail
cd "$(dirname "$0")/../.."
export MACOSX_DEPLOYMENT_TARGET=13.3
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
if [[ -z "${CARGO_ENCODED_RUSTFLAGS:-}" && -z "${RUSTFLAGS:-}" ]]; then
  export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=build"
fi
out="${1:-$PWD/dist}"
mkdir -p "$out"
stage="$(mktemp -d)"
for cpu in arm64 x86_64; do
  case "$cpu" in
    arm64) target=aarch64-apple-darwin; label=Apple-Silicon ;;
    x86_64) target=x86_64-apple-darwin; label=Intel ;;
  esac
  rustup target add "$target"
  cargo build --release --locked --target "$target"
  root="$stage/$cpu"
  version=$(python3 packaging/macos/bundle.py "$cpu" \
    "$CARGO_TARGET_DIR/$target/release/llm-installer" "$root")
  app="$root/LLM Installer.app"
  codesign --force --sign - "$app"
  codesign --verify --strict --verbose "$app"
  pkgbuild --component "$app" --identifier com.llminstaller.desktop \
    --install-location /Applications --version "$version" "$root/App.pkg"
  file="$out/LLM-Installer-macOS-$label.pkg"
  productbuild --product "$root/requirements.plist" --package "$root/App.pkg" \
    --identifier com.llminstaller.pkg --version "$version" "$file"
  pkgutil --expand-full "$file" "$root/expanded"
  extracted="$root/expanded/App.pkg/Payload/LLM Installer.app"
  codesign --verify --strict --verbose "$extracted"
  cmp "$app/Contents/MacOS/llm-installer" "$extracted/Contents/MacOS/llm-installer"
  test -x "$extracted/Contents/MacOS/llm-installer"
  test "$(lipo -archs "$extracted/Contents/MacOS/llm-installer")" = "$cpu"
  shasum -a 256 "$file"
done
