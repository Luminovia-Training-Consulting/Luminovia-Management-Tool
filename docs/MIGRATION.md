# First cutover to the Schema 5 Rust backend

Use this checklist for the existing KVM 1 installation at `/opt/luminovia-portal`. The [Hostinger migration guide](../deploy/hostinger/MIGRATION_RUST_ONLY.md) covers provisioning, service order and recovery. The [migration closeout record](architecture/revamp/migration-closeout.md) tracks outstanding evidence.

**Hold the cutover.** The live migration history matches all 784 entries through `20261213161000` and the [pinned statement digest](../backend/src/bin/updater/migration.rs) `KVM_PREFIX_SHA256`. The legacy application is still serving traffic. The update timer is disabled. The application backup passed ciphertext and freshness checks on 2026-12-20. Recovery remains unverified. Confirm the matching private identity off host before relying on any backup. The Rust release binaries, native database guard and Reader projections still need to be staged or installed.

## 1. Establish recovery before changing the host

Run the installed legacy helper as the host operator while the old installation is intact. This first check is read-only.

```bash
backup=/opt/luminovia-portal/source/deploy/hostinger/backups/complete_backup.py
python3 -B "$backup" --check-fresh --max-age-hours 26
```

If freshness fails, stop and inspect the reason. **The following capture interrupts service.** Run it only in an approved downtime window with the legacy helper and backup configuration verified.

```bash
set -euo pipefail
backup=/opt/luminovia-portal/source/deploy/hostinger/backups/complete_backup.py
python3 -B "$backup" --run
python3 -B "$backup" --check-fresh --max-age-hours 26
```

Record the completed set ID and manifest hash. Copy the encrypted set off host and rehearse a restore on an isolated machine. Keep the private recovery key off the production host. Verify account, database, Storage and queued-work consistency. A freshness result alone cannot establish recoverability. See [backup and recovery](../deploy/hostinger/backups/README.md).

## 2. Prepare and rehearse the manual change

1. Verify the release archive, manifest, commit, binary hashes and matching web build. Rehearse on a restored copy. Schema 5 uses `native-compose-v1`, `PORTAL_RUST_STORAGE_ONLY=1` and `PORTAL_RUST_NO_EDGE=1`. Leave historical application migrations in place.
2. Keep automatic updates disabled. Confirm no update is running. Establish the maintenance lock, fence traffic, drain writers and stop scheduled work. Record the previous release, service states and a recoverable checkpoint before changing any runtime files.
3. Follow the [Hostinger procedure](../deploy/hostinger/MIGRATION_RUST_ONLY.md) to stage the matching Rust binaries and separately verified root-owned database guard. Verify the configured database, dedicated login roles, socket, grants and release settings. Stop on any mismatch.

## 3. Install and check the base projections

For an existing Rust installation, refresh the base projections with the matching release before switching the API. Account setup reminders require the boolean column `private.staff_accounts_people.setup_pending`. The Reader's `--check-cutover` verifies that the column exists and is readable. Keep traffic fenced if it fails. No password reset, invitation replay or change to profile activation is part of this refresh.

Use the staged release Reader as the schema owner against the verified target. The following Bash example uses the standard container and login names. Confirm them against the installation first. Run the entire block in one shell. Each generator must succeed before its SQL reaches PostgreSQL.

```bash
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

The [read-only check](../backend/src/bin/reader/cutover.rs) verifies login constraints, selected effective privileges, column types and login references in the base views. A failure leaves the base installation committed. Keep traffic fenced and investigate. Record both exit statuses and the release hash.

Install the remaining approved worker and maintenance projections in the order specified by the [Hostinger guide](../deploy/hostinger/MIGRATION_RUST_ONLY.md). Preserve any paired account-removal policy and executor. Reload the PostgREST schema cache only after installation. A cache reload cannot create views. The updater does not perform this refresh for the operator.

## 4. Verify before reopening

Start only the reviewed native services behind the fence. Check private health, the rendered Compose services, role-specific reads and denials, Reader readiness, course-room access, Storage and delivery ownership. Confirm one writer per queue and reconcile pending work. Compare the installed commit and browser build to the manifest. Record the results before releasing traffic. Keep unattended updates disabled until their compatibility has been verified separately.

**Recovery.** Before admitting writes, use the rehearsed checkpoint procedure to recover the matching database and runtime together. After admitting writes, fence traffic and reconcile new records and external deliveries before forward recovery. Never rewind admitted writes or replay deliveries blindly.
