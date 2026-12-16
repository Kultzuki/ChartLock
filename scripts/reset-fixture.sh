#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
[[ "$*" == "--confirm P-101" && "${CHARTLOCK_MODE:-fixture}" == fixture && -z "${CHARTLOCK_TEST_ID:-}" ]] || { echo "Usage in local demo only: scripts/reset-fixture.sh --confirm P-101"; exit 2; }
exec cargo run --offline --bin chartlock-api -- --reset-fixture P-101
