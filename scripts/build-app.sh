#!/bin/bash
# dist/dontsleep.app을 만든다.
set -euo pipefail
cd "$(dirname "$0")/.."

if ! command -v cargo >/dev/null; then
  PATH="$HOME/.cargo/bin:/opt/homebrew/opt/rustup/bin:/usr/local/opt/rustup/bin:$PATH"
fi
cargo build --release --bins

app=dist/dontsleep.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp packaging/Info.plist "$app/Contents/"
cp target/release/dontsleep target/release/dontsleep-helper "$app/Contents/MacOS/"
cp scripts/install-helper.sh "$app/Contents/Resources/"
codesign --force --sign - "$app/Contents/MacOS/dontsleep-helper"
codesign --force --sign - "$app"
echo "만들었습니다: $PWD/$app"
