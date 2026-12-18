# Daily verified maintenance

The authorised KVM 1 production instance checks official stable application and runtime dependencies daily. It never deploys an untested `latest` tag or rebuilds software on the small VPS. CI tests candidates on GitHub runners; the VPS pulls bounded immutable releases.

## Update sequence

`.github/workflows/daily-maintenance.yml` runs at 02:41 UTC and supports manual dispatch. Each npm ecosystem group, lockfile refresh, Node compiler, runtime image and Edge JSR pin has an independent candidate. Coordinated peers stay together. Prereleases and downgrades are excluded. A rebuilt multi-platform index matching the installed amd64 image is a no-op. The vendor Supabase bundle remains a preserved reference; the active composition is maintained separately.

Every changed candidate must pass `./portal test` and the actual ten-container self-hosted baseline-to-candidate check using retained fictional password-only accounts, current database permissions and file bytes. The check also confirms that no Auth factors are enrolled. Passing components are combined and tested again. Failed candidates remain on the working version and are retried on later daily scans. Failed combined verification uses a separately re-tested single passing candidate as a
bounded fallback; it does not force conflicting packages together.

The PR publisher accepts only fixed dependency/version/image files with exact tested base hashes and an unchanged main parent. It cannot change scripts, workflows, authorisation code or runtime secrets. It creates or reuses a deterministic separate maintenance branch, verifies GitHub's signed commit and exact parent, and opens or reuses the matching PR with `type:dependencies`, `area:devops` and `risk:high`. Retries must not create duplicate update PRs or overwrite changed branch content.

An existing open same-repository `codex/daily-maintenance-*` PR carrying the maintenance marker blocks publication of a second update PR with `maintenance_existing_pr_requires_resolution`. The publisher never automatically rewrites or closes a reviewed or human-edited PR. If main advances and the PR becomes outdated, a maintainer closes it; the next daily scan retests and regenerates the candidate against actual current main. Strict up-to-date CI blocks merging the old base.

The maintenance App has no main-rule exception. Native auto-merge waits for an independent review, latest-push approval, resolved conversations, all 15 required CI/security checks and an up-to-date PR. An already clean, ready PR may instead use the normal PR merge endpoint bound to its exact expected head SHA; the same native rules remain authoritative. The publisher never writes the main ref or dispatches main CI before merge. The protected `maintenance-signing` environment supplies a
short-lived repository-scoped App token; the publisher token needs only `contents: write` and `pull_requests: write`. The existing App/environment credentials are present and the additional PR permission was approved and granted for the single selected repository. Real token/publication workflow acceptance remains pending at this checkpoint. See [GitHub operational status](../../../docs/CONTRIBUTING.md). Active branch protection stays enforced while setup is pending.

