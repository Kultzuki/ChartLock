#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MODE="${CHARTLOCK_MODE:-connected}"

echo "==> Starting ChartLock (mode=${MODE})"
cd "$ROOT"

if [[ "$MODE" == "connected" ]]; then
  echo "==> Initializing connected mode (PostgreSQL + local credentials)..."
  python3 -B scripts/connected.py init

  echo "==> Starting connected backend (chartlock-api)..."
  python3 -B scripts/connected.py api --allow-provider >> "$ROOT/.local-state/connected-api.log" 2>&1 &
  API_PID=$!

  cleanup_connected() {
    echo ""
    echo "==> Shutting down connected ChartLock processes..."
    kill "$API_PID" 2>/dev/null || true
  }
  trap cleanup_connected EXIT INT TERM

  for _ in $(seq 1 40); do
    if curl -sf http://127.0.0.1:18081/api/health >/dev/null 2>&1; then
      break
    fi
    sleep 0.5
  done

  echo "==> Starting connected frontend on http://127.0.0.1:13001..."
  echo "    (Run 'python3 -B scripts/connected.py publish --allow-provider' after clinician approval)"
  python3 -B scripts/connected.py web
  exit 0
fi

echo "==> Starting local PostgreSQL 16 via Docker Compose..."
[[ "$MODE" == fixture && -z "${CHARTLOCK_TEST_ID:-}" ]] || exit 2
docker compose --env-file /dev/null -p chartlock-fixture -f compose.fixture.yml up -d --wait

echo "==> Building Rust binaries (chartlock-api, chartlock-publisher)..."
cargo build --bin chartlock-api --bin chartlock-publisher

[[ ! -L "$ROOT/.local-state" ]] || exit 2
mkdir -p "$ROOT/.local-state"
CHARTLOCK_MODE=fixture target/debug/chartlock-api --bootstrap-fixture

echo "==> Starting chartlock-api on http://127.0.0.1:8080..."
CHARTLOCK_MODE="$MODE" "$ROOT/target/debug/chartlock-api" >> "$ROOT/.local-state/demo-api.log" 2>&1 &
API_PID=$!

echo "==> Starting chartlock-publisher worker..."
CHARTLOCK_MODE="$MODE" "$ROOT/target/debug/chartlock-publisher" >> "$ROOT/.local-state/demo-publisher.log" 2>&1 &
PUB_PID=$!

cleanup() {
  echo ""
  echo "==> Shutting down ChartLock processes..."
  kill "$API_PID" "$PUB_PID" 2>/dev/null || true
}
trap cleanup EXIT INT TERM

for _ in $(seq 1 30); do
  if curl -sf http://127.0.0.1:8080/api/health >/dev/null 2>&1; then
    break
  fi
  sleep 0.5
done

kill -0 "$API_PID" "$PUB_PID"
curl -sf http://127.0.0.1:8080/api/health >/dev/null
echo "==> Starting Next.js web workspace on http://localhost:3000..."
cd "$ROOT/web"
env -i PATH="$PATH" HOME="$HOME" NEXT_PUBLIC_API_BASE_URL="http://localhost:8080" npm run dev -- --hostname 127.0.0.1
