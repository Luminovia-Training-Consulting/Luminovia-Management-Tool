# Reviewed claim cohort: `claim_job`

**Review scope.** One narrow database-backed operation: the marketplace assignment acceptance path from the job page through the public RPC to the current private transaction. This is a migration inventory/replay review, not a proof of production state or an authorization penetration test. The review was performed against source revision `01a7b2f512d329649772b5e13e0a2bd8f2a9e8e6` and the exact replay dump identified below.

## Evidence and identity

The source inventory in `source.json` identifies `src/features/jobs/jobs.tsx:338` as a `browser-rpc` candidate named `claim_job`. `reconciled.json` resolves that name to one case-sensitive public routine identity: `public.claim_job(p_job_id uuid, p_idempotency_key uuid, p_terms_version integer)`, kind `f`, status `unique-name`. The catalogue contains that public SQL invoker wrapper and a same-named private PL/pgSQL security-definer routine, plus the private implementation chain; these are distinct identities, not overloads of the exposed RPC. The public wrapper delegates to `private.claim_job`.

The full argument signature matters. The browser sends the job UUID, a fresh per-attempt idempotency UUID, and the version of the accepted terms. It does not send a lecturer/winner identity. The mutation reads `auth.uid()` on the server. In `src/features/jobs/jobs.tsx:338`, UI preconditions check the local view, then the comment explicitly leaves current actor, eligibility, session checks, and accepted terms to the atomic RPC. A successful response clears the accepted UI state and refreshes job state (nearby mutation success handler).

## Replay catalogue facts

The phase-one replay log reports `applied: 772` against template `portal_test_template_c42f42fb`. The catalogue declares application schemas `public` and `private`, and inventories the named `auth`/`storage` boundary relations. Dump hashes:

| Replay evidence | SHA-256 |
| --- | --- |
| `catalogue.json` | `601d265a3112921f8d72b0ced94f8f8437d395b74411d2677b88aeb8fb4dc7c1` |
| `catalogue-dependencies.json` | `b32ba4608099b4140b84f14b4149f9239c6af504d3d200c0fdcf371cc2feaf34` |
| `catalogue-routine-access.json` | `883561c547e5403daa2c46cd0e45a93e054ac2b598a4bbbc3ea064a0d24ab0d6` |
| `reconciled.json` | `00da7669386969dd81b4e0b30021cd8a7d7641ce31e0856a2c03033d85f37745` |
| `source.json` | `d42f8b20f9b9d587ccc0a0529999fe3c4e3fe5925fd761f3e85ead1b5f8b7eba` |

The available `.repeat.json` files for the three catalogues have exactly the same SHA-256 values as their first captures. This establishes byte-identical repeat catalogue captures. No repeated `reconciled.json` or second 772-migration replay is present in the evidence directory, so repeat replay success is **UNKNOWN**.

Catalogue access rows show `public.claim_job` EXECUTE for `authenticated`, not for `anon` or `service_role`; the public schema has USAGE for all three roles. The private schema has USAGE for `authenticated` and `service_role`, not `anon`; the private claim routines are EXECUTE-enabled for `authenticated` only on `private.claim_job`, while `claim_job_base` and the two historical wrapper identities in the access dump are false. Catalogue flags `security_definer=false` for the public wrapper and true for private transaction routines. The exporter checks effective privileges for each named role, including applicable inherited membership. These replay facts do not prove the deployed grants, actual session identity, or PostgREST routability in a target deployment.

The dependency dump records the public wrapper's dependency on the `public` schema, and PL/pgSQL routines' language/schema dependencies. It does **not** expose the SQL object references embedded in PL/pgSQL bodies. Therefore do not treat that dependency dump as a complete call graph. The bodies in `catalogue.json` are the stronger evidence for this cohort's direct data and helper references.

## Current transaction and effects

