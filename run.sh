#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "$0")" && pwd)"
command -v cargo >/dev/null || { echo "[ERROR] Rust (cargo) not found."; exit 1; }
if [ ! -f "$root/web/dist/index.html" ]; then
  command -v npm >/dev/null || { echo "[ERROR] web/dist is missing and npm (Node 22) was not found."; exit 1; }
  echo "Building the web UI..."
  (cd "$root/web" && npm ci && npm run build)
fi
cd "$root/rust"
echo "=== TokenLab (Rust) === http://127.0.0.1:3737"
exec cargo run --release -- serve "$@"
