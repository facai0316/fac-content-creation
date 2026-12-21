#!/usr/bin/env bash
# 在 macOS 上打通用包（Apple Silicon + Intel）。
set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "打包只能在 macOS 上执行（Tauri 依赖 WebKit 与钥匙串）。" >&2
  exit 1
fi

cd "$(dirname "$0")/.."

npm ci
npm run build
rustup target add aarch64-apple-darwin x86_64-apple-darwin
npx tauri build --target universal-apple-darwin

echo "产物：src-tauri/target/universal-apple-darwin/release/bundle/"