The automatic CMS publisher uses application and security push results for the exact current `main` SHA. The operator path in the Hostinger runbook accepts a complete local isolated test run for the same commit. The checked-in server timer checks hourly. It installs verified assets from the immutable exact-main release and checks the branch again after download. Transient network failures back off without permanently suppressing the revision. [Hostinger release runbook](../README.md#publishing-a-release-manually)

Convert the pending maintenance PR to draft to keep it paused across future daily scans. Closing declines that exact candidate; after main changes, a later scan may publish a freshly tested candidate on the new base. Disabling native auto-merge alone cancels the current queue, but a later publisher retry can enable it again. No custom hold label is interpreted.

The manual `signature_probe_only` input checks the existing App credentials through a signed temporary branch and a real draft PR. It confirms PR classification, closes the draft and removes its branch; it never queues the diagnostic PR for merge. Its output identifies the probe PR/commit for operator inspection. Lost branch/PR responses are recovered only through the exact owned identity; existing refs, changed heads or unconfirmed commits are preserved for inspection and never reported as a
successful cleanup. Normal PR workflows may start for that temporary commit; observing or canceling those diagnostic runs is separate from claiming complete application acceptance. The application source must already have passed its own required checks.

## Retained accepted compensation and invoices

The candidate-owned upgrade probe (`luminovia-maintenance --daily-updates probe --create` / `--verify`, invoked by `--daily-updates candidate-check`) runs against both source phases.
Before upgrading, the lecturer uploads their own scanned executed-contract PDF;
an active password-authenticated administrator registers it and records the lecturer's receipt. The same
real Auth sessions accept a two-session legacy net-only job and submit an own
scanned invoice through the business APIs. A
commission-capable baseline additionally creates and accepts a second complete
job using that baseline's existing policy. The probe never chooses percentages,
changes policy or runs the candidate-only bootstrap before retention is checked.

After upgrading, fresh password-only sessions must reproduce the same accepted
amounts, original AUD currency, conditions/version, exact session digests,
gross/platform/net ledger, contract receipt, invoice/item/status/payment rows and
exact PDF hashes/bytes. Own RLS and business projections are compared with a
read-only physical snapshot. A separate lecturer must still receive no guessed
claim/invoice rows or contract/invoice metadata/bytes. Existing password,
roles, private-event and file format checks also remain required. Credentials
and captured records stay in the owned scratch directory's private ledger;
published summaries contain only anonymous counts, completed-check flags and the
canonical snapshot digest, never credentials or captured rows.

Older invoice-capable baselines without private role pricing may use their
existing exact, RLS-protected job projection when `job_offers()` does not yet
exist. Private role-pricing schemas must provide their actor-quote API; an API
error never falls back to raw price sentinels. A baseline predating invoice
support fails explicitly instead of claiming invoice retention. New schema
columns are allowed, while missing or changed pre-existing financial values fail
verification. A newly introduced revenue table must not fabricate legacy gross.

Focused contract/orchestration cases run with
`cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-maintenance maintenance::daily_updates::` and are
discovered by the canonical maintenance-test inventory. They use controlled SDK
fixtures; **the new combined native retained-data run remains required** before
claiming this witness passed on real Auth, PostgreSQL and Storage.

The historical retained-data fixture used main
`1de544d872706eebc95a942a1956254ed87ae40d`, with **36** released migration files.
Their bytes remain unchanged by this witness. The historical native pass on
`5876224200fc72d5d7fb312f03eb5e58a582d8c1` used the older 26-migration baseline
`e048edb7785bb40c29ddc2d5a76bd40b02580062`; it does not establish native acceptance
of this current integration. Under the shared QA lock, archive the exact current
accepted baseline separately and run the candidate checkout's controller:

```sh
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-maintenance -- \
  --daily-updates candidate-check --run \
  --baseline-root "$BASELINE_ROOT" \
  --baseline-commit 1de544d872706eebc95a942a1956254ed87ae40d
```

The candidate check runs wholly in Rust (Docker, OpenSSL, and Cargo; no Node dependency): it generates isolated self-host configuration via `maintenance::setup`, executes `luminovia-ops --local-seed`, `--local-api-check`, and `--local-invite-check`, runs the retained-data probe (`--daily-updates probe --create` / `--verify`), restores canonical public curriculum rows, and executes the `backend/tests/` Rust integration targets (`db`, `api`, `qa_smoke`) with `PORTAL_TEST_MODE=1`.

Record the exact tested candidate commit, baseline, discovered migration/API-suite
counts, both equal financial receipts and checked owned cleanup. The 36-migration
native run is still pending. An unchanged database image is a retained-data/source
upgrade check, not proof of a PostgreSQL image-version upgrade.

## KVM 1 storage-only mode

A storage-only package requires `PORTAL_RUST_STORAGE_ONLY=1`,
`PORTAL_RUST_PACKAGE=1` and `PORTAL_KVM_BASELINE=d9d0bed6`. This mode
targets the installed KVM database. It rejects forward SQL files, migration
replay and local upgrade fixtures. The updater checks all 784 installed
source digests through `20261213161000` before applying a release.

Run any PG17 image rehearsal separately on a disposable compatibility runner
with the original SQL sources and storage-only mode disabled. Capture and
promotion on a storage-only runner verify the proof against both pinned
inventories, including the full source paths, without expanding the archive.
Image digests, the source commit and the retained-data checks remain required.
A digest alone never authorises an image change.

## PostgreSQL and automatic recovery

PostgreSQL stays on the supported Supabase 17 series. A future 17.x pin needs a real retained-data candidate proof bound to both image digests and the exact migration inventory. PostgreSQL 18 requires a separately designed major migration. An unavailable or incompatible latest candidate is held visibly rather than labelled installed.

For full updates the server closes the public API, stops all configured backend writers and makes its existing update backup. The checkpoint helper then captures a private physical checkpoint of the stopped PostgreSQL cluster and its keys, Storage, Mailpit and affected persistent runtime volumes. Caddy is briefly paused for coherent TLS/config capture. Exact Compose labels, known mount paths, same-device layout, free space and copy hashes are required. The privileged
Docker controller uses ProtectSystem=full (read-only /usr, /etc and /boot); separate writable bind-mount carve-outs would break cross-directory atomic renames even on one filesystem. The helper itself accepts only the fixed owned mount paths.

### Native checkpoint handover

1. Rehearse on an isolated host with the same mounts and a fresh update backup. Resolve any pending v1 recovery first. The Linux filesystem must support `renameat2(RENAME_EXCHANGE)` on the same device for each pair of directories. The exchange is atomic per mount. The complete set is **not** a single filesystem transaction.
2. Install a separately reviewed Linux build of `luminovia-maintenance` with `finance-db` at `/usr/local/libexec/luminovia-native-database`, owned by root with mode 0700. Verify `--runtime-checkpoint-version` prints `runtime-checkpoint-v2` and `--update-backup-version` prints `update-backup-v1`. Both capabilities are checked before stopping writers. Set `PORTAL_RUST_CHECKPOINT_SHA256` in the operator's private `selfhost.env` to the independently verified lowercase SHA-256. If the socket or image guard is in use, its `PORTAL_RUST_DB_GUARD_SHA256` must identify the same binary.
3. Before downtime the controller checks the binary and protocol. A full update records `checkpointOwner=runtime-checkpoint-v2` alongside the new backup path. Once recorded, a missing pin or failed Rust check blocks the operation. The legacy `atomic_recovery.py` helper has been removed after the native checkpoint handover to `luminovia-maintenance` (`--runtime-checkpoint` / `--atomic-recovery`).
4. Only the updater under the maintenance lock may drive the checkpoint. Rust checks the backup, closed API marker and mount inventory, and only accepts a receipt from the same update. A successful candidate consumes the receipt before the public API reopens. On failure before reopening, the controller stops the runtime, Rust exchanges verified directories, and the controller confirms private health before marking the recovery restored. A changed marker, changed backup or consumed receipt blocks replay. Never use an older receipt for a forward retry.
5. On an interrupted exchange, keep the API closed. Inspect the private `rollback-state/manifest.json`, `copies` and `failed-state` together. The latter can contain a mix of prepared and failed trees during an interruption. Only a completed exchange establishes that all failed directories were preserved there. No automated replay after a partial exchange.

The same pin selects the existing full-update export. Under the maintenance lock the updater sends only the release commit and the Edge profile to `--update-backup`. Rust validates the maintenance marker, stopped writers, database identity and mount layout before and after the dump. It creates `database.dump`, password-free `roles.sql` and `storage.tar` under the fixed private update directory. The updater accepts only a completed receipt with the requested commit and a generated directory name. If the pinned program fails, stop and investigate. The old export is available only before native handover.

### PostgreSQL image rehearsal

An engine change requires a separately approved Linux build of `luminovia-maintenance` with `finance-db`, including for installations without a host database socket. Install it following the [operator pin instructions](../finance/native-database.md#prerequisites). Record the independent SHA-256 as `PORTAL_RUST_DB_GUARD_SHA256` in the private `selfhost.env`. Update `luminovia-updater` first with the existing database image; image preflight uses `luminovia-maintenance` directly (the legacy Python helper has been retired). Never install an unreviewed staged executable as the root guard.

Before downtime the controller checks the program identity and runs `--postgres-preflight-plan TREE` against the release-bound DAO catalogue. When the public API is fenced, the controller sends the candidate database settings over standard input to `--postgres-preflight`. Rust verifies the stopped writers, fresh backup and mounts. It copies a stopped cluster, resumes the same original container ID and starts the candidate only against the private copy, with no network or published ports. Cleanup requires matching container ID and ownership label. Investigate retained private directories under `private/postgres-preflight` if ownership cannot be established. All connectable databases, data/role/policy/function digests and actual collation versions must agree. The development gate currently caps this physical probe at 1 GiB PGDATA. Larger clusters require reviewed capacity work.

Pending migrations use PostgreSQL limits of five seconds to acquire a lock, three minutes per statement and four minutes per transaction, including the migration history write. The updater budgets 15 minutes for the batch and shortens the transaction limit when less time remains. After the checkpoint and before each migration, the filesystem that holds PostgreSQL data must have space for the current database size plus a 2 GiB operational reserve. The isolated candidate upgrade uses the same limits and reports the number of replayed migrations and elapsed batch time. The migration history continues to contain the original SQL bytes.

Before opening access, every runtime container, private Auth health/JWKS and exact HTTPS frontend must pass. If activation fails before public access resumes, the updater restores the source and physical checkpoint, recreates the old services and checks private health before reopening. It retains failed candidate data privately.

If a failure occurs after public writers resume, the updater re-closes access and keeps the new database and Storage writes. A forward retry requires the exact failed immutable prerelease in the recovery record, with every migration already applied. The operator runs the updater with `--once --retry-failed --package` and `--manifest` for that release. The updater verifies its published manifest and archive even if main has advanced. The retry takes a fresh checkpoint that includes the writes admitted by the failed release. If the retry fails before reopening, that fresh checkpoint is the recovery point.

Static/controller-only releases keep the existing zero-restart path, without a database backup or service stop.

## Daily OS and complete recovery sets

The release stages `deploy/hostinger/backups/database-queries.json` for both backup and image preflight. The helper verifies the plan digest before stopping PostgreSQL. The Rust planner supplies read-only probes for server version, database inventory and both collation catalogs. The helper compares the database names and checks actual versions against recorded versions. The fingerprint probe runs under a single read-only, repeatable-read snapshot. PostgreSQL hashes each projected record with SHA-256 before it leaves the server and sorts binary hashes to preserve multiplicity without depending on locale. Section boundaries and qualified table names (also hashed) cover empty relations. The verified native maintenance binary reads this stream through a pipe, checks its framing and computes one digest per database. All profiles use the same Rust verifier. A failed verification aborts the probe. Historical MD5-based witnesses cannot be compared to these fresh pairs. On a verified edge-free installation, any running legacy functions container blocks the probe.

[Complete encrypted backups](../backups/README.md) run at 02:00 UTC with a persistent timer. `configure-os-daily.sh --apply` configures official Ubuntu stable/security/updates packages at 03:00 UTC, including distribution-provided Docker. No distribution release upgrade, proposed/backports or additional repository is enabled. A fresh complete verified backup is required before maintenance; failed backup creation blocks OS updates. The global maintenance lock coordinates OS, app, complete backup
and database work.

A separate required-reboot timer runs under the same maintenance lock with a fresh complete backup; unattended-upgrade itself cannot schedule an asynchronous reboot. A /run marker fences new maintenance until boot. Necessary reboots are scheduled for 03:30 UTC (04:30 Frankfurt winter / 13:30 Brisbane). This activates newly installed kernels and can briefly interrupt the development portal. Do not describe a scheduled reboot as an already tested reboot. The OS installer validates the effective
APT policy and a genuine unattended dry run before enabling the timer.

Daily encrypted sets are local to the VPS unless separately configured off-site; the first desktop recovery drill is an independent off-server copy. The paid Hostinger daily full-VM backup requires its specific purchase approval. No recurring desktop upload is promised while the desktop is offline. Preserve the off-server age recovery identity securely.

## Operations

To identify the recorded installed release on the live CMS host, run as an authorised host administrator:

```bash
sudo /opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-updater --installed
```

Success prints only `status: installed`, `version: cms-dev-<commit>` and the full 40-character `commit` as JSON. This is distinct from `--check`, which asks GitHub for a candidate. The offline diagnostic compares the private last-success commit with the active static release while holding the updater's existing shared read lock. It returns nonzero without a version during an update, maintenance or required recovery, or if local evidence is missing, inaccessible, invalid or inconsistent. A failed candidate is never reported as the installed release.

This diagnostic is not exposed to browser users and does not certify current HTTPS health, package publication, database migration history or backend configuration. Check those separately before accepting a deployment.

Inspect `systemctl list-timers luminovia-update.timer luminovia-complete-backup.timer apt-daily-upgrade.timer luminovia-required-reboot.timer`, their service journals, `private/updates/state.json` and `private/backups/state.json`. GitHub daily workflow summaries identify held/failed candidates. Never print environment values, role dumps or secret configuration. Normal operation needs no Git clone on the VPS and introduces no new resident update daemon.
