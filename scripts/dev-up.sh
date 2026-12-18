#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ ${1:-} != --allow-provider ]]; then
  echo "Connected demo requires ./scripts/dev-up.sh --allow-provider for Meko and Nebius."
  exit 2
fi
python3 -B scripts/connected.py check
cargo build --bin chartlock-api --bin chartlock-publisher
python3 -B scripts/connected.py init
(cd web && env -i PATH="$PATH" HOME="$HOME" NEXT_TELEMETRY_DISABLED=1 CHARTLOCK_WEB_BUILD=connected NEXT_PUBLIC_API_BASE_URL=http://127.0.0.1:18081 npm run build)
python3 -B scripts/connected.py api --allow-provider &
api=$!
trap 'kill "$api" 2>/dev/null || true' EXIT
for _ in {1..180}; do
  kill -0 "$api" || exit 1
  if curl -fs http://127.0.0.1:18081/api/health | python3 -c 'import json,sys;sys.exit(json.load(sys.stdin).get("mode")!="integration")' 2>/dev/null; then
    echo "Connected demo at http://127.0.0.1:13001"
    echo "After review, publish with python3 -B scripts/connected.py publish --allow-provider"
    python3 -B scripts/connected.py web
    exit 0
  fi
  sleep 0.5
done
echo "Connected API did not start." >&2
exit 1
