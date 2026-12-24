#!/usr/bin/env bash
# The managed runner schedules every feature separately after --core.
set -euo pipefail
cd "$(dirname "$0")/.."

case "${1-}" in
  --core) ;;
  "")
    # Several suites require an owned test cluster. Fail before any SQL when
    # called outside that context, instead of failing halfway through the run.
    if [[ ${PORTAL_TEST_MODE-} != 1 || ! ${PORTAL_DB_CONTAINER-} =~ ^supabase_db_luminovia-portal-test-[a-f0-9]+$ ]]; then
      echo 'Use ./portal test --phase system for an isolated SQL run.' >&2
      exit 1
    fi
    ;;
  *) echo 'Usage: scripts/db-test.sh [--core]' >&2; exit 2 ;;
esac

cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --test db_rpc
if [[ ${1-} != --core ]]; then
  if [[ -f backend/tests/db_main.rs || -f backend/tests/db.rs || -f backend/tests/db/main.rs ]]; then
    cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --test db
  fi
  if [[ -f backend/tests/api_main.rs || -f backend/tests/api.rs || -f backend/tests/api/main.rs ]]; then
    cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --test api
  fi
fi

supabase_cmd=(supabase)
if ! command -v supabase >/dev/null 2>&1 && [[ -x node_modules/.bin/supabase ]]; then
  supabase_cmd=(node_modules/.bin/supabase)
fi
"${supabase_cmd[@]}" db lint --schema public,private --fail-on warning
"${supabase_cmd[@]}" db advisors --type all --level warn --fail-on warn
