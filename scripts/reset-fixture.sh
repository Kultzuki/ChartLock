#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ $# -ne 2 || "$1" != "--confirm" || ( "$2" != "P-101" && "$2" != "P-102" ) || "${CHARTLOCK_MODE:-fixture}" != fixture || -n "${CHARTLOCK_TEST_ID:-}" ]]; then
  echo "Usage in local demo only: scripts/reset-fixture.sh --confirm P-101|P-102"
  exit 2
fi
exec cargo run --offline --bin chartlock-api -- --reset-fixture "$2"
