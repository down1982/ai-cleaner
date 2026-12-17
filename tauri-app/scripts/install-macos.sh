#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
export PATH="$HOME/.cargo/bin:$PATH"

cd "$ROOT_DIR"
cargo build --release --manifest-path src-tauri/Cargo.toml --bin ai-cleaner-cli --bin ai-cleaner-helper
npx tauri build --bundles app

APP_SRC="$ROOT_DIR/src-tauri/target/release/bundle/macos/AI Cleaner.app"
APP_DST="/Applications/AI Cleaner.app"

rm -rf "$APP_DST"
cp -R "$APP_SRC" "$APP_DST"
cp "$ROOT_DIR/src-tauri/target/release/ai-cleaner-cli" "$APP_DST/Contents/MacOS/ai-cleaner-cli"
cp "$ROOT_DIR/src-tauri/target/release/ai-cleaner-helper" "$APP_DST/Contents/MacOS/ai-cleaner-helper"

echo "正在完成安装时一次性管理员授权（后续卸载与清理将直接沿用）…"
"$APP_DST/Contents/MacOS/ai-cleaner-cli" install-helper
"$APP_DST/Contents/MacOS/ai-cleaner-cli" helper-status
