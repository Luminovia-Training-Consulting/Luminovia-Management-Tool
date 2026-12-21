# P1-18–20 operational evidence

Initial assessment of source at `01a7b2f512d329649772b5e13e0a2bd8f2a9e8e6`. The
initial review was read-only; it did not include database, installation,
deployment, backup or recovery operations. Subsequent offline test executions
are recorded in the appended execution record. Source presence and historical
test notes do not establish current deployment or acceptance.

## P1-18 — tests and characterization

The repository has several distinct verification layers: Vitest (`npm test`,
`npm run test:coverage`), focused PostgreSQL scripts under `scripts/*-db-tests.mjs`,
API checks, Playwright journeys under `tests/e2e`, runtime Node tests, and the
isolated `./portal test` acceptance runner (README.md; AGENTS.md “Build and
check”). The roadmap requires representative language-neutral behavioral
contracts and differential comparison, including authorization, errors,
database effects, idempotency, side effects, and editions (`REVAMP_ROADMAP.md`,
retired, §7). Existing tests are not evidence that these contracts have been
characterized comprehensively.

The task registry proposes a same-actor/same-idempotency-key concurrent job
claim characterization and points to `scripts/jobs-capacity-db-tests.mjs`,
`src/features/jobs/jobs.tsx`, and `vite.config.ts` (`tasks.json`, P1-18). The
database script and source are present. P1-18 remains `planned`; no test had been run
at the time of this initial assessment and no characterization result was then
recorded. The subsequent focused unit test result is recorded below; it does
not cover the proposed concurrent PostgreSQL behavior. `docs/architecture/revamp/STATUS.md` says proposed tests remain
to be executed and that coverage gaps block affected cutovers.

## P1-19 — deployment, backup and recovery

The Hostinger deployment surface includes Compose and Caddy, updater/release
verification, backup/restore code, systemd units, and Python/Node tests. The
task anchors are `deploy/hostinger/compose.yml`, `deploy/hostinger/Caddyfile`,
and `deploy/hostinger/backups/README.md` (task registry P1-19). The backup
guide documents encrypted complete sets, digest-pinned replica verification,
native isolated restore, and explicitly distinguishes those checks from
off-site independence, full VPS reconstruction, live recovery, and RPO/RTO
proof. It also labels installed timer checks as requiring observed readback.

The updater compares already-applied migration source byte-for-byte, rejects
removed or out-of-order applied history, and validates pending migration
inventory before planning (`deploy/hostinger/updates/updater.py`,
`migration_inventory`). Academy has a separate edition-targeted runner that
checks Auth/Storage/Realtime readiness, installation identity, exact migration
ledger/source digests, and serializes migrations
(`scripts/revamp/migration-history/src/academy.rs`). These are source-level safeguards, not
proof of a current installed release or successful operational rehearsal.

The task's digest-mismatch/recovery-witness proposal remained unexecuted at the
time of the initial assessment. The later offline suite outcomes are recorded
below. P1-19 is `planned`. Historical operational results in the backup
README and STATUS are explicitly tied to earlier dates/revisions or synthetic
fixtures; they do not prove this SHA's installed state, current monitoring,
alert delivery, independent-reader operation, or complete disaster recovery.

## P1-20 — editions, migration compatibility and baseline/performance harness

The product supports the internal Portal and White Label Academy, with Academy
managed and self-hosted deployment modes; LMS Standard/Premium and Academy
licensing are distinct dimensions (`docs/LMS-PACKAGES.md`,
`deploy/academy/README.md`, `deploy/hostinger/README.md`). The product matrix
documents edition/package gates, but no single verified supported-installation
matrix with exact versions and replay results was found. Academy migration
runner accepts only `customer-self-hosted` and `customer-managed`; it is not a
substitute for an end-to-end matrix across supported Portal, LMS package and
Academy combinations.

The updater enforces a migration-history prefix and exact source for applied
migrations before pending changes. Academy likewise validates source digests
and ledger ordering. `docs/architecture/revamp/migration-sources.tsv` records
historical migration identities and hashes. The SQL replay/export tools and
catalogue fixtures are present under `scripts/revamp/`. `STATUS.md` reports
isolated PostgreSQL fixture replays/catalogue exports, while explicitly stating
that full installer replay, retained-data upgrade cases, and API acceptance
remain outstanding. Those fixture results are not installer acceptance.

