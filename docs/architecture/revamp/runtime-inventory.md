# Runtime and release inventory

Source audit of `9154851`. Counts use tracked paths from `git ls-tree -r --name-only 9154851` and the checked-in service templates. KVM 1 is the production target. The installed release, profile flags, enabled timers and running processes were not observed in this audit.

Track retirement criteria and the 16 SQL files in the [open migration closeout](migration-closeout.md).

## Execution paths

| Boundary | Verified contents |
| --- | --- |
| Native backend | `backend/Cargo.toml` declares 12 executables with entry points in `backend/src/bin/luminovia-*.rs`. The backend tree contains 1,635 Rust files and zero JS, MJS, TS or Python files. |
| Supabase Edge | `supabase/functions/` has 140 TypeScript files, including 34 `*_test.ts` files, plus one JS file at `course-documents/vendor/pdf-runtime.js`. The 11 `index.ts` directories are accounts, calendar-feed, company-integration, course-documents, files, human-login, invite-lecturer, learning-lti, mail-admin, portal-api and website-enquiries. `deploy/hostinger/supabase/upstream/docker-compose.yml` defines the Deno-based functions service. |
| Host services | The 29 `deploy/hostinger/**/*.service` templates start 13 Rust commands, 9 systemd socket proxies, 6 Python commands and 1 Node command, counting the executable behind flock. These include alternatives and operator tasks. |
| Legacy delivery | Under `deploy/hostinger/`, `notification-push/luminovia-notification-push.service` starts Node `worker.mjs` and `notification-mail/luminovia-notification-mail.service` starts Python `worker.py`. The native counterparts are `finance/luminovia-push.service` and `finance/luminovia-notices.service`. The host updater itself still uses Python via `updates/luminovia-update.service`. |
| Build and tests | `.github/workflows/automatic-cms-release.yml` uses npm ci, npm run build and Node `deploy/hostinger/updates/package.mjs` even for native releases. `.github/workflows/ci.yml` also uses Node. Of 539 `scripts/**/*.mjs` files, 283 end in `-db-tests.mjs`, 64 in `-api-check.mjs` and 65 in `.test.mjs`. These file counts do not measure backend test parity. |

## Retirement gates

1. Verify the signed installed profile and residual files with both [native preflight checks](native-only-preflight.md). The release workflow enforces cumulative `PORTAL_RUST_` switches in order PACKAGE, STORAGE_ONLY, DELIVERY_ONLY, NO_EDGE and NATIVE_COMPOSE. The packager checks the installed baseline `d9d0bed6` for storage-only builds. This baseline does not identify the running commit.
2. Confirm native notices, push and webhook delivery, the mail and webhook workers, queue ownership and timer handoff before removing legacy delivery. `deploy/hostinger/updates/updater.py` enforces delivery ownership and rejects mixed artifacts. Verify delivery once per channel without overlapping senders.
3. Exercise all 11 ingress families with the installed configuration and verify internal clients separately. `deploy/hostinger/Caddyfile` returns 404 for unmatched function routes under NO_EDGE. The `/functions/v1/` prefix also serves explicit Rust proxies. Preserve those client URLs. The packager still collects Edge sources outside NO_EDGE. Require the updater's native function and Compose ownership checks before dropping the Deno service and sources.
4. Replace remaining Node release tasks and port each backend assertion to Rust before deleting the corresponding scripts. Retain browser fixtures and frontend build dependencies while their workflows still consume them. Database hook and RPC retirement require separate [consumer evidence](rpc-consumer-evidence.md).
