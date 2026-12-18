#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
root="$PWD"
export CHARTLOCK_MODE=fixture
CHARTLOCK_TEST_ID=$(python3 -c 'import uuid;print(uuid.uuid4().hex)')
export CHARTLOCK_TEST_ID
cid=$(docker run --pull=never --rm -d --tmpfs /var/lib/postgresql/data -p 127.0.0.1::5432 \
  -e POSTGRES_USER=chartlock_admin -e POSTGRES_PASSWORD="$CHARTLOCK_TEST_ID" -e POSTGRES_DB="chartlock_test_$CHARTLOCK_TEST_ID" postgres:16-alpine)
pids=()
cleanup() {
  for pid in "${pids[@]:-}"; do [[ -z "$pid" ]] || kill "$pid" 2>/dev/null || true; done
  docker stop -t 2 "$cid" >/dev/null
  # Delete only this invocation's generated fixture, never the demo or an arbitrary path.
  local dir="$root/.local-state/chartlock_test_$CHARTLOCK_TEST_ID"
  if [[ "$CHARTLOCK_TEST_ID" =~ ^[a-f0-9]{32}$ && ! -L "$root/.local-state" && ! -L "$dir" && -f "$dir/meko.json" && ! -L "$dir/meko.json" ]]; then
    unlink "$dir/meko.json"
    rmdir "$dir"
  fi
}
trap cleanup EXIT
CHARTLOCK_TEST_PORT=$(docker port "$cid" 5432/tcp | sed 's/^127.0.0.1://')
export CHARTLOCK_TEST_PORT
for _ in {1..50}; do
  if docker exec "$cid" pg_isready -h 127.0.0.1 -U chartlock_admin -d "chartlock_test_$CHARTLOCK_TEST_ID" >/dev/null; then break; fi
  sleep .25
done
cargo test --offline --workspace -- --test-threads=1
[[ "${1:-}" == --browser ]] || exit 0
cargo build --offline --bin chartlock-api --bin chartlock-publisher
export API_BIND_ADDR=127.0.0.1:18080 WEB_ORIGIN=http://127.0.0.1:13000
CHARTLOCK_TEST_INSTANCE=$(python3 -c 'import uuid;print(uuid.uuid4().hex)')
export CHARTLOCK_TEST_INSTANCE
target/debug/chartlock-api --bootstrap-fixture
target/debug/chartlock-api &
pids+=($!)

cd web
frontend() {
  env -i PATH="$PATH" HOME="$HOME" NEXT_TELEMETRY_DISABLED=1 NEXT_PUBLIC_API_BASE_URL=http://127.0.0.1:18080 "$@"
}
frontend npm run typecheck
frontend npm run lint
frontend npm run build
if grep -rqlE 'PRIVATE-SYNTH-P101|PRIVATE-SYNTH-P102' .next-production/static; then echo "Private fixture marker in static client"; exit 1; fi
env -i PATH="$PATH" HOME="$HOME" NEXT_TELEMETRY_DISABLED=1 node node_modules/next/dist/bin/next start -H 127.0.0.1 -p 13000 &
pids+=($!)
for _ in {1..50}; do
  if curl -sf "$WEB_ORIGIN" >/dev/null; then break; fi
  sleep .25
done
for pid in "${pids[@]}"; do kill -0 "$pid"; done
frontend env CHARTLOCK_MODE=fixture CHARTLOCK_TEST_PORT="$CHARTLOCK_TEST_PORT" CHARTLOCK_TEST_ID="$CHARTLOCK_TEST_ID" CHARTLOCK_TEST_INSTANCE="$CHARTLOCK_TEST_INSTANCE" ${CHARTLOCK_SHOTS_DIR:+CHARTLOCK_SHOTS_DIR="$CHARTLOCK_SHOTS_DIR"} node_modules/.bin/playwright test
