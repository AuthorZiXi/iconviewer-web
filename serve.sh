#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/web"
PORT="${1:-8080}"
printf 'IconViewer Web: http://127.0.0.1:%s/\n' "$PORT"
if command -v python3 >/dev/null 2>&1; then
  exec python3 -m http.server "$PORT" --bind 127.0.0.1
fi
echo "python3 not found. Serve this folder with any static file server." >&2
exit 1
