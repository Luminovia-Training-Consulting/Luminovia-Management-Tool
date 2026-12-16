# Phase 1 SQL inventory and open classification

## Scope and evidence status

This document records the SQL evidence available in the revamp worktree at
`01a7b2f512d329649772b5e13e0a2bd8f2a9e8e6` (12 December 2026). It is a
discovery summary, not a claim that G1 is accepted. The repository has replay
and exporter evidence described below, but the complete reconciled catalogue,
per-routine classification, effective actor matrix, retained-data upgrade
acceptance, and performance evidence are still open. See [STATUS.md](STATUS.md)
and the requirements in [REVAMP_ROADMAP.md](../../REVAMP_ROADMAP.md#6-phase-1--complete-inventory-and-sql-analysis).

The checked-in manifests document migration source identity, not a complete
semantic diff. There is no checked-in per-version record of every object
created/altered/dropped, data transform, dependency, security change, and
supersession decision. Do not infer those facts from filenames or the latest
schema alone.

## Migration chronology and replay evidence (P1-11)

| Snapshot | Migration evidence | Replay/catalogue evidence | Limit |
|---|---|---|---|
| Reference `9823c5aab6588d2a4e63e4ae0161b5288ab27e52` | [migration-sources.tsv](migration-sources.tsv): 766 unique versions, tracked path, Git blob ID and SHA-256 from raw Git blobs | [STATUS.md](STATUS.md) reports isolated Supabase PostgreSQL 17.6 fixture replay; 9,400 catalogue objects and 3,128 grant entries | Not the full supported installer or retained-data upgrade acceptance |
| `c83799efc079730e3b26e59c594eee818c5085b9` | Four additions in [main-c83799ef-migration-additions.tsv](main-c83799ef-migration-additions.tsv); original 766 blobs unchanged | Disposable clone accepted four additions: 9,407 objects and 3,134 grants | Fixture replay only |
| `26ee25ffc225bed3f53742fd3c2fdaaa3d90bea9` | Two additions in [main-26ee25ff-migration-additions.tsv](main-26ee25ff-migration-additions.tsv); source tree 772 migrations | Disposable clone accepted both additions: 9,420 objects and 3,139 grants | Fixture replay only; current installer ledger not established by this document |
| Upstream `main` `d6a3422a7ef2df5f9bfc9454d090be7863957470`, pinned Rust revision `959bbd90d7d949ee71d9b8d5d5a5306a98cbec6f` | Four additions in [main-d6a3422-migration-additions.tsv](main-d6a3422-migration-additions.tsv); all prior 772 source identities reconcile unchanged; the migration trees at both revisions are identical and contain 776 files | No new replay evidence is claimed here | Source integrity at the pinned Rust revision; installer ledger and migration effects remain separate verification |

The verified source count at pinned Rust revision
`959bbd90d7d949ee71d9b8d5d5a5306a98cbec6f` is 776
`supabase/migrations/*.sql` files; its migration tree equals upstream `main`
revision `d6a3422a7ef2df5f9bfc9454d090be7863957470`. The four continuation
rows plus the three historical manifests reconcile all 776 paths, with unique
migration versions and matching Git blob IDs and raw-source SHA-256 values.
The manifests should be treated as source-integrity snapshots. They do not prove
that the database's `supabase_migrations.schema_migrations` ledger is an exact
prefix or that each installer path applies the same transaction wrapper.

### Runner facts from source

- `scripts/academy-migrations.mjs` sorts migration filenames, constructs the
  Academy ledger and compares stored statement digests against the expected
  release inputs. It rejects a ledger containing unknown/changed entries or a
  missing earlier release version, with the error “The migration ledger is
  not an exact prefix of this release”. Source inspection is not evidence that
  a live or disposable ledger passed this check.
- `scripts/migration-transaction.mjs` wraps five named legacy migration files
  only when their source SHA-256 matches the pinned expected digest. This is
  installer behavior distinct from editing the historical SQL bytes.
- `scripts/testing/database.mjs` selects and lexically sorts migration SQL
  files and submits them to its database replay helper. It serializes replay
  for a restricted local container-name pattern because some migrations alter
  cluster-wide role settings. Its lightweight fixture creates stand-in `auth`
  objects; it is not a Supabase product image replay.
- The isolated Linux replay summarized in STATUS is the strongest recorded
  catalogue fixture evidence here. Image digests, full supported-installer
  receipts, exact ledger contents, extension versions, and replay checksums
  should be attached to the accepted G1 evidence package before relying on
  these counts as a release baseline.

Migration classification remains pending per release file: schema-only vs
data-changing, reference data, object effects, ordering/dependencies,
security effects, dynamic SQL, supersession, and compatibility with supported
installations. In particular, statement hashes alone do not describe changes
in a migration's semantics.

## Active catalogue coverage (P1-12, P1-13)

The exporter `backend/examples/catalogue_inventory.rs` emits deterministic JSON from
PostgreSQL catalogue metadata in a read-only transaction. Its application
scope is `public` and `private`, plus named managed boundary relations in
`auth` and `storage`. It captures relation kinds including tables, partitioned
tables, views, materialized views, foreign tables and sequences; routines and
overloads; types; extensions; owners and ACL source data; RLS/policy and
trigger/constraint/index metadata. [`catalogue_dependencies.rs`](../../../backend/examples/catalogue_dependencies.rs)
exports scoped direct `pg_depend` edges, including view definitions and
attached constraints. STATUS reports 12,796 historical SQL export edges for the 770-migration
fixture and stable repeated output. The dependency query explicitly documents
that PostgreSQL does not track all string-body/dynamic SQL references and that
it does not expand indirect calls or incoming references.

`backend/examples/catalogue_access.rs` records checks of routine
execution and schema usage for the three Supabase API roles. STATUS reports
8,184 routine checks and six schema usage checks on the same fixture. These
are catalogue-level role checks; PostgREST exposure, caller identity, RLS row
visibility, and behavior under pooled connection reuse are separate questions.

The 772-migration catalogue has 2,732 application routines. The
`reviewed-routine-cohort.json` records a reviewed, exact-catalogue-bound cohort
of ten invoice/access routines, with identical active definitions reported
for the 770- and 772-migration fixtures. Eight are classified SQL_KEEP and two
SPLIT; this cohort is expressly partial. The routine classification validator
(`backend/examples/routine_classification.rs`) enforces complete unique
signature coverage against a supplied catalogue and flags `UNKNOWN`, but
validator success would establish coverage/format, not the correctness of the
judgments.

**Still open:** checked-in full catalogue artifacts for the accepted exact
fixture, complete per-signature caller/effect/test/classification evidence,
external and scheduled callers, reference-data reconciliation, and manual
review of dynamic SQL and routine-body dependencies. No routine should be
marked RETIRE_CANDIDATE solely because static source search has no match.

## Security boundary: grants, RLS, identity (P1-14, P1-17)

The catalogue query preserves ACL distinctions including null ACLs (where
PostgreSQL defaults apply), empty ACLs, explicit ACLs, and default ACLs for
future objects. The access exporter adds effective role-level routine execute
and schema usage checks. These answer different questions: a routine's
`EXECUTE` privilege does not establish PostgREST exposure or row-level
authorization. Policy text and enabled/forced RLS state likewise do not by
themselves establish the effective identity and records visible at runtime.

The repository's architecture policy requires Supabase identity and
current-resource authorization to remain authoritative, actor context to be
propagated safely per transaction, pooled connection isolation to be verified,
and database-owner/service-role credentials not to become the default
user-facing identity. P1-14 specifically anchors the import exception in
`supabase/migrations/20261211083733_course_json_direct_platform_staffing.sql`;
its required test is transaction-scoped exception cleanup and denial of a
direct helper call. The exact deployed ACL/policy state and pool-reuse result
are open.

P1-17 anchors client session-cache behavior in
`src/features/auth/session-cache-boundary.ts` and
`src/features/auth/auth-context.test.tsx`, and the privileged authenticator
policy in `supabase/migrations/20261122013600_privileged_authenticator_policy.sql`.
Those source anchors motivate characterization; they do not prove the active
MFA policy, current native TOTP session behavior, tenant isolation, or token
handling against the replayed service stack. Resolve these with fictional
actors across anonymous, authenticated, suspended/revoked, tenant/resource,
and AAL1/AAL2 cases, and verify state does not leak when a pooled connection
is reused.

## Integrity and transaction invariants (P1-15)

`catalogue_inventory.rs` captures active triggers and constraints; the dependency
exporter captures scoped constraint relationships. This is the right source
for active object state, while migration history remains necessary to explain
why an object exists and whether it supersedes another implementation.
Migration P1-15 anchors include
`supabase/migrations/20261115111133_portal_foundation.sql` (constraint at the
task anchor) and
`supabase/migrations/20261122115202_fence_blocked_lecturer_quote_status.sql`.
The roadmap requires claim/idempotency and concurrent-capacity behavior to be
characterized. STATUS does not yet report accepted results for the proposed
duplicate-key and last-place contention cases.

The open question is the **active claim definition and actual lock sequence**:
identify each transaction entry point, lock target and ordering, uniqueness
or exclusion constraint, retry/error mapping, rollback effects and outbox/audit
side effects. PostgreSQL dependencies do not encode all lock sequencing or
dynamic SQL, and source review alone does not establish race behavior. Keep
these invariants in SQL where atomic relational guarantees require it; do not
port orchestration without preserving that boundary.

## Indexes and aggregation (P1-16)

The catalogue exporter records index definitions and associated relation
metadata. P1-16 source anchors identify
`supabase/migrations/20261210221003_company_monthly_spending_window.sql` and
`supabase/migrations/20261210220011_page_company_invoice_intake_agreements.sql`.
The former is a reporting-window source anchor; the latter is a query/index
source anchor. Source inspection does not prove that an index is used or that
its removal is safe. The roadmap explicitly forbids dropping indexes just
because usage counters are zero.

No accepted plans or representative data-distribution evidence are recorded
here. Capture `EXPLAIN (ANALYZE, BUFFERS)` only on the isolated fixture or a
representative non-production dataset, with query, parameters, PostgreSQL
version, row counts and plan. Test reporting boundaries with IANA timezone
behavior (including Berlin DST), half-open month windows, and currency-separated
aggregation. Do not run costly plans on production under this inventory task.

## Per-routine decision register

The complete 2,732-routine active catalogue is not available in this document
as a per-signature register, and the ten-routine reviewed cohort is not a
substitute. Therefore this inventory makes **no new blanket classification**
of the remaining routines. Use the roadmap classes with evidence at the full
identity signature level:

| Class | SQL inventory disposition |
|---|---|
| `SQL_KEEP` | Retain relational queries/aggregation, integrity, authorization, locks, and atomic behavior in PostgreSQL; document exact signature, callers, effects, grants, tests and dependencies. |
| `RUST_MOVE` | Only after characterization proves application-oriented/pure behavior and all consumers, permissions, errors and side effects are mapped. |
| `SPLIT` | Name the transaction seam and preserve database-enforced invariants and side-effect atomicity. |
| `RETIRE_CANDIDATE` | Candidate only; prove no static/dynamic/external/scheduled callers or supported-version dependency, and handle removal separately. |
| `UNKNOWN` | Keep visible with owner, question and evidence needed; block dependent migration while critical uncertainty remains. |

Minimum follow-up for G1 is a versioned catalogue artifact and complete
classification file tied to the exact catalogue hash; source caller and
external-consumer reconciliation; manual dynamic-SQL review; effective actor
authorization matrix; lock/concurrency characterization; migration effect and
supersession ledger; representative isolated plans; and independent review.

## P1-11–17 disposition

| Package | Evidence present | Open acceptance boundary |
|---|---|---|
| P1-11 | Raw-source manifests, runner source review, fixture replay counts | Supported installer receipt and exact ledger/extension/image evidence; per-migration semantic chronology |
| P1-12 | Catalogue exporter and replay object counts | Complete accepted active schema/reference-data artifact and retained-data behavior |
| P1-13 | Routine/dependency exporters, 2,732-routine count, ten-routine cohort | Exact signatures reconciled to all callers, behavior, ACLs and classification |
| P1-14 | ACL/RLS metadata and role access export; scoped-import migration anchor | Runtime effective authorization, direct helper denial, transaction cleanup and pooled identity |
| P1-15 | Trigger/constraint catalogue and source anchors | Active claim/lock order plus duplicate retry and last-capacity contention results |
| P1-16 | Index metadata and reporting migration anchors | Representative non-production plans, distributions, and timezone/currency boundary behavior |
| P1-17 | Client cache tests/source and authenticator policy migration anchor | Active MFA/authentication policy, tenant/revocation matrix, tokens and pool isolation |

## PostgreSQL 17.12 fixture and release verification for 776 migrations

The migration tree at Rust revision `cf521222de5a157e164ad952dd685decdf0f1f88`
matches `main` at `d6a3422a7ef2df5f9bfc9454d090be7863957470`.
The repository's `scripts/testing/prepare-database-template.mjs` completed
the 776-source replay in a disposable, network-isolated Supabase PostgreSQL
17.12 container with emulated Auth helpers. The fixture used the image digest
`sha256:8630950b489ecc70563300180287a98c192a4a48f5ae00b4febdaeea1abe85de`.
The full installer and native Auth paths require separate verification.

| Export from scripts/revamp | Result | SHA-256 of raw JSON |
| --- | --- | --- |
| catalogue_inventory (historical SQL export) | 9,423 objects including 2,734 routines and a separate 3,141 grant records | `887269d799c87d9f7d2c41715edb9650ee23aa6b2ad434ab28f880c441c256ff` |
| catalogue_dependencies (historical SQL export) | 12,815 dependency records | `2c94ee59e4824f6e10317b0856d7e0f578918695662b655623521ad72663acf1` |
| catalogue_access (historical SQL export) | 8,202 routine execution checks and six schema usage checks | `31ca39b8f1db7bced05d327f5b8faa030daa8ade3a9b93d434ead83886193564` |

All three digests above remain historical SQL baselines.
Use the [replay commands](replay-evidence.md) to compare the Rust exports.

The previous 772-source fixture has 2,732 routines. Comparing schema, name,
identity arguments and active routine metadata found two additions and
14 changed definitions, all in `private`. All 16 have an explicitly empty
search path. In this fixture, `anon` lacks private schema usage and execute
on all 16. The `authenticated` role has schema usage and execute on seven
of these routines. The `service_role` role has schema usage and execute on
one of them, `prepare_notification_email(uuid, uuid)`. These checks describe
database privileges. Wrapper reachability and actor-level authorization
require their own tests.

| Source version | Observed routine changes | Remaining checks |
| --- | --- | --- |
| 20261213090000 | Adds internal_course_revenue_claim and changes four finance reports. The first qualifying session selects the placement, with the claim ID breaking ties. | Check equal starts, releases, currency separation, cross-window attribution and pagination. |
| 20261213100000 | Replaces takeover_requirements_with_exception with SQL. The helper evaluates the contract interval and current clean personal CV for non-exempt candidates. | Compare null exceptions, linked companies and indirect staff confirmation paths. |
| 20261213103000 | Adds can_manage_company_premium_entitlement and changes five routines covering account targets, deletion, premium writes and catalogue reads. | Verify peer administration, revocation between steps, edition and organization boundaries. |
| 20261213104500 | Changes four notification routines and adds nullable assignment change state to the outbox. | Verify historical null state, deduplication, stale leases and preference changes before delivery. |

Of the 748 static source candidates, 674 RPC positions have one public
routine name match, 21 have overloaded matches, 44 use dynamic names and
nine are other call kinds. Matching names alone cannot determine the
selected overload or establish installed external use.

The immutable release for `d6a3422a` became available after the earlier
release check. The GitHub archive SHA-256 was
`f1f5a4a7e345f265e70346071d188ad57533e13ae972b127c2dc47c10eb02ffb`.
The native updater's offline migration plan used 770 historical sources
reconstructed from raw Git objects at `c83799ef`. Its manifest, archive,
history and plan hashes were verified. All 776 manifest entries matched
the four source manifests. Of six pending migrations, all except
`20261213100000` require operator review. The Linux updater and reviewed
migration test modules passed 59 and 26 cases respectively. Release
activation, retained-data upgrade and rollback remain open.

The updater rejected the same release against a fictional installation
with a different public build identity (`release_public_configuration_mismatch`).
On the local emulated Linux guest a supplemental Compose diagnostic
allowed 45 seconds per probe and six minutes for cold startup. Storage
and the relay reached healthy status. Realtime exited with code 1 before
migration. These temporary timing changes apply only to the diagnostic.
The standard installer replay and retained-data upgrade remain unverified.

### Schema and security boundaries in this fixture

The five installed extensions in the export are btree_gist 1.7, pg_trgm 1.6,
pgcrypto 1.3, plpgsql 1.0 and supabase_vault 0.3.2. No scheduler extension
appears in this snapshot. Host timers need separate inspection.

| Application schema | Ordinary tables | RLS enabled / forced | Policies / covered tables | Views | Ready and valid indexes |
| --- | ---: | ---: | ---: | ---: | ---: |
| public | 52 | 52 / 0 | 120 / 52 | 1 | 194 |
| private | 321 | 321 / 0 | 5 / 5 | 3 | 701 |

The two emulated Auth tables and eight private sequences are outside the
ordinary application table counts. Of the 316 private tables without a
policy, nine have explicit service_role grants. That role has BYPASSRLS
in this fixture. Terra B must check actual access through owners and
definers before inferring isolation. The public installation capability
view and private course submission offboard view set security_invoker.
The private commission report and ready organisation contract views lack
that option. The catalogue also contains 2,035 constraints and 3,232
triggers, including 2,740 internal triggers and three on Auth relations.

All 2,734 routines are owned by postgres and set an empty search path.
All 854 public routines use invoker rights. Of 1,880 private routines,
1,308 use definer rights. The following counts are independent EXECUTE
checks before requiring schema USAGE.

| Role | Public EXECUTE | Private EXECUTE | Private USAGE |
| --- | ---: | ---: | --- |
| anon | 6 | 5 | no |
| authenticated | 791 | 829 | yes |
| service_role | 64 | 71 | yes |

In particular, anon has EXECUTE on four private Academy branding helpers
and installation_capability_projection. Direct schema lookup and invocation
through already bound public wrappers require separate verification.

### Current fixture access and caller cross-check

The raw 772-source catalogue matches the SHA-256 recorded in
`reviewed-routine-cohort.json`. All 14 of its identities had identical
routine and grant records in the 776-source export. For this comparison
only, a copy of that subset was bound to the new catalogue digest.
Running `routine_classification` with `--direct-wrapper-candidates`
and `--unreviewed-owner "Terra B"` yielded 11 SQL_KEEP and three SPLIT
records with 2,720 outside that subset. Reviews tied to other fixtures are counted
separately. The historical files retain their original hashes.

Join the 713 preview entries to the access export by schema, routine,
identity arguments and role. Require both schema USAGE and routine EXECUTE
on the public wrapper and private target for the same role. Three previously
reviewed pairs matched authenticated. Of the 710 pending pairs, 656 matched
authenticated and 54 matched service_role. None matched anon. Keep the
pending pairs assigned to Terra B for review of the target behavior.

The browser and Edge scan omits Python. A separate Python AST scan of
tracked non-test Python files identified ten literal RPC call sites in
two mail processes. Each of the nine distinct names matched one public
invoker routine. Among the three exported roles, only service_role had
both public schema usage and execute on each of these entrypoints.

| Source lines | Public routine names in line order |
| --- | --- |
| `scripts/mail-relay.py` 275, 280, 286, 320, 447, 497 | get_mail_delivery_transport, record_auth_mail_activity, claim_mail_connection_test, complete_mail_connection_test, get_mail_delivery_transport, authorize_academy_notification_email |
| `scripts/notification-mail-worker.py` 555, 564, 584, 616 | refresh_notification_reminders, lease_notification_emails, prepare_notification_email, finish_notification_email |

The active row trigger on `public.notifications` calls
`private.queue_notification_email()` after insert or update of
`created_at`. The mail worker passes the lease ID and token to
`prepare_notification_email`. On an RPC error at that step it skips
sending and leaves the uncertain lease for recovery. A missing browser
call is insufficient evidence to retire either routine.

At `src/features/workbench/finance-api.ts:49–50`, both forecast branches
supply dates and pipeline probability. Only the projected variant supplies
`p_projection`, required by the four-argument overload. The fixture catalogue
definitions confirm the three- and four-argument public
wrappers forward to the corresponding private signatures. PostgREST
dispatch and usage by installed external clients remain separate checks.

### Upstream course changes at 9e8c8a29 (778 sources)

The next two source entries are recorded in
`main-9e8c8a2-migration-additions.tsv`. They follow the 776-source fixture.
No current catalogue or effective permissions are inferred from the older
fixture. Scanning the new upstream revision yields 749 candidates. The two
literal RPC names missing from the older catalogue correspond exactly to
the new public entries below.

- `20261213120000` introduces two invoker routines. The browser at
  `src/features/deletions/api.ts:138` calls `preview_course_deletions(uuid[])`.
  The migration grants authenticated access, requires one to ten distinct
  targets, and preserves positions with nulls for inaccessible or missing
  targets. The accounts Edge worker at `supabase/functions/accounts/index.ts:108`
  calls `_deletion_work_or_finish_course(uuid,uuid)` with the operation and
  permit. The service-only path combines work, apply and completion for a
  pending course with no objects, Auth user or pending uploads. Two indexes
  support plan and permit lookup. A definer trigger on a transition to
  completed deletes matching plans and empties the operation scope.
  Verify stale permits, cross-actor denial, retained receipts and rollback
  against `scripts/permanent-deletion-db-tests.mjs`.
- `20261213121000` adds nullable calculation metadata to
  `private.internal_course_revenue` and replaces the private
  `internal_course_price(uuid)` and `save_internal_course_prices(jsonb)`
  definitions. Prior rows retain their agreed totals. Writes check finance
  permissions and job visibility, lock the job, validate totals, reject a
  stale amount with PT409, upsert the basis and record audit events.
  Reopen both private classifications from the older pricing cohort.
  Check legacy null calculations, rounding, concurrent edits and audit
  rollback before carrying the classifications forward.

### Reproduce the source check

From the repository root, run

```sh
cargo run --locked --manifest-path scripts/revamp/migration-history/Cargo.toml -- check-sources
```

Append `--revision <commit>` to pin another snapshot containing the eight
manifests through `d9d0bed6`. The Rust checker reads the base manifest
and seven additions from the selected commit and checks raw Git blobs in
chronological order. It treats the last six digits as an ordering suffix.
In this history 87 suffixes fall outside normal clock ranges, including
`20261208112761`. Uncommitted edits are outside this check. A successful
receipt establishes source consistency only. The installer ledger, successful
execution and review of data transformations need separate evidence.