The final replay body of `private.claim_job` first checks an active actor/profile, applies marketplace-specific blocked/emergency-source and quote checks for a new idempotency key, then delegates through `private.claim_job_before_personal_compensation(...)`. The final `private.claim_job_base` body is the terminal transaction implementation. Its evidence is the replayed definition, consistent with the migration lineage beginning in `20261129030244_course_preparation_and_company_platform.sql:83`, followed by role-gate rewrites in `20261203185000_administrator_marketplace_claims.sql:5-47`, and qualification-gate rewrite in `20261210180187_make_assignment_qualifications_advisory.sql:73-79`. These later migrations use `pg_get_functiondef` string-anchor rewrites, so the final replay body is authoritative for the result of the chain; individual historical fragments are not sufficient alone.

The terminal body:

- derives actor from `auth.uid()`, checks active profile, and requires `private.marketplace_claim_actor()`; that helper permits lecturer actors, or an internal-edition admin/owner with `jobs.manage` permission (migration `20261203185000_administrator_marketplace_claims.sql:5-10`).
- serializes by actor advisory transaction lock before locking the job row, then checks idempotency, job status/capacity, duplicate assignment, deadline, terms version, future/nonempty sessions, takeover prerequisites, and calendar conflicts.
- snapshots current offer amount/currency/rate/terms/version and optional contract ID into `public.job_claims`, creates `public.assignment_sessions`, updates job status, and inserts `public.claim_events` and a notification.
- upserts the job chat room and membership, and, for a live associated course run with a participant room, calls the participant-chat assignment grant helper and restores membership.
- catches exclusion violations and returns `conflict`; its code comment states that the exception subtransaction rolls back preceding writes.

The SQL function calls and writes above are confirmed by the captured routine bodies. Their full semantic guarantees, trigger behavior, RLS interactions, notification delivery, and the implementation of indirectly called helpers are **UNKNOWN** from this bounded cohort. Relevant base table definitions are in `supabase/migrations/20261115111133_portal_foundation.sql:124-199`; later migrations add and revise constraints and policies, so the initial table definitions are not the complete current schema proof.

## Source and test evidence

- `src/features/jobs/jobs.tsx:338-342` calls the exact public RPC with `p_job_id`, a client-generated idempotency key, and `p_terms_version`; the server remains the authority for identity and final eligibility.
- `src/features/jobs/jobs.test.tsx:953-980` exercises accepting terms and expects the RPC call with the job and terms version. Nearby tests at `:842`, `:907`, and `:949` assert cases where the UI does not call `claim_job`. These are frontend behavior tests with mocked RPCs; they do not prove the database transaction.
- `tests/e2e/commercial.spec.ts:1410-1422` calls `claim_job` as authenticated test users and expects a `confirmed` response, then reads claim snapshots for downstream commercial checks. This is a relevant database-backed flow when that E2E suite is run against its configured test environment; this review did not run it.
- `tests/e2e/assignment-withdrawal.spec.ts:161`, `tests/e2e/portal.spec.ts:275`, `tests/e2e/shared-schedule.spec.ts:137`, and `tests/e2e/job-waitlist.spec.ts:49` are additional supplied caller evidence, not proof all outcomes or races are tested.
- The source candidate inventory is syntactic and specifically warns that it does not prove overload resolution, runtime routing, deployment, permissions, or external consumers. Its match supports a browser caller; it does not prove there are no other callers.

## Migration review disposition

**Boundary disposition: proposed `SQL_KEEP`.** Keep `public.claim_job(p_job_id uuid, p_idempotency_key uuid, p_terms_version integer)` and its private transaction implementation as a transaction-oriented database boundary in a migration plan until a replacement preserves actor context, authorization gates, idempotency, lock order, capacity and time-conflict invariants, commercial snapshot, and all database side effects atomically. This is a bounded migration recommendation, not a claim that the routine is proven optimal or that every private routine in its call chain must remain in SQL.

**Internal helper disposition: `UNKNOWN`.** The final body names indirectly called helpers, but this cohort does not examine their complete definitions, consumers, side effects, or independent migration value. Do not infer `SQL_KEEP`, removal, or duplication classifications for those helper identities. Whether direct table routes or external consumers exist outside the supplied roots, and whether every race/error branch has current automated coverage, also remains **UNKNOWN**. No unused/duplicate classification is made from the routine name or name-only source match.
