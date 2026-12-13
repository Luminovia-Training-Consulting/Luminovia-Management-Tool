# Phase 1 SQL inventory and open classification

## Scope and evidence status

This document records the SQL evidence available in the revamp worktree at
`01a7b2f512d329649772b5e13e0a2bd8f2a9e8e6` (12 December 2026). It is a
discovery summary, not a claim that G1 is accepted. The repository has replay
and exporter evidence described below, but the complete reconciled catalogue,
per-routine classification, effective actor matrix, retained-data upgrade
acceptance, and performance evidence are still open. See [STATUS.md](STATUS.md)
and the requirements in [REVAMP_ROADMAP.md](../../../REVAMP_ROADMAP.md#6-phase-1--complete-inventory-and-sql-analysis).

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

The exporter `scripts/revamp/catalogue.sql` emits deterministic JSON from
PostgreSQL catalogue metadata in a read-only transaction. Its application
scope is `public` and `private`, plus named managed boundary relations in
`auth` and `storage`. It captures relation kinds including tables, partitioned
tables, views, materialized views, foreign tables and sequences; routines and
overloads; types; extensions; owners and ACL source data; RLS/policy and
trigger/constraint/index metadata. `scripts/revamp/catalogue-dependencies.sql`
exports scoped direct `pg_depend` edges, including view definitions and
attached constraints. STATUS reports 12,796 scoped edges for the 770-migration
fixture and stable repeated output. The dependency query explicitly documents
that PostgreSQL does not track all string-body/dynamic SQL references and that
it does not expand indirect calls or incoming references.

`scripts/revamp/catalogue-routine-access.sql` records checks of routine
execution and schema usage for the three Supabase API roles. STATUS reports
8,184 routine checks and six schema usage checks on the same fixture. These
are catalogue-level role checks; PostgREST exposure, caller identity, RLS row
visibility, and behavior under pooled connection reuse are separate questions.

The 772-migration catalogue has 2,732 application routines. The
`reviewed-routine-cohort.json` records a reviewed, exact-catalogue-bound cohort
of ten invoice/access routines, with identical active definitions reported
for the 770- and 772-migration fixtures. Eight are classified SQL_KEEP and two
SPLIT; this cohort is expressly partial. The routine classification validator
(`scripts/revamp/check-routine-classification.mjs`) enforces complete unique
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

`catalogue.sql` captures active triggers and constraints; the dependency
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
