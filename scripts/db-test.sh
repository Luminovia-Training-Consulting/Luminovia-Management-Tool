#!/usr/bin/env bash
# SQL-only entry point for real RPC cases, lint and advisors.
# The canonical full runner supplies its own disposable project context.
set -euo pipefail
cd "$(dirname "$0")/.."
node scripts/db-rpc-tests.mjs
# Complete acceptance discovers feature suites once in its isolated pool.
if [[ ${1:-} != --core ]]; then
  node scripts/lecturer-expenses-db-tests.mjs
  node scripts/assignment-finance-export-db-tests.mjs
  node scripts/course-creator-db-tests.mjs
  node scripts/platform-json-plan-db-tests.mjs
  node scripts/account-api-tokens-db-tests.mjs
  node scripts/platform-json-catalogue-db-tests.mjs
  node scripts/platform-json-learning-db-tests.mjs
  node scripts/platform-json-settings-db-tests.mjs
  node scripts/platform-json-deletion-db-tests.mjs
  node scripts/platform-json-coverage-db-tests.mjs
  node scripts/platform-json-course-tools-db-tests.mjs
  node scripts/platform-json-operations-db-tests.mjs
  node scripts/platform-json-preferences-db-tests.mjs
  node scripts/course-json-import-db-tests.mjs
  node scripts/course-json-batch-existing-db-tests.mjs
  node scripts/course-json-offer-db-tests.mjs
  node scripts/course-json-offer-location-db-tests.mjs
  node scripts/course-json-compensation-db-tests.mjs
  node scripts/course-json-rate-totals-db-tests.mjs
  node scripts/fixed-daily-platform-db-tests.mjs
  node scripts/daily-platform-plan-db-tests.mjs
  node scripts/company-course-json-db-tests.mjs
  node scripts/staff-assignment-direct-edit-db-tests.mjs
  node scripts/course-catalogue-json-db-tests.mjs
  node scripts/calendar-json-commands-db-tests.mjs
  node scripts/company-assignment-change-db-tests.mjs
  node scripts/company-invoice-intake-db-tests.mjs
  node scripts/lecturer-invoice-history-db-tests.mjs
  node scripts/finance-earnings-export-db-tests.mjs
  node scripts/course-closeout-followups-db-tests.mjs
  node scripts/course-series-db-tests.mjs
  node scripts/academy-lms-packages-db-tests.mjs
  node scripts/course-bulk-archive-db-tests.mjs
  node scripts/offer-creator-drafts-db-tests.mjs
  node scripts/training-commercial-db-tests.mjs
  node scripts/training-operational-presets-db-tests.mjs
  node scripts/training-delivery-db-tests.mjs
  node scripts/course-lesson-log-db-tests.mjs
  node scripts/training-control-db-tests.mjs
  node scripts/lecturer-matching-db-tests.mjs
  node scripts/course-takeover-db-tests.mjs
  node scripts/course-preparation-db-tests.mjs
  node scripts/assignment-removal-appeals-db-tests.mjs
  node scripts/delivery-data-boundaries-db-tests.mjs
  node scripts/person-rating-db-tests.mjs
  node scripts/chat-retention-db-tests.mjs
  node scripts/chat-transfer-db-tests.mjs
  node scripts/chat-archive-db-tests.mjs
  node scripts/job-publication-window-db-tests.mjs
  node scripts/compact-marketplace-db-tests.mjs
  node scripts/training-course-reuse-db-tests.mjs
  node scripts/training-block-import-db-tests.mjs
  node scripts/jobs-capacity-db-tests.mjs
  node scripts/partial-replacement-db-tests.mjs
  node scripts/company-lecturer-access-db-tests.mjs
  node scripts/company-employee-accounts-db-tests.mjs
  node scripts/company-lms-activation-db-tests.mjs
  node scripts/platform-lms-db-tests.mjs
  node scripts/retire-owner-role-db-tests.mjs
  node scripts/sales-pipeline-retirement-db-tests.mjs
  node scripts/course-authoring-db-tests.mjs
  node scripts/academy-course-authoring-db-tests.mjs
  node scripts/course-curriculum-catalogue-db-tests.mjs
  node scripts/course-question-bank-db-tests.mjs
  node scripts/course-quiz-pool-db-tests.mjs
  node scripts/academy-course-quiz-pool-db-tests.mjs
  node scripts/course-text-exam-db-tests.mjs
  node scripts/academy-course-text-exam-db-tests.mjs
  node scripts/course-h5p-import-db-tests.mjs
  node scripts/course-h5p-playback-db-tests.mjs
  node scripts/academy-course-h5p-import-db-tests.mjs
  node scripts/academy-question-bank-db-tests.mjs
  node scripts/course-competency-db-tests.mjs
  node scripts/academy-course-competency-db-tests.mjs
  node scripts/course-completion-policy-db-tests.mjs
  node scripts/course-scorm-runtime-db-tests.mjs
  node scripts/course-peer-feedback-db-tests.mjs
  node scripts/academy-course-peer-feedback-db-tests.mjs
fi
npx --no-install supabase db lint --schema public,private --fail-on warning
npx --no-install supabase db advisors --type all --level warn --fail-on warn
