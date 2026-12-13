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
    if [[ -z ${PORTAL_TEST_DB_TEMPLATE-} ]]; then
      PORTAL_TEST_DB_TEMPLATE="portal_test_template_$(node -p "require('node:crypto').randomBytes(4).toString('hex')")"
      export PORTAL_TEST_DB_TEMPLATE
      node scripts/testing/prepare-database-template.mjs
      trap 'node scripts/testing/prepare-database-template.mjs --drop' EXIT
    fi
    ;;
  *) echo 'Usage: scripts/db-test.sh [--core]' >&2; exit 2 ;;
esac

node scripts/db-rpc-tests.mjs
if [[ ${1-} != --core ]]; then
  # The same discovery convention as runtime-test.mjs, without a second list.
  for suite in scripts/*-db-tests.mjs; do
    node "$suite"
  done
fi
npx --no-install supabase db lint --schema public,private --fail-on warning
npx --no-install supabase db advisors --type all --level warn --fail-on warn
