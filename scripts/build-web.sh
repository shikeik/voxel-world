#!/usr/bin/env bash
# 编译 web 端 wasm（从项目根目录执行）
set -e

cd "$(dirname "$0")/.."

echo "Building vw-web wasm..."
wasm-pack build --target web --out-dir pkg bins/vw-web

echo "Done. Serve with: python bins/vw-web/serve.py"
