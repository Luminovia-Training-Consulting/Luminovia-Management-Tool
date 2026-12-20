# Fresh installation and upgrade with retained data

**MIG-CLOSEOUT · Partial evidence · Open**

The 16 December 2026 review covered `f06ef63d1867644e9b604d98ca9149ae5b05c62a`. All checks used local test data. The private tmpfs work directories and temporary PostgreSQL cluster were removed afterwards. The review involved neither KVM 1 nor customer data. Python and Node commands below identify historical tests. The current checkout uses the [Rust updater](../../../backend/src/bin/updater/orchestrator.rs) and [Rust database tests](../../../backend/tests/db/main.rs).

## Results

| Check | Observation |
| --- | --- |
| Initial configuration | The existing Rust binary `luminovia-maintenance --generate-env` created server, browser and notification configuration files with mode `0600`. The browser file contained only `VITE_SUPABASE_URL` and `VITE_SUPABASE_PUBLISHABLE_KEY`. A second invocation failed as expected and all three files remained byte-identical. |
| Updater | All 91 tests passed in `deploy/hostinger/updates/` with `python3 -B -m unittest -q test_updater test_reviewed_migrations` and Node execution blocked. The Rust example `archived_test_sources` matched the previous Node helper's names and contents for all 784 archived sources. These tests required Rust and locally cached Cargo dependencies for `scripts/revamp/migration-history` (`cargo fetch --locked` before the offline run). They used real temporary archives, locks, files and release links. The adapter simulated external changes. Coverage included first activation, preservation of private configuration and rejection of changed migration sources. |
| Archive and version evidence | The decompressed `supabase/migration-history.gz` matched the pinned digest. All 784 source lengths and SHA-256 values matched the manifest. `luminovia-release-check --migration-ledger` confirmed 784 entries through `20261213161000` and the digest from `backend/src/bin/common/storage_pin.rs`. `luminovia-maintenance --verify-storage-history` confirmed the full order with `storage-d9d0bed6-v1`. Four separate tests returned exit code 1 for a missing entry, a duplicate, two transposed entries and a one-space change. |
| Database and data retention | PostgreSQL 17.12 ran exclusively through a private Unix socket. The archived `20261115180559_finite_schedule_intervals.sql` migration ran through `updater.migration_sql` against six minimal tables. All twelve records matched across both installation orders. All six constraints were active. The recorded migration source matched byte for byte. |
| Failure case | A historical `infinity` end time in `global_events` stopped the update. No new constraint or history entry remained, and the offending record was unchanged. Removing only that synthetic fixture allowed a successful retry. The installed system also rejected an infinite job deadline. |

## Test data and reproduction

The one-off database exercise started with an empty UTF-8 cluster, UTC, locale C and an empty `supabase_migrations.schema_migrations` table. Each of `course_sessions`, `job_sessions`, `assignment_sessions`, `personal_events` and `global_events` contained two records with integer keys 1 and 2 and column order `id, starts_at, ends_at`. Intervals ran from 08:00 to 13:00 on 3 January 2027 at UTC+1 and 12 July 2028 at UTC+2. The `jobs` table used the same keys with deadlines NULL and `2028-05-01T10:00:00Z`.

The first run inserted data after migration. The second populated newly created test tables before upgrading. In the table order above, the comparison used PostgreSQL JSON rows sorted by ID, each with a trailing newline. The SHA-256 digest matched before and after the upgrade and after the fresh load.

| Evidence | SHA-256 |
| --- | --- |
| Twelve JSON rows | `ee7df5b6dd6ed996629bdd0dcd5b67d7ad9b08bb26993f246acca00a43dde7b2` |
| Canonical version list | `c2024add8f4ad4d00782487dba8aa62aadd6a9ec53df74dedc50f05004b71110` |
| Existing local debug binary `luminovia-maintenance` | `076494cee759ebf70e913551e490a5e2615a6a3e325452a9457baffce0276d52` |
| Existing local debug binary `luminovia-release-check` | `13c09e77d56be67fdc45dc23a4f0ccde69e46445baba6c7b8aec77b7eee2b615` |

The two executables came from `backend/target/debug/` without rebuilding. Their digests identify the tested files. Their correspondence with a signed release remains unverified.

## MIG-04 · Migration history verification

The previous query read only the first element of `statements`. An extra element went unnoticed even when all 784 checksums matched. The updated host updater passes the entire field to `backend/src/bin/maintenance/baseline.rs`. Rust requires exactly one source per version. The legacy migration planner also checks the entire list and rejects duplicate versions before merging.

The candidate Rust verifier must understand complete rows during cutover. At the time of this exercise it also accepted the earlier `source` format to let an existing controller perform the transition. An old controller cannot report extra elements. Test the updated controller and current candidate together for acceptance and retire the transition parser after cutover.

After the change, 90 updater tests and two separately compiled Rust module tests passed. The updated module accepted all 784 archived sources in both formats and rejected an extra element in the last version. On the isolated PostgreSQL cluster the new query returned the full list. The planner detected an appended second element and refused adoption. This follow-up exercised the updated module separately from the debug build above.

## Full 784-migration database exercise

After `887544e`, two independent PostgreSQL 17.12 database exercises used only synthetic data, the Auth fixtures from `scripts/testing/database.mjs`, Supabase Vault 0.3.1 with a disposable test key and pg_net 0.20.3. A local adapter sent the test processes directly to `psql` on the private Unix socket. Docker and systemd orchestration did not run.

| Historical repository invocation | Result |
| --- | --- |
| `node scripts/reviewed-upgrade-retention-db-tests.mjs --fresh` | All 784 sources replayed into an empty database with Auth fixtures. A repeat check verified the stored sources and found no pending entries. |
| `node scripts/reviewed-upgrade-retention-db-tests.mjs` | The 18-migration baseline at `bb322746` received retained data. The remaining 766 migrations preserved accounts, courses, contracts, invoice and payment, chat history with revisions and read state, file metadata and selected storage limits. The check covered encrypted message bodies, access permissions and an unchanged repeat run. |
| `node scripts/reviewed-updater-db-tests.mjs` | Five groups passed, including UTF-8 and CRLF in the journal, concurrent entries, transaction boundaries and write failures. |

The historical commands normally used the dedicated local Supabase test container. The updated Python controller and reviewed migration suites passed 104 tests. Current equivalents include [upgrade retention](../../../backend/tests/db/reviewed_upgrade_retention.rs) and [reviewed updater](../../../backend/tests/db/reviewed_updater.rs).

Rust generates queries for size, database enumeration, history, locking and journal insertion. The installed controller checks its own section of `deploy/hostinger/backups/database-queries.json` before use. Install that package with the matching controller. The three variable journal fields allow only a 14-digit version, a verified migration name and hexadecimal UTF-8 bytes. The historical SQL still runs as an approved migration.

## Outstanding acceptance

The [earlier native installer evidence](installer-acceptance.md) covers 772 migrations. The later database exercises cover the historical 784-migration route. A complete fresh Supabase installation, upgrade of a representative retained copy with the current release and comparison of all application data remain open. The isolated exercise did not run the container-dependent `scripts/revamp/check-staged-upgrade.mjs`.

Repeat both installation paths under the same approved runtime, including Auth, Storage, Realtime, API, permissions, workers and delivery. Refresh the [matching reader and command projections](projection-releases.md) while writes remain fenced, even if the historical ledger has no pending migrations. Document the [full data comparison and production verification](migration-closeout.md) separately. Retiring the archive also requires both paths to work without replaying historical SQL.