The roadmap requires representative baseline measurements (host, data,
concurrency, warmup, sample count, latency/throughput/resources/startup/install
times; §5), supported installer replay (§6.2), and baseline equivalence,
retained-data upgrades, interrupted-upgrade recovery and ledger semantics
(§14, gate GB). A baseline design exists in the roadmap, but no activated
baseline or complete measured performance harness result for this SHA was
found. P1-20 is `planned`; compatible edition matrix, replay, upgrade and
runtime evidence remain unresolved.

## Execution record and gates

Commands run for the initial assessment: repository/source reads (`cat`, `sed`,
`rg`, `ls`), `git status --short --branch`, `git remote -v`, and
`git worktree list`. No acceptance or test command had been executed at that
point. The subsequent executions are recorded below; they do not close the
listed gates. The current phase status keeps G0 open and the relevant replay,
tests, edition and recovery acceptance outstanding (`STATUS.md`;
`REVAMP_ROADMAP.md` (retired) gates G0, G1, GB).

## Offline execution record

Execution record for checkout `85bf94671f3641b59db855fccb2b1c215064addc`
(`codex/terra-c-operational`, based on `01a7b2f`). Commands ran in the isolated
Linux worktree on 2026-12-12. Node was `/workspace/work/luminovia-db-tools/node_modules/node/bin/node`
v26.13.1. Python was 3.12.14. For Node package resolution, ignored
`node_modules` was symlinked to
`/workspace/work/luminovia-dead-code-audit/node_modules`; it was not installed
or modified. Temporary fixture files for successful runs were directed to
`/dev/shm/terra-c-operational-tmp` because the root overlay had no free space.

This is offline tooling evidence only. No live instance, database migration,
deployment, backup, restore, or production command was run. No application
container or stack was started. The candidate `course-documents` test below
attempted to create its own isolated Docker fixture before the daemon rejected
that create request; it failed before the fixture started. Running this test
through the broad suite breached the task's no-Docker-actions constraint; the
attempt and resulting resource error are recorded here transparently.

## P1-18 — characterization and tests

The focused jobs characterization test passed: `src/features/jobs/jobs.test.ts`,
53 tests. This is unit/UI behavior evidence, not the concurrent PostgreSQL
claim/idempotency test proposed in `tasks.json`. The latter requires a database
fixture and was not run.

Exact command:

```sh
TMPDIR=/dev/shm/terra-c-operational-tmp \
  /workspace/work/luminovia-db-tools/node_modules/node/bin/node \
  node_modules/vitest/vitest.mjs run src/features/jobs/jobs.test.ts
```

Outcome: 1 test file passed, 53 tests passed, exit 0. Vitest noted that its
optional module cache could not be created under the symlinked `node_modules`
and continued without disk caching.

## P1-19 — self-host, deployment, backup and recovery

The credential checks now run in the Rust migration planner. Run them with
`cargo test --locked --manifest-path scripts/revamp/migration-history/Cargo.toml --bin migration-history recovered_credentials`.
An isolated PostgreSQL 17 run covered five synthetic runtime roles and three
fictional Auth users, including apostrophes in email addresses and rejection of
a changed password. This exercised the read-only psql stream without Docker.

The isolated backup/recovery unit suites that do not require Docker passed:

```sh
TMPDIR=/dev/shm/terra-c-operational-tmp \
  /workspace/work/luminovia-db-tools/node_modules/node/bin/node --test \
  deploy/hostinger/backups/postgres_recovery_witness.test.mjs
TMPDIR=/dev/shm/terra-c-operational-tmp \
  python3 deploy/hostinger/backups/test_complete_backup.py
# Current replacement for the historical Python reader suite
cargo test --locked --manifest-path scripts/revamp/migration-history/Cargo.toml --bin migration-history unpack::reader
```

Outcomes: Node 4/4 passed; Python backup 38 tests ran, 30 passed and 8 skipped;
Python recovery reader 7/7 passed. The 8 backup skips are native crypto cases:
`age` and `age-keygen` are not installed (`command -v age age-keygen` returned
no paths). A coordinator rerun located the workspace-provisioned `age` and
`age-keygen` 1.4.0 binaries and ran the same backup suite in the isolated
temporary filesystem. All 38 backup tests passed, including those eight cases.

An initial broader offline suite was run to discover runnable checks:

```sh
TMPDIR=/dev/shm/terra-c-operational-tmp \
  /workspace/work/luminovia-db-tools/node_modules/node/bin/node --test \
  deploy/hostinger/backups/*.test.mjs \
  deploy/hostinger/maintenance/*.test.mjs \
  deploy/hostinger/monitoring/*.test.mjs \
  deploy/hostinger/selfhost/*.test.mjs
```

