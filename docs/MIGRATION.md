# Production cutover runbook: Nuxt 4 and Schema 5 Rust

This runbook documents the completed architecture transition to the **Nuxt 4** (`frontend/`) web client and the **Schema 5 Rust** (`backend/`) runtime for the KVM 1 installation at `/opt/luminovia-portal`. See the [Hostinger migration guide](../deploy/hostinger/MIGRATION_RUST_ONLY.md) for provisioning, service order, and recovery, the [frontend cutover record](../frontend/MIGRATION.md) for UI/route verification, and the [migration closeout record](architecture/revamp/migration-closeout.md) for host-specific operational evidence.

## Cutover summary

- **Frontend:** Nuxt 4 + Vue 3 + Tailwind CSS v4 + shadcn-vue + Atomic Design (`frontend/.output/public`), replacing the retired React/Vite client.
- **Backend:** 100% Rust `1.100.1` (`native-compose-v1`, `PORTAL_RUST_STORAGE_ONLY=1`, `PORTAL_RUST_NO_EDGE=1`), replacing all Edge Functions and legacy Node/Python backend workers.
- **Database baseline:** All 784 historical migration entries through `20261213161000` match the [pinned statement digest](../backend/src/bin/updater/migration.rs) `KVM_PREFIX_SHA256`. Historical application migrations remain intact.

Keep automatic updates disabled until each target host has completed the recovery, CMS release, projection, and smoke-test steps below.

## 1. Backup and restore verification

Verify freshness and recoverability before changing a host:

```sh
backup=/opt/luminovia-portal/source/deploy/hostinger/backups/complete_backup.py
python3 -B "$backup" --check-fresh --max-age-hours 26
```

If freshness fails, capture a new encrypted backup inside an approved downtime window (`--run`, then re-run `--check-fresh --max-age-hours 26`). Record the completed set ID and manifest SHA-256. Confirm the matching off-host recovery identity and rehearse a restore into an isolated machine before proceeding. Verify Auth accounts, database state, Storage bytes, and pending queue consistency. See [backup and recovery](../deploy/hostinger/backups/README.md).

## 2. CMS release verification

1. Confirm the release archive, manifest, commit SHA, Rust binary hashes, and the Nuxt 4 static build (`frontend/.output/public` served with immutable `/assets/*` headers and SPA fallback).
2. Confirm `NUXT_PUBLIC_SUPABASE_URL`, `NUXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY`, and `NUXT_PUBLIC_BUILD_ID` match the target environment (or compatibility `VITE_SUPABASE_*` variables during rollout).
3. Keep automatic updates disabled, confirm no updater run is active, establish the maintenance lock, fence traffic, drain writers, and stop scheduled timers.
4. Stage the matching Rust binaries and separately verified root-owned database guard according to the [Hostinger procedure](../deploy/hostinger/MIGRATION_RUST_ONLY.md). Verify configured database, dedicated login roles, socket, grants, and release settings.

## 3. Reader projection refresh

Refresh the base projections with the matching release Reader before switching or restarting the API. Account setup reminders require `private.staff_accounts_people.setup_pending`, verified by `--check-cutover`.

Run the entire block in one shell as schema owner after confirming the container and login names for the target installation:

```sh
set -euo pipefail
umask 077
reader=/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-reader
reader_login=luminovia_reader
command_login=luminovia_command
psql_owner=(docker exec -i luminovia-supabase-db-1 psql -X -v ON_ERROR_STOP=1 -U postgres -d postgres)
work=$(mktemp -d)
trap 'rm -f -- "$work/base.sql" "$work/check.sql" && rmdir -- "$work"' EXIT
"$reader" "$reader_login" "$command_login" > "$work/base.sql"
"${psql_owner[@]}" < "$work/base.sql"
"$reader" --check-cutover "$reader_login" "$command_login" > "$work/check.sql"
"${psql_owner[@]}" < "$work/check.sql"
```

The [read-only check](../backend/src/bin/reader/cutover.rs) verifies login constraints, selected effective privileges, column types, and login references in the base views. If it fails, keep traffic fenced and investigate. Install the remaining approved worker and maintenance projections in the order specified by the [Hostinger guide](../deploy/hostinger/MIGRATION_RUST_ONLY.md), preserve any paired account-removal policy and executor, and reload the PostgREST schema cache only after installation.

## 4. Smoke test and rollback

Start the native services behind the fence and verify before reopening traffic:

- Private health endpoints, rendered Compose config (`deploy/hostinger/selfhost/compose.yml`), and active systemd timers.
- Role-specific reads and denials across all five roles (`admin`, `management`, `lecturer`, `company`, `participant`), cross-company isolation, and Reader readiness.
- Static Nuxt 4 entry point, SPA deep-link fallback, `/auth/callback` and `/auth/password`, `/assets/*` cache headers, course-room access, Storage SHA-256 integrity, and delivery ownership (one writer per queue).
- Installed commit SHA and visible browser build ID matching the release manifest.

**Rollback.** Before admitting writes, restore the rehearsed checkpoint covering the matching database, Rust binaries, and previous web build together. After admitting writes, fence traffic and reconcile newly written records and external deliveries before forward recovery. Never rewind admitted writes or replay deliveries blindly.
