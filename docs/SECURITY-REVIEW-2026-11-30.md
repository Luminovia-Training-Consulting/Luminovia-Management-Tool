# Local security and privacy review — 2026-11-30

## Scope

The review began from GitHub `main` commit `33c46aaa37c701ed0da97b7de5d6764531a5c64a`. During the review, `main` advanced; this worktree has since been rebased onto `4d862d6ae7d1121e2abee1d1cab31deec7163532`. The verification below predates that rebase and must be repeated on the current source before it can serve as final evidence. This is a source and local-test review, not a claim that every vulnerability is known or that production is secure. GitHub CI, production services, external mail and physical push devices were not used.

## Implemented in this review

- Corrected the Guide's blanket MFA requirement for delegated lecturer evidence controls. Current permissions remain mandatory; the installation's privileged-authenticator policy can add an MFA requirement. No authorization rule or MFA setting changed.
- Added a migration to pin the latest published course curriculum when a completed legacy enrolment with no pinned version is reactivated. Existing non-null pins are preserved.
- Added a database regression case for reactivating a completion without a curriculum pin after the first revision is published; the isolated database test passed.
- Recorded the verification evidence and unresolved mobile failures here so they cannot be mistaken for a complete security sign-off.

## Verified locally

- `npm audit` and the production dependency audit reported zero vulnerabilities.
- `./portal check` passed lint, TypeScript, formatting, code-quality checks, 2,243 Vitest tests across 273 files, and the production build.
- On the rebased current `main` plus this worktree, `PORTAL_TEST_RANDOM_SERVICE_PORTS=1 NODE_OPTIONS=--max-old-space-size=8192 ./portal test --phase system` passed. This included 521 runtime/security/helper tests, 2,243 Vitest tests, 196 Edge tests, SMTP relay and worker checks, Caddy boundary checks, encrypted local restore, migrations/RLS/SQL, database lint/advisors, and Auth/REST/Edge/storage/ClamAV/websocket/Mailpit API checks. No external email or device push was sent.
- On the same rebased source, `PORTAL_TEST_RANDOM_SERVICE_PORTS=1 NODE_OPTIONS=--max-old-space-size=8192 ./portal test --phase browser` passed all 428 desktop/mobile Chromium cases and all six built-PWA cases, including offline deep links, private API cache exclusion, opt-in schedule caching and purge across logout/account changes. The isolated runtime and test resources were cleaned up.
- The full desktop/mobile Chromium suite completed 426 cases: 424 passed and two mobile cases failed. The failed assertions were retained:
  - `course-workspace.spec.ts`: the learner view did not show the lesson text just published by the course manager.
  - `files.spec.ts`: the profile's qualification upload control was not found. Its browser trace records `ERR_NETWORK_CHANGED` while Vite modules were loading, and the captured page was blank.
- Loopback SMTP/Mailpit and fictional accounts were used. No external email was sent. The encrypted restore was a local synthetic recovery exercise, not proof of independent offsite backups or measured production RPO/RTO.

## Open work and limits

- A mobile-only isolated rerun was intentionally stopped after test 108 of 213 to prioritize the requested coding/debugging work. It had one failure before cancellation: the Premium SCORM withdrawal journey ended in the generic request-error state instead of the empty package catalogue. The Standard SCORM journey immediately after it passed. Its trace shows successful final course/package RPC responses and one aborted `portal_access` request during page startup; this is not enough to call the failure resolved. Reproduce and diagnose it before changing product code. The two failures from the full run remain open. Do not change or remove assertions to make the suite pass.
- Those two browser failures and the earlier mobile-only SCORM error occurred on the pre-rebase checkout. They were not reproduced in the passing 428-case browser phase on the rebased current `main` plus this worktree.
- The P0 role × operation × tenant/resource matrix, deployed upgrade/rollback, independent offsite restore and RPO/RTO, privileged-MFA enforcement/recovery, real SMTP and device-push acceptance, independently reviewed retention/data-subject policy, and production capacity/alerts remain open in [PRODUCTION-READINESS.md](PRODUCTION-READINESS.md).
- A clean dependency audit and passing local checks do not establish that all code vulnerabilities are closed. This is not GDPR certification, independent penetration testing, or production acceptance.