Outcome: 114 tests total, 113 passed, 1 failed. The sole failure was
`deploy/hostinger/selfhost/course-documents.test.mjs`: it invoked Docker to
create its pinned Edge Runtime fixture, and the daemon returned `no space left
on device` while creating its layer. The root overlay was 32 GiB, 100% used,
with 0 bytes available (`df -h / /tmp`); `/dev/shm` had 7.9 GiB available.
Consequently this is not a pass for the Edge Runtime test. The broad suite was
not rerun. The self-host validator (now the Rust example `selfhost_check`) also invokes `docker compose
config`, so it was deliberately not run under the no-Docker-action constraint.

The updater's read-only CLI help parsed successfully and describes
`--plan-migrations` as read-only, but no actual migration plan was generated:
it requires a reviewed local release/history fixture. Exact inspection command:

```sh
python3 deploy/hostinger/updates/updater.py --help
```

The README's previously recorded installed VPS, backup and restore checks are
historical, revision-bound claims; this work did not revalidate their live state.
No installed release identity, scheduled backup freshness, replica, restore
receipt, external alert, or disaster recovery state was inspected.

## P1-20 — edition compatibility and migration/performance harness

No supported-installation matrix replay, baseline performance run, or restore
rehearsal was executed. A fresh PostgreSQL fixture replay is now documented in
the [replay evidence](replay-evidence.md): it applied all 772 migration files
and reports the Academy migration database suite passing for both customer
editions, including synthetic retained-data upgrades. This proves SQL replay
and the listed scenarios on that isolated fixture; it does not prove a
supported Hostinger installer run, hosted Supabase Auth/Storage/Realtime
readiness, installation upgrade from a retained supported instance, or
edition/package compatibility across the product matrix.
The linked replay itself states G1 remains open pending complete reviewed
responsibilities, dependencies, consumers and classifications in the supported
installation.

The supported updater's local fake-host regression suites were run separately
with temporary files on `/dev/shm`:

```sh
mkdir -p /dev/shm/terra-c-installer-evidence
TMPDIR=/dev/shm/terra-c-installer-evidence \
  python3 -m unittest discover -s deploy/hostinger/updates -p 'test_*.py' -v
```

Outcome: 85 tests passed, exit 0. The suite uses fictional releases and
temporary installations; updater tests replace external Docker, network and
physical recovery operations with fakes. This is updater policy, archive,
filesystem, lock and state-transition evidence, not an installer acceptance
run. The Academy fixture result in the linked replay and these updater unit
tests are complementary but do not combine into proof of the supported
installer's end-to-end migration path. P1-20 remains unverified; P1-18's
concurrent database characterization and P1-19's live operational evidence
likewise remain open. No task status or phase gate is advanced by this
document.

## Outcome and limits

Evidence collected is restricted to the exact commands and counts above.
The full root overlay prevented the Docker-based integration fixture from
starting. Local PostgreSQL replay and focused performance measurements are
recorded in [Linux replay evidence](replay-evidence.md). Complete supported
installation, cross-edition compatibility, service-level recovery and
representative performance remain open.


### Native self-host configuration and routing check

The Rust `selfhost_check` example replaces both Node validation scripts.
The actual maintenance binary generated disposable files and Docker Compose
rendered the nine-service compatibility and eight-service transitional profiles.
The Rust tests cover the listener fixture, route header matching, invalid
environment records and mount checks. Twelve delivery policy tests
passed after quoting an Academy workflow command ending in two colons.

For local route evidence the Envoy 1.40.2 executable was extracted from the
pinned Linux amd64 image after verifying the index, manifest and layer digests.
A local test adapter replaced container lifecycle commands with a subprocess,
bound the listener to an ephemeral loopback port and directed upstreams to
unused loopback addresses. All 66 HTTP probes passed against real Envoy.
This does not validate Docker isolation, container permissions, successful
application responses, queue ownership or the live deployment. Run the
documented `--gateway-routing` command with Docker for container acceptance.


### Standalone schema-5 verification

The self-host check also passes the source Compose definition and reviewed
relay and health fragments to the actual Rust package renderer. It validates
the plan with `luminovia-maintenance --verify-native-compose`, matches both
overlay digests and applies the removal, mail, mail administration, gateway
and database socket overlays using Docker Compose with disposable settings.
The effective plan had nine services including the Rust account removal bridge.
The database health command used readiness only. The installer retained
the pinned system database, JWT, Realtime and role initializers. The three
optional sources were absent. This is a local configuration result. Running
services, production routines and external callers require separate evidence.
