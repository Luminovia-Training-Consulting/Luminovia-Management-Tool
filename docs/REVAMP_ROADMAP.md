# Luminovia — Full-Stack Rust-First Modernization Roadmap

**Status:** In progress. Acceptance is tracked separately for each release and workflow.
**Repository:** https://github.com/Luminovia-Training-Consulting/Luminovia-Management-Tool  
**Audience:** Human maintainers and autonomous coding agents.  
**Language:** English.  
**Primary objective:** Replace all first-party non-browser application and operational implementation with Rust wherever technically feasible, retain native Supabase infrastructure, consolidate database history safely, modernize the browser with selective Rust/WASM, preserve every capability and establish measurable acceptance.

## Release checkpoint, 2026-12-20

The KVM 2 production release is `7dce043`. The client on that host is still React.
The [parallel Nuxt 4 client](../frontend/MIGRATION.md) uses Vue, TypeScript, shared
components and Tailwind. Treat the older browser technology proposals below as
historical wherever they conflict with that choice.

- [x] Verify the production release against 568 files, 35 initial assets, 111 object
  keys and sizes and 85 available document hashes. The recorded database inventory
  is 784 migrations and 18 accounts. This does not establish correct ownership.
- [x] Run the [native runtime check](../deploy/hostinger/finance/check-native-runtime.md).
  72 checks passed. The database retained a previous OOM flag. Subsequent notice
  and push jobs succeeded. Test a coordinated cold start separately.
- [ ] Deploy the new reservation probe alongside its Reader projection and scanner
  preflight. Reproduce the three CBW ZIP uploads in isolation, including an
  interrupted retry, replay, quota and invalid attachment. Verify one receipt and
  one file per item. Profile planning for existing reservations and writes.
- [ ] Verify JSON import and export coverage, automatic expertise creation, error
  codes, safe diagnostics and links to the correct CV and qualification owners.
- [ ] Exercise invitation resends, registration status, booking eligibility and
  24-hour recovery with test accounts. Check expiry, replay and database cleanup.
- [ ] Exercise course and series planning, calendar deep links, job listings,
  order files, confirmed assignments, finance, contracts, template deletion and
  chat filters. Verify that LMS-disabled courses create no automatic chat.
  Keep account deletion disabled. Verify single-language profile editing.
- [ ] Compare admin, management, lecturer and company workflows on desktop and
  mobile in both themes. Complete notifications, help, audit logs, translations,
  deep links and offline support before switching clients. Preserve build IDs.
- [ ] Compare equal workloads on Rust and the prior runtime with representative
  data. Record throughput, error rate, p50/p95 latency, CPU, peak memory and
  query counts separately from builds. Keep display transforms client-side and
  authorization, financial integrity and data validation authoritative on the server.
- [ ] Reconcile duplicates, stale invitations, incomplete accounts, orphaned
  references, policies, indexes, legacy functions, triggers, views and log
  retention against actual use. Require evidence before removing any stored data.
  Record a successful isolated restore and retest CI on the final candidate.

## 0. Read this first — binding execution rules

### 0.1 Mandatory Rust-first policy (owner scope expansion, 2026-12-13)

This policy supersedes earlier narrower language-scope statements in this roadmap and AGENTS.md. All existing safety, review, compatibility and deployment restrictions remain binding.

- Rust is the sole permitted first-party backend application language at final acceptance. No custom Python, Node.js, Deno, JavaScript or TypeScript backend services, functions, workers or business-rule execution paths may remain.
- Rust is also the mandatory default for first-party CLI, development orchestration, build automation, code generation, migration tooling, deployment orchestration, backup, restore, monitoring utilities, maintenance and test harnesses. Existing scripts are migration targets, not permanent exceptions.
- Retain Supabase's upstream PostgreSQL, Auth, Storage, Realtime and required supporting infrastructure without rewriting upstream products. Native SQL, database constraints, RLS, transactional invariants and efficient relational queries remain mandatory. Custom Deno Edge Functions must be replaced, not excused merely because they run inside Supabase.
- Retain HTML/CSS, browser APIs and the minimum React/TypeScript presentation and integration code needed for the existing web/PWA ecosystem. Move authoritative domain rules to Rust; use shared Rust/WASM for suitable browser computation. Do not rewrite React solely to increase Rust line count.
- Node/npm/Vite, browser test drivers, shell bootstrap, Docker, Caddy, systemd, YAML/TOML/JSON and upstream LMS runtimes are not blanket exemptions. Retain only required external tools, declarative configuration or minimal compatibility adapters with explicit evidence. No first-party operational logic in shell, JS or Python when a viable Rust implementation exists.
- Distinguish source ownership, executable runtime, build-time dependencies, generated artifacts and upstream dependencies. A dependency implemented in another language is not automatically a first-party policy violation. Never claim literal 100% Rust across PostgreSQL, browsers or upstream infrastructure.
- Each exception requires an ADR, exact path/process, necessity, evaluated Rust alternatives, security/maintenance cost, owner, review date and removal condition. Convenience, existing implementation or agent familiarity alone is insufficient. Unapproved exceptions block final acceptance.
- All new work must follow this policy immediately; temporary legacy code is permitted only under a tracked migration task with cutover and retirement gates. Do not delete functioning legacy paths before replacement parity is independently proven.



This document is a roadmap, not evidence that any work has been completed. Read `AGENTS.md`, `CONTRIBUTING.md`, `README.md`, `API_REFERENCE.md`, `docs/PRODUCT.md`, `docs/FEATURES.md`, `docs/PRODUCTION-READINESS.md`, relevant deployment guides and owning source before making changes. Existing repository governance and explicit human decisions take precedence. Resolve conflicts explicitly; never silently reinterpret a requirement.

- [ ] Preserve every supported feature, edition, entitlement, API consumer, customer installation and retained-data upgrade path.
- [ ] Do not perform a big-bang rewrite, reset production, modify live infrastructure, expose secrets, send real messages or deploy without explicit authorization.
- [ ] Do not weaken tests, permissions, constraints, branch protection, review requirements or exact-commit acceptance to obtain a green result.
- [ ] Do not confuse historical SQL migrations with active database objects.
- [ ] Do not combine behaviour changes, language migration, destructive schema changes and public API redesign in one slice.
- [ ] Do not claim a test, benchmark, review or deployment occurred without inspectable evidence.
- [ ] No task is complete until its acceptance criteria are independently verified against the integrated revision.
- [ ] Treat existing bugs as separate tracked issues; preserve intended behaviour, not known security vulnerabilities. Any intentional behavioural correction requires an explicit decision and regression test.
- [ ] Never run two authoritative writers for the same operation. Never shadow real mutations or duplicate external side effects.

No architecture can guarantee zero defects. The programme aims to minimize defects through small reversible changes, independent verification and measurable invariants.

## 1. Known starting point and discovery obligations

A prior inspection of `main` on 2026-12-11 found React/TypeScript/Vite, Supabase PostgreSQL/Auth/Storage/Realtime, Deno Edge Functions, Node.js/Python operational tooling, Caddy and Docker Compose. The inspected tree contained 763 SQL migration files, 95 TypeScript files under `supabase/functions` (including tests), 1,443 TS/TSX files overall and 815 test-related filenames. These are historical file counts, not current measurements or active object counts. Recount at the pinned execution SHA.

Examples previously inspected:

- `supabase/migrations/20261210180110_exact_daily_platform_amount.sql`: financial calculation, teaching-day counting and transactional pricing changes in PL/pgSQL.
- `supabase/migrations/20261210221003_company_monthly_spending_window.sql`: scoped monthly SQL aggregation and authorization.
- `supabase/functions/portal-api/handler.ts`: HTTP validation, token hashing and forwarding to database operations.
- `deploy/hostinger/selfhost/runtime/worker-dispatch.mjs`: Edge worker dispatch and retry handling.
- `deploy/hostinger/`, `deploy/academy/`, `scorm-runtime/`, `deploy/lms-content/h5p/`: inspect runtime, packaging and isolation responsibilities individually.
- `./portal check`, `./portal test`, `.github/workflows/ci.yml`: existing verification entry points; inspect current semantics before invoking.

Do not infer production readiness from historical security reports. Pin the exact source SHA and separately establish deployed version only through authorized evidence.

## 2. Target technology stack and ownership

| Layer | Target | Policy |
|---|---|---|
| Browser | Existing React, TypeScript, Vite, PWA, UI and i18n | Retain; no unrelated redesign |
| Application | Rust edition 2024, pinned supported stable toolchain | One primary custom server runtime |
| HTTP | Axum, Tokio, Tower/tower-http | Bounded requests, cancellation, middleware |
| Data access | SQLx, PostgreSQL | Typed queries where supported; parameterized SQL |
| Serialization | Serde, serde_json | Explicit DTOs and wire compatibility |
| Validation | Garde or reviewed equivalent | Runtime validation at trust boundaries |
| Money | rust_decimal or validated integer minor units | Explicit currency and rounding policy |
| Time | Chrono/chrono-tz or reviewed equivalent | IANA zones, civil dates, DST tests |
| Contracts | Utoipa/OpenAPI, generated TypeScript client | Reproducible generation and compatibility checks |
| Integrations | Reqwest, reviewed SMTP/provider adapters | Timeouts, retry budgets, redaction |
| Jobs | Rust workers, PostgreSQL durable queue/outbox | No new broker without ADR |
| Identity | Supabase Auth | Retain; do not rebuild authentication |
| Storage/realtime | Supabase Storage/Realtime | Retain and preserve security semantics |
| Malware scanning | ClamAV where configured | Preserve quarantine and scanning guarantees |
| Observability | Tracing, metrics; OpenTelemetry where justified | No confidential payload logging |
| Deployment | Caddy, Docker Compose, Rust orchestration CLI | Retain supported installation variants; replace custom legacy scripts |
| Verification | Cargo, rustfmt, Clippy, nextest, llvm-cov, proptest, fuzzing, audit/deny, Rust browser/system harnesses | Preserve SQL/browser coverage; retain existing suites until verified replacement; narrowly approve indispensable external drivers |

Dependencies are proposed, not pre-approved versions. Review maintenance, licenses, MSRV, feature flags, vulnerabilities and deployment compatibility. Commit lockfiles; use reproducible builds. Avoid Redis, Kubernetes and microservices unless a documented need warrants them.

### 2.1 Architecture

```mermaid
flowchart TD
  UI[React TypeScript PWA] --> GW[Caddy and stable API adapters]
  GW --> API[Rust Axum API]
  GW --> LEG[Legacy routes during transition]
  API --> APP[Application use cases]
  APP --> DOM[Pure Rust domain]
  APP --> REPO[SQLx persistence]
  APP --> OUT[Transactional outbox]
  WORK[Rust workers] --> APP
  WORK --> OUT
  REPO --> PG[PostgreSQL RLS constraints transactions]
  OUT --> PG
  API --> SUP[Supabase Auth Storage Realtime]
  LEG --> PG
```

Prefer a modular monolith with separately executable API and worker processes sharing domain code. Suggested workspace: `backend/Cargo.toml`, `backend/crates/{domain,application,persistence,api,workers,integrations,security}`, `backend/tests/`. Start with the smallest useful crate set; split only for real dependency boundaries. Domain code must not depend on Axum or SQLx. Application services own orchestration; persistence owns queries; adapters own transport. Avoid framework leakage and cyclic dependencies.

### 2.2 Responsibility boundary

**PostgreSQL retains:** relational storage, joins, filters, aggregates, indexes, RLS, roles/grants, foreign keys, uniqueness, check/exclusion constraints, locks, isolation, atomic invariants, efficient set operations, durable queue state, reference data and justified transactional RPCs.

**Rust owns:** pure business calculations, policy decisions suitable for application code, state-machine orchestration, HTTP contracts, external integrations, application workers, scheduling logic, document processing, application validation and error mapping.

**Shared boundary:** database-enforced invariants are not redundant business implementations. Rust may validate early while PostgreSQL independently rejects invalid writes. Move mixed SQL functions only after identifying locks, triggers, transaction scope, privileges, callers and side effects. Keep efficient SQL aggregation in SQL. Never replace a set query with N+1 application queries. Never trust a client-supplied price, tenant ID or role.

**Runtime scope:** retire first-party Deno/Node/Python application services after verified replacement. First-party development, test, backup/recovery and operational tooling must also migrate to Rust under Phase R. Only necessary external tools, minimal browser/build adapters, declarative configuration and approved upstream dependencies may remain under section 0.1. Browser SCORM/H5P JavaScript is not a Rust server migration target. Audit server-side SCORM/H5P components separately; preserve sandboxing, origins, package compatibility and licensing.

## 3. Agent operating model

Requested hierarchy: one GPT-6.2 Sol chief manager, two GPT-6.1 Terra leads, up to twenty GPT-6 Luna workers (ten per lead). Requested identifiers: `gpt-6.2-sol`, `gpt-6.1-terra`, `gpt-6-luna`. Verify actual model availability, nested delegation, concurrency, reasoning settings and worktree support in the installed environment. A roadmap cannot itself spawn agents or enforce model routing. Do not silently substitute models or claim unsupported concurrency. If unavailable, report the limitation and use a human-approved reduced-concurrency execution plan.

### 3.1 Roles

| Role | Authority | Responsibilities |
|---|---|---|
| Sol | Global architecture and integration | Own DAG, shared contracts, task registry, risk register, conflict resolution, final integrated review; no bypass of human approval |
| Terra A | Application workstream | Plan Rust foundation, API, domain, workers, integrations; review worker diffs and tests |
| Terra B | Data/security/QA workstream | Plan SQL audit, persistence, authorization, baseline, test harness, CI and recovery; independently review security-sensitive changes |
| Luna 01–10 | Team A | Scoped implementation and tests |
| Luna 11–20 | Team B | Scoped analysis, implementation and independent tests |

Luna workers may not spawn agents. Terra leads may delegate only within approved concurrency. Sol owns shared file reservations and integration order. For sensitive changes, cross-review by the other Terra lead is mandatory. The author cannot be the sole reviewer. Human repository approval requirements remain binding.

### 3.2 Task protocol and isolation

Each task must have a unique ID, parent phase, dependency IDs, pinned base SHA, branch/worktree, permitted paths, reserved database objects, API contracts, scope exclusions, acceptance criteria, test commands, rollback plan, assigned agent/model, risk class and evidence links. Use one isolated Git worktree per writing worker. Read-only agents may share immutable source. Do not share mutable test databases, service ports, volumes or credentials. Never stop another worker's services.

Reserve shared files (`Cargo.toml`, lockfiles, generated API schemas, CI, deployment manifests, migration registries) centrally. Allocate unique migration IDs through the coordinator; serialize conflicting database changes. Integrate in dependency order, rebase or merge according to repository policy, and rerun tests on the combined SHA. No force-push to protected branches.

Task states: `planned -> ready -> assigned -> implementing -> worker_verified -> independent_review -> integration_ready -> integrated -> accepted`. Alternate states: `blocked`, `changes_requested`, `failed`, `rolled_back`. Only the coordinator advances integrated acceptance after evidence. Limit correction loops (proposed default three attempts); escalate repeated failures instead of looping indefinitely.

Use a persistent machine-readable registry, e.g. `docs/architecture/revamp/tasks.json`, with a human-readable summary. The coordinator is the sole writer to the registry; workers submit result records. Record actual model and execution IDs where available. Resume from evidence after interruption; do not repeat accepted tasks unnecessarily.

### 3.3 Resource scheduling

Twenty workers are a ceiling, not a requirement. Run independent read-only analysis in parallel; serialize shared schema/security changes. Start with a conservative configurable limit of two full integration environments and one full browser suite per host, then tune using observed CPU/RAM/disk/ports. Limit concurrent Cargo builds and Docker pulls. Use isolated build directories or safe cache locking. Record token/usage budgets and stop on quota exhaustion; never invent completion. Do not manufacture work to keep agents busy.

## 4. Phase gates and dependency graph

```mermaid
flowchart TD
  P0[0 Reference and governance] --> P1[1 Inventory and classification]
  P1 --> P2[2 Behavioural contracts and tests]
  P1 --> P3[3 Rust foundation]
  P2 --> P4[4 Security and compatibility seam]
  P3 --> P4
  P4 --> P5[5 First read-only vertical slice]
  P5 --> P6[6 Incremental domain and API migration]
  P5 --> P7[7 Workers and integrations]
  P6 --> P8[8 Complex transactional workflows]
  P7 --> P8
  P8 --> P9[9 Legacy retirement]
  P1 --> B[Baseline candidate and equivalence harness]
  B --> P10[10 Final SQL consolidation]
  P9 --> P10
  P10 --> P11[11 Release acceptance and handover]
```

Baseline design and testing can run in parallel with Rust development; activation and removal of historical files are separate decisions. Each phase has an explicit gate. A phase may be split into many PRs; no arbitrary deadline overrides correctness.

## 5. Phase 0 — Reference, governance and baseline measurements

- [ ] P0-01: Record `git status --short --branch`, `git remote -v`, `git worktree list`, exact SHA and tool versions. Preserve unrelated work.
- [ ] P0-02: Run existing `./portal check` and `./portal test` in isolated authorized environments. Inspect command implementation, resource needs and cleanup first. Record per-suite results, failures, logs and exact SHA.
- [ ] P0-03: Inventory existing release gates, supported customer editions, installation versions, upgrade tooling, backups, restore and operational ownership.
- [ ] P0-04: Establish fictional representative datasets for CMS, LMS, Academy, finance, private documents and multiple tenants. Never copy production PII into ordinary test fixtures.
- [ ] P0-05: Measure representative latency p50/p95/p99, throughput, CPU, RSS, database query count/latency, startup and installation times. Record host, dataset, concurrency, warmup and sample count.
- [ ] P0-06: Establish risk register, decision log, task registry and evidence storage. Document known failures separately; critical unresolved failures block affected cutovers.

**Gate G0:** reproducible reference revision, executed baseline tests or explicit blockers, approved scope, no production changes.

## 6. Phase 1 — Complete inventory and SQL analysis

### 6.1 Parallel discovery packages

| Worker | Read-only discovery assignment |
|---|---|
| Luna 01 | Deno routes and shared utilities |
| Luna 02 | HTTP aliases, OpenAPI and external clients |
| Luna 03 | Frontend direct RPC/REST dependencies and API adapters |
| Luna 04 | Course, job, lecturer and assignment lifecycle |
| Luna 05 | Finance, commission, contract and invoice rules |
| Luna 06 | LMS, Academy, editions and entitlements |
| Luna 07 | Calendar, collaboration, chat and notifications |
| Luna 08 | Files, PDF, SCORM/H5P and external integrations |
| Luna 09 | Application workers, timers, retry and delivery semantics |
| Luna 10 | Domain dependency map and shared types |
| Luna 11 | Migration chronology, checksums and runner semantics |
| Luna 12 | Current schema, tables, types, sequences and reference data |
| Luna 13 | Functions, overloads, RPCs and dependency graph |
| Luna 14 | RLS, grants, roles, SECURITY DEFINER and search_path |
| Luna 15 | Triggers, constraints, locking and transactional invariants |
| Luna 16 | Indexes, query plans and reporting aggregation |
| Luna 17 | Authentication, MFA, tenant isolation and token handling |
| Luna 18 | Test inventory, coverage and missing characterization tests |
| Luna 19 | Docker, Caddy, deployment, backup and recovery |
| Luna 20 | Customer installation variants, migration compatibility and performance harness |

Terra leads reconcile overlaps and Sol resolves conflicting findings. These are discovery assignments, not permission to change source.

### 6.2 Database reconstruction

Replay the full migration history using the actual supported installer in an isolated pinned PostgreSQL/Supabase environment. Record extensions, image digests, database versions, migration ledger and checksums. Inspect the resulting catalogue, not just grep output. Use `pg_catalog`, `information_schema`, `pg_get_functiondef`, `pg_get_triggerdef`, `pg_get_viewdef`, `pg_policies`, `pg_depend`, `pg_constraint`, `pg_indexes`, role/ACL information and extension ownership. Inspect scheduler extensions and external timers if present. Never run expensive catalogue or query-plan experiments on production without approval.

Produce deterministic machine-readable inventories plus summaries. For every historical migration record path, version, checksum, purpose, objects created/altered/dropped, dependencies, data transformations, required reference data, security effects and whether superseded. Group related migrations by feature and distinguish data migrations from schema migrations. Dynamic SQL and function-definition patching require manual review; static parsing alone is insufficient.

For every active function record schema, name, full identity argument signature, return type, owner, ACL, security mode, volatility, search_path, callers, dependent objects, transaction/locking behaviour, data effects, tests and classification. For tables/views record RLS state, policies, grants, triggers, indexes and ownership. Track public RPC and external consumers even if absent from frontend search.

### 6.3 Classification rules

| Class | Meaning | Required action |
|---|---|---|
| SQL_KEEP | Native relational, aggregation, integrity, authorization or atomic functionality | Retain and test |
| RUST_MOVE | Pure or application-oriented business logic | Characterize and migrate |
| SPLIT | Mixed orchestration and database invariants | Design safe transaction seam |
| RETIRE_CANDIDATE | Apparently obsolete | Prove absence of consumers/dependencies; separate removal PR |
| UNKNOWN | Insufficient evidence | Block affected migration until resolved |

Do not remove indexes solely because usage statistics are zero; stats reset and rare critical workloads exist. Do not remove functions solely because source grep finds no callers. Account for dynamic SQL, triggers, external APIs, scheduled jobs and supported historical versions. Inspect effective privileges, not only declared policy text.

**Gate G1:** complete reconciled inventory, responsibility matrix, dependency DAG, security boundary map and classification with evidence. Unknowns tracked and assigned; no affected migration proceeds while critical unknowns remain.

## 7. Phase 2 — Behavioural contracts and differential harness

For each operation capture input schema, output schema, HTTP status, stable error codes, authorization rules, visibility, ordering, pagination, timezone, currency/rounding, idempotency, transaction boundaries, resulting database state, audit events and external side effects. Include German/English UI behaviour and edition differences where applicable.

- [ ] P2-01: Build language-neutral contract fixtures and runners for legacy and Rust implementations.
- [ ] P2-02: Establish authorization matrix: actor role × tenant/resource × operation × state × entitlement; include anonymous, suspended, revoked membership, delegated role, admin without private access, and privileged MFA cases.
- [ ] P2-03: Add financial property tests: exact amounts, currency separation, rounding, daily margin, rate units, cancellations, immutable accepted terms, ledger reconciliation and invalid inputs.
- [ ] P2-04: Add concurrency tests: competing claims, amendments, duplicate requests, stale versions, membership revocation, retries and rollback.
- [ ] P2-05: Add time tests: DST gaps/folds, cross-midnight sessions, leap days, timezone changes, local reporting windows and boundary timestamps.
- [ ] P2-06: Add file/security tests: exact version access, quarantine, malformed packages, limits, private downloads and authorization changes.
- [ ] P2-07: Normalize only explicitly non-semantic differences (generated IDs, timestamps using controlled clocks, unordered sets where order is not contractual). Do not normalize away money, errors, access decisions or missing side effects.

Differential tests must run against separate equivalent databases for mutations. Compare resulting state and outbox/audit effects. Read-only shadowing requires authorization and privacy review; no duplicate real email, payment, invoice or webhook delivery. Known legacy bugs require separate expected-behaviour decisions.

**Gate G2:** representative fixtures and independent test oracle exist for first migration slices; critical invariants mapped to tests. Coverage gaps explicitly block relevant cutovers.

## 8. Phase 3 — Rust foundation

- [ ] P3-01: Create minimal Cargo workspace, pinned toolchain, lockfile, formatting/lint configuration, dependency policy and reproducible local commands.
- [ ] P3-02: Implement validated configuration, secrets redaction, structured errors, request IDs, health/readiness, graceful shutdown, bounded body sizes, timeouts and cancellation.
- [ ] P3-03: Implement SQLx pooling and transaction abstractions; verify offline query metadata generation against migrated schema; parameterize queries; no unrestricted default database identity.
- [ ] P3-04: Define typed identifiers, currency, money, percentages, time intervals, workflow enums and explicit conversion boundaries. Reject invalid states and overflow. No authoritative binary floating-point money.
- [ ] P3-05: Implement OpenAPI generation and deterministic TypeScript client generation; preserve existing wire formats, including exact decimal representation and error semantics.
- [ ] P3-06: Add non-root multi-stage container build, health checks, resource limits and local integration with Caddy/Compose. Preserve existing routes.
- [ ] P3-07: Extend CI with fmt, Clippy, locked builds, tests, coverage, dependency audits, license policy, SQLx metadata and generated client checks. Preserve existing gates.

First-party crates should use `#![forbid(unsafe_code)]` unless an explicitly reviewed exception exists. Avoid unchecked conversions, panics on external input and unbounded allocation. Review third-party unsafe dependencies through normal supply-chain controls. Do not introduce placeholder production endpoints or pretend a stub is a migrated feature.

**Gate G3:** reproducible build, functioning isolated API, actual integration tests, container acceptance and reviewed architecture. No customer-facing cutover yet.

## 9. Phase 4 — Identity, authorization and API compatibility

- [ ] P4-01: Map Supabase token algorithms, issuer/audience, expiry, key rotation, session semantics, MFA and revocation behaviour for supported installations. Verify tokens using reviewed libraries; reject unsupported algorithms and invalid claims.
- [ ] P4-02: Design least-privilege database access. Either use existing caller-scoped RPC/REST semantics or explicitly verified transaction-local role/identity propagation for SQLx. Do not assume arbitrary JWT claims automatically activate RLS.
- [ ] P4-03: Test pool isolation under concurrent tenants, failed transactions, cancellation and connection reuse. Verify owner/BYPASSRLS behaviour and SECURITY DEFINER paths. Privileged operations use separate narrowly scoped identities and explicit authorization.
- [ ] P4-04: Preserve live membership, account suspension, entitlement and MFA checks; do not rely solely on stale JWT role claims.
- [ ] P4-05: Introduce stable routing and frontend API adapters. Direct Supabase RPC consumers need explicit compatibility or migration; Caddy alone does not replace them.
- [ ] P4-06: Define per-operation cutover flags, default legacy routing, observability and rollback. Ensure flags cannot bypass authorization or allow two writers.
- [ ] P4-07: Independently test cross-tenant access, IDOR, CSRF/CORS where applicable, rate limits, private caching, token logging, error leakage and external API credentials.

**Gate G4:** independently reviewed security model, real PostgreSQL/Supabase integration tests, compatibility seam and proven rollback. No privileged endpoint migration without this gate.

## 10. Phase 5 — First vertical slice

Choose one authenticated low-risk read-only operation with bounded dependencies and existing tests. A calendar or reporting read endpoint may be suitable after audit; do not assume any specific endpoint is safe. Implement Rust transport and application service while retaining native SQL aggregation and authorization. Compare response, ordering, pagination, errors and tenant visibility against legacy. Benchmark and route only in isolated/staging environment first. Run full relevant browser and API acceptance. Demonstrate route rollback. Document lessons and update migration template.

**Gate G5:** one real feature works end-to-end through Rust with equivalent behaviour, independent review, measured performance and reversible routing. Sol approves subsequent parallel migration waves only after this gate.

## 11. Phase 6 — Incremental domain and API migration

Each row is a work package family, not a single PR. Derive operation-level tasks from the inventory. Keep SQL-native aggregation and transactional constraints.

| ID | Scope | Required invariants / acceptance |
|---|---|---|
| P6-01 | Shared validation, IDs, money, dates | Exact wire compatibility, invalid input rejection, overflow and DST tests |
| P6-02 | Pure compensation and pricing calculations | Legacy differential fixtures, rate units, fixed daily/percentage modes, rounding, currency, immutable accepted terms |
| P6-03 | Dashboard and reporting orchestration | Scoped visibility, stable pagination, correct reporting windows, SQL aggregation retained |
| P6-04 | Calendar feeds, availability, exports | Timezones, recurrence, privacy, read-only sharing, ICS compatibility |
| P6-05 | Course catalogue, templates and taxonomy | Edition rules, localization, publication and existing references |
| P6-06 | Lecturer profiles, qualifications and evidence | Delegated permissions, privacy, suspension and verification |
| P6-07 | Knowledge, forum, collaboration and search | Membership scope, safe content, search filtering and realtime compatibility |
| P6-08 | LMS learning activities and curriculum | Published version pinning, enrolment, progress, assessment and accessibility |
| P6-09 | Academy administration and branding | Tenant/edition isolation, customer-neutral configuration, installation compatibility |
| P6-10 | API facade and external client compatibility | Stable status/error contracts, token scopes, rate limits and generated clients |

Pure calculations can be moved before financial writes, but their results must not become authoritative until transaction integration is verified. For the existing daily platform margin example, test teaching-day union semantics, local timezone, midnight boundary, rate units, exact rounding and total reconciliation. Do not translate only the two arithmetic expressions and omit surrounding invariants.

**Gate G6:** all assigned domain/API slices have accepted contracts and no duplicate authoritative implementation after retirement eligibility.

## 12. Phase 7 — Workers, integrations and documents

- [ ] P7-01: Inventory every existing timer, queue, lease, retry, webhook, delivery worker and scheduler. Record trigger, owner, credentials, payload, side effects, deduplication and recovery.
- [ ] P7-02: Implement durable PostgreSQL-backed job/outbox schema using additive migrations. Define versioned payloads, unique idempotency keys, due time, attempts, lease owner/expiry, state, failure reason and retention.
- [ ] P7-03: Claim jobs atomically using reviewed locking (e.g. `FOR UPDATE SKIP LOCKED` where appropriate). Do not hold database transactions across external network calls. Use lease fencing and bounded retry with jitter; recover expired leases.
- [ ] P7-04: Assume at-least-once delivery. Design external idempotency or reconciliation; do not promise exactly-once effects. Test crashes before/after side effect and before/after acknowledgement.
- [ ] P7-05: Migrate notification email/push, webhooks, calendar integrations and external APIs individually. Use fake SMTP/provider endpoints; no real delivery during acceptance.
- [ ] P7-06: Migrate document generation with content/visual equivalence, fonts/licences, localization, pagination, accessibility where applicable and deterministic test fixtures.
- [ ] P7-07: Migrate file processing and private download gateway only after security review. Preserve streaming, bounded decompression, archive limits, quarantine, ClamAV policy, exact-version authorization, deletion leases and storage ACLs.
- [ ] P7-08: Audit SCORM/H5P/LTI server components; preserve browser runtime and protocol semantics. Test launch isolation, origin policy, package validation, grade exchange and edition entitlements.
- [ ] P7-09: Switch each worker with a drain/lease handover protocol. Never run legacy and Rust workers on the same side-effect queue without a proven coordination mechanism. Rollback must preserve pending jobs and payload compatibility.

**Gate G7:** worker crash/retry/idempotency tests, no lost or duplicated effects in controlled tests, operational metrics, safe handover and documented recovery.

## 13. Phase 8 — High-risk transactional workflows

| ID | Workflow | Critical requirements |
|---|---|---|
| P8-01 | Course offers and whole-block claims | Atomic claim, all sessions, concurrency, idempotency, current eligibility |
| P8-02 | Assignment changes, handover, withdrawal | Consent, immutable terms, state transitions, audit and cancellation compensation |
| P8-03 | Pricing and financial mutations | Exact decimal arithmetic, ledger reconciliation, rate rules, confidential shares, transaction locking |
| P8-04 | Contracts, invoices and recorded payments | Document/version integrity, no duplicates, authorized actions, currency and audit |
| P8-05 | LMS publication, exams and completion | Version pinning, grading, progress, entitlements, transaction integrity |
| P8-06 | Accounts, invitations, recovery and deletion | Current authorization, MFA, least privilege, retention, storage cleanup and durable deletion jobs |
| P8-07 | Customer provisioning/offboarding | Edition, licensing, data ownership, recovery and explicitly authorized destructive operations |

For each workflow, document transaction isolation and lock ordering. Preserve database-side invariant enforcement. If moving a calculation to Rust, read required state and write results inside an appropriate transaction with locking or optimistic version checks; avoid stale read/write races. Retry serialization failures only when safe and bounded. Verify all alternate API paths enforce the same invariants. Test rollback after every meaningful failure point. Do not migrate two coupled writers independently without a compatibility design.

**Gate G8:** cross-team independent review, full authorization/concurrency/retained-data tests and explicit approval for each high-risk cutover. No unresolved critical or high-severity security findings.

## 14. SQL baseline programme — design early, activate late

### 14.1 Candidate construction (parallel after G1)

- [ ] B-01: Freeze a candidate cut-point SHA and migration ledger. Preserve historical files and checksums.
- [ ] B-02: Reconstruct reference database through actual historical installer. Generate normalized schema/catalogue and required reference-data manifests.
- [ ] B-03: Produce a candidate baseline using reviewed dump/export and explicit initialization scripts. Include functions, triggers, views, RLS, ACLs, ownership, extensions, types, sequences, default privileges and required reference data. Do not blindly dump managed Auth/Storage internals or secrets; respect upstream bootstrap ownership.
- [ ] B-04: Separate mandatory reference data from fictional seeds and customer-specific data. Identify historical data transformations that remain required for upgrades.
- [ ] B-05: Define new-install path and legacy-upgrade path. Existing installations must not replay baseline over populated databases. Baseline ledger/checksum mapping must be explicit, verified and compatible with the actual runner.
- [ ] B-06: Compare historical fresh install vs baseline fresh install: normalized catalogue, effective ACL/RLS, reference data, functions, API behaviour and tests. Ignore only documented non-semantic differences.
- [ ] B-07: Rehearse upgrades from every supported release class with retained fictional representative data. Verify row counts, business invariants, file references, ledger totals and migration metadata. Test interrupted upgrade and restart.
- [ ] B-08: Verify backup/restore and deployment tooling against both paths. Measure installation speed; record evidence.

### 14.2 Final activation (after G8/G9)

Refresh candidate to final approved schema cut-point. Re-run equivalence after legacy SQL cleanup. Archive historical migrations only if the supported installer can still locate and validate them and all supported upgrades remain possible. Prefer keeping immutable history in a clearly separated archival path or release artifact with checksums; do not rewrite applied migration IDs. If compatibility cannot be proven, retain historical files and ship a separate verified fresh-install baseline instead.

Do not use a destructive reset or mark migrations applied merely to make the ledger look clean. Baseline adoption must be an independently reviewed release with rollback/recovery strategy. Schema changes use expand–migrate–contract: additive compatible change, verified backfill, switch readers/writers, observe, then remove old structures in a separate release. Large backfills require batching, lock/timeout planning, progress checkpoints and retry safety.

**Gate GB:** equivalent new installations, supported retained-data upgrades, recovery rehearsal, explicit migration ledger semantics and approved archival strategy. No data loss or unauthorized access in tests.

## 15. Phase 9 — Legacy retirement

- [ ] P9-01: Verify every route, RPC, worker, scheduler and external consumer against migration matrix. Unknown consumers block removal.
- [ ] P9-02: Observe accepted Rust routes for an approved interval with error/latency/security metrics. Keep rollback-compatible schema during observation.
- [ ] P9-03: Disable old writers and timers; drain queues; verify no remaining traffic or pending work. Remove legacy code only after approval.
- [ ] P9-04: Remove obsolete SQL functions via new reviewed migrations, respecting dependencies and grants. Keep database-native functions and constraints.
- [ ] P9-05: Remove first-party legacy runtime containers/dependencies only when no supported workflow requires them. Preserve required upstream services and only operational tooling exceptions approved under section 0.1.
- [ ] P9-06: Update installers, Compose, Caddy, backup/restore, health checks, documentation and API clients. Test all supported editions.

**Gate G9:** no legacy first-party backend runtime or duplicate authoritative rule; all supported features and operational paths verified. Remaining non-backend exceptions require approval under section 0.1.

## 16. Phase 10 — Final SQL consolidation

Execute the final baseline activation only after GB and G9. Keep archival history accessible for supported upgrades. Validate fresh installation, historical upgrade, backup restore, migration ledger and rollback/recovery on exact candidate revision. Publish current schema and active-function summary for maintainers and agents. Ensure future migrations are small, purpose-specific, immutable once released, reviewed for dependencies and accompanied by tests. Never add a corrective migration without understanding the active definition and existing consumers.

**Gate G10:** verified baseline and supported upgrade paths, or explicit decision to retain history if equivalence is not proven. File count reduction is not a correctness metric.

## 17. Phase 11 — Release acceptance and handover

- [ ] Full existing frontend, SQL, API, system, browser and native acceptance suites on exact integrated SHA.
- [ ] Full Rust checks, contract/differential tests, property tests, concurrency and authorization matrix.
- [ ] Fresh CMS and Academy installations and retained-data upgrades across supported versions.
- [ ] Backup/restore, rollback, worker recovery, monitoring and alerting rehearsals.
- [ ] Performance comparison against reference under equivalent workloads; investigate regressions.
- [ ] Independent security review and closure of release-blocking findings.
- [ ] Document operational runbooks, configuration, migration ledger, support boundaries and remaining limitations.
- [ ] Obtain explicit human release/deployment approval; preserve existing exact-SHA release gates.

**Gate G11:** release candidate evidence complete. Local tests do not establish production readiness, external delivery, physical-device behaviour or independent offsite recovery unless actually verified. Record those as separate acceptance obligations.

## 18. Mandatory per-slice execution protocol

1. Read owning source and tests; pin base SHA and reserve paths/objects.
2. Record current contract, dependencies, invariants, risk and rollback.
3. Add characterization tests before implementation; independently review expected results.
4. Implement the smallest complete Rust slice; preserve legacy routing.
5. Run formatting, compilation, lint, unit, property, integration and differential tests as applicable.
6. Compare outputs, errors, authorization, database state, audit and side effects; investigate every unexplained mismatch.
7. Obtain independent Terra review; cross-team review for high-risk changes.
8. Integrate in dependency order; rerun tests on combined SHA.
9. Switch controlled routing in isolated/staging environment; verify rollback and monitoring.
10. Request approved cutover; retain rollback-compatible data and schema.
11. Retire old implementation in separate reviewed change after observation.
12. Update registry, API docs, inventory and evidence links.

### 18.1 Task specification template

```yaml
id: P6-XX-001
phase: P6
status: planned
risk: high|medium|low
base_sha: REQUIRED
depends_on: []
owner: REQUIRED
model_requested: REQUIRED
model_actual: UNVERIFIED
branch: REQUIRED
worktree: REQUIRED
allowed_paths: []
reserved_db_objects: []
contract_refs: []
objective: REQUIRED
out_of_scope: []
invariants: []
acceptance_criteria: []
test_commands: []
rollback: REQUIRED
reviewers: []
evidence: []
blockers: []
```

### 18.2 Worker result template

Record task ID, actual agent/model, base and result SHA, changed files, implementation summary, preserved contracts, intentional deviations (approval reference), commands actually run, exit codes, test counts/failures, logs/artifacts, security and performance evidence, migration impact, rollback steps and unresolved blockers. Never report a planned test as passed.

### 18.3 Independent review template

Review original behaviour and diff independently. Record findings by severity with file/line evidence, reproduction and required fix. Check scope, correctness, permissions, data integrity, concurrency, failure paths, dependencies, test quality, deployment compatibility and rollback. Verdict: `changes_requested`, `blocked` or `accepted_for_integration`. Integration acceptance is separate and requires exact combined SHA evidence.

## 19. Quality gates and measurement policy

Suggested commands, adapt to actual workspace and supported tooling; record exact commands used:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo build --workspace --locked
cargo nextest run --workspace --locked
cargo test --workspace --doc --locked
cargo llvm-cov nextest --workspace --locked --lcov --output-path coverage-rust.lcov
cargo audit
cargo deny check
cargo sqlx prepare --check --workspace
./portal check
./portal test
```

Install/pin compatible tools and confirm CLI flags. Test supported feature combinations rather than blindly enabling incompatible features. SQLx metadata checks must use the intended migrated schema. Add deterministic OpenAPI/client drift checks and existing secret/container/security scans. Do not weaken branch protection or CI scope.

| Metric | Proposed acceptance |
|---|---|
| First-party unsafe Rust | Zero by default; reviewed exceptions only |
| Compiler/Clippy warnings | Zero in supported configurations |
| Rust coverage | Proposed >=90% line coverage; critical invariants and branches explicitly tested; justified exclusions reviewed |
| Contract differences | Zero unexplained differences |
| Financial discrepancies | Zero unexplained discrepancies in verified fixtures |
| Authorization violations | Zero in tested matrix; unresolved security findings block release |
| Retained data | All required data and references preserved in supported upgrade rehearsals |
| Dependency findings | No unresolved release-blocking vulnerabilities or license violations |
| Performance | No unexplained material regression; thresholds agreed from measured baseline |
| Recovery | Verified rollback/restore for supported scenarios; measured RPO/RTO where applicable |

Coverage is not proof of correctness. Fuzz parsers and trust boundaries with bounded resources; test property invariants rather than only examples. Use mutation testing selectively for critical pure logic if practical. Benchmark same hardware, data, concurrency, warmup and workload; report distributions and uncertainty. Do not claim Rust is faster without evidence.

## 20. Security and operational threat checklist

Review tenant isolation, RLS bypass, SECURITY DEFINER/search_path, stale membership, JWT algorithm/key rotation, MFA, IDOR, CSRF/CORS, SSRF, injection, path traversal, archive bombs, untrusted document content, storage signed URLs, exact-version access, rate limiting, resource exhaustion, secret logging, cache leakage, webhook authenticity/replay, worker duplicate effects, financial tampering, supply-chain risks and recovery access. Use least privilege, bounded inputs, parameterized SQL, explicit trust boundaries and redacted telemetry. Never put secrets, private messages, customer files or personal data in agent logs or fixtures.

## 21. Required documentation and evidence

Maintain under `docs/architecture/revamp/` (adapt paths to repository conventions):

| Artifact | Required content |
|---|---|
| `STATUS.md` | Phase gates, accepted tasks, blockers, next ready work |
| `tasks.json` | Machine-readable task registry |
| `TARGET_ARCHITECTURE.md` | Components, boundaries, runtime and deployment diagrams |
| `RESPONSIBILITY_MATRIX.md` | Current and target ownership per operation |
| `DATABASE_INVENTORY.md` | Active catalogue summary and machine-readable inventory references |
| `SQL_MIGRATION_SUMMARY.md` | Historical migration groups, effects, supersession and data changes |
| `SQL_FUNCTION_CLASSIFICATION.md` | Active function classifications and evidence |
| `BASELINE_STRATEGY.md` | Cut-point, ledger, fresh install, upgrade, archive and recovery |
| `API_CONTRACTS.md` | Legacy/target operation mapping and fixtures |
| `SECURITY_BOUNDARIES.md` | Identity, RLS, privileges, threat model and tests |
| `PERFORMANCE_BASELINE.md` | Methodology and measured results |
| `RISK_REGISTER.md` | Severity, owner, mitigation, status and evidence |
| `ACCEPTANCE.md` | Gate evidence indexed by exact SHA |
| `adr/` | Approved architecture decisions and alternatives |

Keep large machine-generated inventories separate from concise human/agent summaries. Update `AGENTS.md` only through reviewed changes after architecture decisions. Update API reference, product guides, installation and recovery docs alongside affected slices. Avoid duplicating contradictory sources of truth.

## 22. Initial PR sequence and immediate instructions

| PR family | Deliverable | Prerequisite |
|---|---|---|
| 01 | Reference evidence, task registry, governance | None |
| 02 | Parallel read-only inventory and SQL summaries | G0 |
| 03 | Reconciled architecture, classification and dependency DAG | Inventory |
| 04 | Characterization/differential harness | G1 |
| 05 | Rust workspace and CI foundation | G1 |
| 06 | Identity and database authorization seam | G2/G3 |
| 07 | API compatibility and controlled routing | G4 security prerequisites |
| 08 | First read-only vertical slice | G4 |
| 09+ | Independent migration waves, one bounded slice per PR | G5 and task dependencies |
| Separate | Baseline candidate and equivalence harness | G1; no activation |
| Final | Legacy retirement, baseline activation, release acceptance | G8/G9/GB as applicable |

**First execution:** Sol verifies orchestration capabilities and pins the reference revision. Terra A and B prepare discovery workstreams. Luna workers perform the read-only assignments in section 6 only after reference scope is established. Sol consolidates results and requests review of architecture and unresolved decisions. Do not start broad code generation before G1. Rust foundation and characterization work may proceed in parallel after approved dependencies. Do not activate baseline or remove legacy runtime during discovery.

## 23. Definition of done

Full programme completion additionally requires gates GR, GF, GX and GC defined in sections 24–27. G11 alone is not final completion under the expanded scope. No language exception, performance regression, lost test coverage or unresolved migration obligation may be silently waived.


The programme is complete only when all supported application operations have an accepted target owner; custom server business logic and workers are implemented in Rust except explicitly approved exceptions; SQL retains native integrity/security/relational responsibilities; legacy application routes and workers are retired safely; customer data and supported upgrade paths are verified; baseline strategy is proven or its limitation explicitly accepted; API/UI contracts and all editions are preserved; tests, security, performance and recovery evidence are linked to exact integrated SHA; and human maintainers approve release. No agent may declare completion based on file counts, code generation, compiler success or self-reported test results alone.


## 24. Phase R — Rust-first development, operations and verification

### R0 — Inventory and architecture

- [ ] R0-01: Enumerate all tracked executable sources and generated files by extension, owner, runtime, entry point, invocation chain and supported edition. Include scripts/, deploy/, portal launchers, CI, backup/recovery, SCORM server components, Supabase functions, scheduled jobs and hidden tooling. Inspect container images and process manifests, not just filenames.
- [ ] R0-02: Produce a machine-readable runtime and language inventory with categories: migrate, native SQL/config, browser-required, upstream-required, generated, temporary legacy, approved exception. Track every executable entry point and consumer.
- [ ] R0-03: Design a Cargo workspace with domain/application/API/worker crates, shared test support, a Rust CLI (e.g. clap), and an xtask or equivalent orchestration crate. Avoid unnecessary crate fragmentation. Pin compiler, targets, dependencies and lockfiles.
- [ ] R0-04: Establish compatibility contracts for ./portal commands, environment variables, exit codes, logs, output schemas, service ownership, ports, credentials and recovery artifacts. Existing operator workflows must remain supported.
- [ ] R0-05: Record baseline test coverage, installation/upgrade time, backup/restore time, resource use and supported platform matrix. Do not use production data.

### R1 — Developer experience and build

- [ ] R1-01: Implement Rust commands for start, stop, restart, status, check, test, preview, credentials, migration packing and development setup, matching current contracts. Use explicit ownership, locks, bounded waits and cancellation; never stop another checkout's services.
- [ ] R1-02: Replace first-party Node/Python/shell orchestration, code generation, fixture generation, schema inventory, bundle checks and release scripts with Rust. Invoke external tools directly with structured arguments, never interpolate untrusted shell strings.
- [ ] R1-03: Evaluate Rust-native build and lint tooling for the browser (e.g. compatible Rust-based bundlers, formatters and linters). Keep TypeScript semantic checks and Vite/npm only as needed for verified ecosystem compatibility; do not assume a Rust-based tool replaces TypeScript type checking.
- [ ] R1-04: Provide reproducible, locked builds, isolated caches, deterministic generation, offline-capable development where practical, and clear diagnostics. Preserve frontend asset hashing, source maps, PWA manifests, service workers and edition-specific builds.
- [ ] R1-05: Migrate CI orchestration to Rust commands invoked by minimal declarative workflows. Preserve exact-SHA checks, review/merge controls, security scanning and independent acceptance.

### R2 — Deployment and operational utilities

- [ ] R2-01: Replace custom deployment, provisioning, health probes, maintenance, upgrade and rollback scripts in deploy/hostinger and deploy/academy with Rust. Preserve configuration compatibility, least privilege and atomic recovery.
- [ ] R2-02: Replace backup, restore, encryption orchestration, integrity manifests, recovery readers, replication witnesses and offboarding utilities. Use reviewed cryptography or existing audited tools; never invent cryptographic protocols. Preserve legacy backup readability and recovery keys.
- [ ] R2-03: Verify full backup/restore, PITR where supported, interrupted operations, corruption detection, disk exhaustion, wrong credentials, failed upgrades and recovery from prior supported versions. Compare restored records and private file versions, not merely exit codes.
- [ ] R2-04: Replace custom SCORM server-side Node components with Rust where feasible. Preserve browser SCORM APIs, package execution isolation, origin policy, content compatibility and H5P integration. Upstream third-party runtimes require scoped exceptions if unavoidable.
- [ ] R2-05: Ensure final first-party production images need no Python, Node or Deno runtime for custom backend or operational services. Verify actual process tree, image contents, scheduled commands and dependency graph. Separate build-only browser dependencies from deployed runtime.

### R3 — Rust-first testing and quality

- [ ] R3-01: Use Rust unit/integration tests, nextest, property testing, fuzzing, SQLx integration fixtures and deterministic clock/random abstractions. Cover money, DST, concurrency, retries, authorization, file limits and malformed input.
- [ ] R3-02: Migrate first-party system, API, CLI, deployment, backup and recovery tests to Rust. Preserve every existing behavioral assertion and failure case in a test-equivalence ledger.
- [ ] R3-03: Evaluate Rust WebDriver/browser automation and WASM browser test tooling. Preserve real Chromium, Firefox, WebKit and physical-device coverage as applicable. Retain indispensable Playwright or native browser adapters only under approved exceptions; do not replace browser evidence with HTTP tests.
- [ ] R3-04: Preserve React component, accessibility, keyboard, screen-reader, PWA, offline, i18n and visual regression coverage. Migrate harnesses where viable; keep necessary TSX fixtures and browser-native tests when Rust alternatives cannot demonstrate parity.
- [ ] R3-05: Run old and new test suites together until independent reviewers establish coverage and behavior equivalence. Never remove a test solely because it fails after migration.
- [ ] R3-06: Enforce rustfmt, Clippy with reviewed lint policy, dependency/license/advisory checks, unsafe-code prohibition by default, coverage floors, mutation/property tests where valuable, and bounded resource use.

**Gate GR:** All first-party non-browser executable paths use Rust or have explicitly approved necessity exceptions. No custom legacy backend runtime remains. Every operational and test replacement has parity evidence; supported installations, upgrades and recovery pass on the integrated SHA.

## 25. Phase F — Frontend modernization and selective Rust/WASM

### F0 — Baseline and dependency audit

- [ ] F0-01: Profile representative CMS/LMS/Academy journeys: login, dashboard, job search/claim, calendar, finance, course workspace, chat, file upload, imports and offline recovery.
- [ ] F0-02: Record LCP, INP, CLS, route startup, JS/WASM compressed bytes, parse/compile cost, main-thread long tasks, memory, request count, transferred bytes, API p50/p95/p99 and DB query counts. Test cold/warm caches, low-end mobile and constrained networks.
- [ ] F0-03: Inventory frontend business rules, direct RPC/REST consumers, duplicate types, dependencies, state stores, polling, realtime subscriptions and offline caches. Classify presentation, domain, data access, browser integration and compute.

### F1 — Thin typed frontend

- [ ] F1-01: Generate versioned TypeScript API contracts from Rust OpenAPI; verify reproducibility and breaking-change compatibility in CI. Use explicit wire types for decimals, IDs, timestamps and errors.
- [ ] F1-02: Migrate business queries/mutations to task-oriented Rust endpoints where beneficial. Preserve Supabase Auth/Storage/Realtime integration and justified native reads. Avoid extra network hops for simple operations.
- [ ] F1-03: Centralize authoritative pricing, compensation, scheduling, assignment state, permissions and validation in Rust. Browser previews are non-authoritative; server revalidates every mutation. PostgreSQL retains independent integrity constraints.
- [ ] F1-04: Optimize dashboard, analytics and finance read models using bounded projections, cursor pagination, SQL set operations and batching. Avoid N+1, overfetching and unbounded result sets.
- [ ] F1-05: Preserve actor/tenant cache isolation, cancellation, idempotency, stale-data handling, reconnect behavior, current permissions and immutable accepted terms. Never cache sensitive data across users.

### F2 — Shared Rust domain and WASM

- [ ] F2-01: Extract pure deterministic domain functions into a crate without server-only dependencies. Build native and wasm32 targets from the same source; use wasm-bindgen or a reviewed equivalent with typed, narrow interfaces.
- [ ] F2-02: Evaluate src/lib/dates.ts and recurrence.ts for shared time-zone, DST, interval and recurrence logic. Preserve microsecond precision, ambiguous/nonexistent time rejection, IANA timezone data versioning and existing tests.
- [ ] F2-03: Evaluate src/components/table-import.tsx and attendance/training import modules for large CSV/spreadsheet parsing, normalization, validation and preview. Preserve row diagnostics, session binding, retry receipts and idempotency. Bound input size, archive expansion and CPU/memory.
- [ ] F2-04: Evaluate scheduling conflict detection, lecturer matching, JSON planning, financial previews, analytics simulation, search indexing and document preprocessing. Prioritize measured CPU-heavy tasks or shared correctness rules; leave ordinary form and DOM operations in TypeScript.
- [ ] F2-05: Run large computations in Web Workers where useful. Batch JS/WASM calls; minimize copies and serialization, lazy-load modules, bound memory and support cancellation. Avoid unnecessary WASM startup overhead on ordinary routes.
- [ ] F2-06: Use identical golden fixtures and differential tests for native Rust, WASM and existing behavior. Never maintain divergent authoritative financial or scheduling implementations. Use exact decimal/minor-unit wire formats, not JS floating-point money.
- [ ] F2-07: Verify WASM CSP, MIME types, cache invalidation, PWA offline behavior, browser support, failure handling and accessibility. No unsafe fallback that bypasses server validation. Keep secrets and privileged rules off the client.
- [ ] F2-08: Benchmark optimized JS versus WASM including download, compilation, marshaling, execution and memory. Adopt WASM only for demonstrated end-to-end benefit or documented correctness reuse without unacceptable regression. Record rejected candidates too.

### F3 — React and browser optimization

- [ ] F3-01: Profile React renders; isolate state and context updates, use stable selectors and memoization only where evidence warrants. Preserve keyboard focus and accessibility.
- [ ] F3-02: Virtualize large tables/lists and calendar windows where useful; retain pagination, sorting, filtering, selection and screen-reader semantics.
- [ ] F3-03: Improve route-level code splitting, lazy imports, prefetching, asset compression, font/image loading and cache policy. Do not load WASM or heavy editor/calendar libraries on unrelated routes.
- [ ] F3-04: Tune TanStack Query cache lifetimes and invalidation, deduplicate requests, reduce unnecessary polling, scope realtime subscriptions and preserve current-resource authorization.
- [ ] F3-05: Remove dead code, unused dependencies, redundant adapters, duplicated schemas and obsolete styles only after usage analysis and regression verification. Keep German/English parity and all supported editions.
- [ ] F3-06: Evaluate frontend framework replacement only via separate owner-approved ADR if measurable evidence justifies it. No mandatory Yew/Leptos/Dioxus rewrite; React remains the default presentation layer.

**Gate GF:** Browser modernization is complete when typed API boundaries, domain ownership, measured bottleneck remediation, WASM candidate decisions and full UI acceptance are documented. No mandatory WASM line-count target; unnecessary WASM is a defect, not progress.

## 26. Integrated Rust-first completion and enforcement

### Dependency and scheduling

R0 and F0 begin alongside existing P0/P1. R1/R3 foundation may run alongside P3; R2 follows relevant operational contracts and accepted replacements. F1 follows P4 and migrates with vertical slices P5–P8. F2 follows shared domain contracts and F0; F3 may run independently on isolated UI slices. GR and GF are mandatory before final programme acceptance GX; G11 remains mandatory. Do not block safe incremental releases on unrelated future work or declare the entire programme complete prematurely.

Sol owns the unified task DAG and exception register. Terra A leads application/domain and frontend/WASM; Terra B leads operations, tooling, data/security and test equivalence. Reallocate the existing twenty-worker ceiling according to dependencies; do not assume additional concurrency. Reserve shared Cargo manifests, generated contracts, CI and deployment files centrally.

### Final acceptance GX

- [ ] GX-01: Machine-readable language/runtime policy check fails on unapproved first-party non-Rust server/tooling files and executable entry points. Detect renamed scripts, generated wrappers and container/runtime dependencies. Explicitly classify browser and upstream exceptions.
- [ ] GX-02: No custom Python, Node, Deno, JS or TS backend service, worker, Edge Function or business execution path remains. No unexplained first-party non-Rust development, operations or test tooling remains.
- [ ] GX-03: All temporary legacy writers and timers retired; no duplicate authoritative rules; all API consumers and supported upgrade paths verified.
- [ ] GX-04: GR, GF, G11 and applicable database baseline gates accepted on exact integrated revision. Existing security, privacy, RLS, recovery, edition, localization and accessibility requirements preserved.
- [ ] GX-05: Compare baseline and final performance under identical conditions. Proposed acceptance budgets (ratify after baseline): no unexplained >5% regression in critical p95 latency or browser interaction metrics; target at least 20% improvement in selected measured bottlenecks where feasible. These are engineering targets, not promised results. Record confidence, sample size, variance and trade-offs; obtain owner approval for exceptions.
- [ ] GX-06: Publish before/after inventory, process/image manifests, dependency/SBOM reports, test-equivalence ledger, performance report, architecture diagram, approved exceptions and remaining risks. Report first-party Rust adoption separately from browser/config/upstream code; do not manipulate line counts.
- [ ] GX-07: Update AGENTS.md, README, contributor instructions, API docs, installation and recovery runbooks to reflect verified final architecture. Preserve archived migration and recovery history. Do not deploy or merge without applicable authorization.

**Final definition:** Rust is the exclusive first-party backend implementation and default for every other executable responsibility; Supabase/PostgreSQL retain native platform duties; the browser is a minimal, optimized React/TypeScript interface with justified shared Rust/WASM. Every non-Rust exception is necessary, narrowly scoped, reviewed and tracked. All capabilities, security guarantees and operational recovery paths remain intact.


### 26.1 Execution readiness and evidence handoff

- [ ] Before assigning implementation, Sol must publish a pinned reference SHA, dependency DAG, task registry, runtime inventory plan, test baseline plan and explicit list of unresolved decisions. A documentation merge authorizes planning under repository rules, not production deployment.
- [ ] Each R/F task must use the existing section 18 task/result/review templates, including measurable acceptance criteria, allowed paths, dependencies, rollback and evidence. Record current and target language/runtime for every migrated entry point.
- [ ] Maintain a single exception register with IDs, exact scope, alternatives, approving owner, expiry/review date and automated enforcement mapping. Temporary exceptions cannot satisfy final GX. No exception permits a custom non-Rust backend at final acceptance.
- [ ] Preserve old and new implementations only for controlled migration and read-only comparison; prove writer exclusivity, queue draining and rollback before removal. Keep historical backup formats and migration ledgers readable.
- [ ] Before final sign-off, independently reconcile every original phase gate and R/F/GX task against the exact integrated commit. Record pass, fail or blocked with evidence; missing evidence is blocked, never pass. Do not equate review readiness with implementation or production readiness.


## 27. Execution completeness specification (mandatory)

This section closes planning and evidence gaps; it does not assert implementation completion. Every requirement below is mandatory unless explicitly scoped out by the owner through the existing decision process. The exclusive first-party Rust backend requirement cannot be waived by an agent.

### 27.1 Requirements traceability and machine-readable control plane

- [ ] C-01: Establish versioned registries under docs/architecture/revamp/ (or a reviewed equivalent): requirements.json, tasks.json, inventory.json, decisions.json, exceptions.json, risks.json, evidence.json and gates.json. Define JSON schemas and a Rust validator. Keep a single authoritative writer per registry and derive human-readable summaries.
- [ ] C-02: Assign stable IDs to every normative requirement in this roadmap, AGENTS.md, product specification, supported feature catalogue, public API contract and operational acceptance obligation. Map each requirement to source ownership, tasks, dependencies, tests, evidence, reviewer and gate. Record edition and installation applicability. No orphan requirement, task, test replacement or exception.
- [ ] C-03: Registry records must include schema version, pinned source SHA, status, owner, dependencies and evidence references. Task records additionally contain allowed paths, reserved resources, risk class, acceptance assertions, rollback, attempt count and actual execution identity. Evidence records contain command, environment, tool versions, fixture identity, timestamps, exit status, artifact hash and tested SHA. Never store secrets or production personal data.
- [ ] C-04: Validate unique IDs, acyclic dependencies, valid status transitions, evidence existence and hash, SHA applicability, reviewer independence, approved exceptions and complete requirement coverage. Reject stale evidence after affected code changes; rerun integrated acceptance on final SHA.
- [ ] C-05: Report separate metrics for requirements mapped, tasks accepted, tests passed, runtime inventory classified, legacy entry points retired and gates accepted. Denominators must include blocked and unknown items; do not remove them to improve percentages. Final completion requires 100% applicable requirements accepted with evidence, zero unresolved blockers and zero unapproved exceptions. A percentage is not a substitute for individual gate evidence.

### 27.2 Architecture decision catalogue

Before affected implementation, document decisions with context, alternatives, constraints, security implications, benchmark evidence where applicable, chosen option, migration/rollback, owner and review trigger. Pin actual compatible versions after verification; proposed libraries are not automatic approvals.

- [ ] A-01: Cargo workspace boundaries, dependency direction, error taxonomy, domain types, async cancellation, bounded concurrency and resource ownership.
- [ ] A-02: API compatibility/versioning, generated clients, pagination, request limits, stable errors, idempotency, external consumer migration and deprecation.
- [ ] A-03: Supabase identity/JWT verification, key rotation, issuer/audience/expiry, current authorization, MFA, pooled transaction context, RLS and privileged worker identities. Verify current upstream documentation before implementation.
- [ ] A-04: PostgreSQL schema ownership, SQLx connection modes, transaction isolation, locks, retry classification, decimal precision, time-zone data, migrations and baseline compatibility.
- [ ] A-05: Durable jobs/outbox, lease ownership, retries, deduplication, dead-letter handling, reconciliation and external side-effect ambiguity.
- [ ] A-06: File streaming, quarantine, content limits, malware scanner, private exact-version access, document generation and LMS isolation.
- [ ] A-07: Rust CLI, external executable allowlist, CI orchestration, deployment images, upgrade compatibility, recovery formats and platform support.
- [ ] A-08: Browser data boundaries, shared Rust/WASM interfaces, worker cancellation, cache/version compatibility, offline semantics, accessibility and fallback.
- [ ] A-09: Observability, redaction, audit retention, alert ownership, capacity budgets, disaster recovery and operational escalation.
- [ ] A-10: Dependency provenance, licenses, SBOM, reproducibility, vulnerability response and approved non-Rust exception enforcement.

### 27.3 Feature and contract acceptance matrix

For every supported feature and edition, identify actual source and tests; do not assume the following grouping is exhaustive. Each row requires positive, negative, authorization, error/retry and applicable concurrency/upgrade cases. Record expected side effects and invariants.

| Domain | Mandatory acceptance witnesses |
|---|---|
| Identity/accounts | Sign-in, recovery, MFA, session changes, revoked access, role and tenant isolation |
| Jobs/assignments | Whole-block atomic claim, simultaneous contenders, cancellation, handover, immutable accepted terms |
| Courses/training | Templates, runs, sessions, readiness, attendance, import, teaching delivery and edition entitlement |
| Calendar | DST gaps/folds, recurrence, time zones, precision, availability, conflicts, feeds and private visibility |
| Finance/commercial | Exact currency and rounding, rate units, commissions, invoices, payment state, historical snapshots and scoped reporting |
| Collaboration | Chat, comments, search, notifications, reconnect, deduplication and private membership |
| Files/documents | Upload limits, quarantine, scan policy, exact-version download, access revocation, malformed content and interrupted transfers |
| LMS/Academy | SCORM/H5P/LTI compatibility, sandboxing, progress, assessment, edition restrictions and upgrade paths |
| Administration/operations | Audit, support, configuration, customer installation, maintenance, backup, restore and offboarding |
| Browser/PWA | German/English, responsive layouts, keyboard/accessibility, offline recovery, service-worker upgrades, actor cache isolation |
| External integrations | Existing API consumers, webhooks, calendar/mail delivery, retries, timeout ambiguity and no duplicate side effects |

### 27.4 Verification and performance protocol

- [ ] V-01: Build a test-equivalence ledger mapping every existing test assertion or documented behavior to retained or replacement tests. Classify unit, integration, SQL, browser, native, system, security, recovery and manual/device evidence. A removed assertion requires explicit reviewed rationale and replacement evidence where applicable.
- [ ] V-02: Use deterministic synthetic datasets with documented seeds, sizes and distributions; include small, representative and stress workloads, multiple tenants and adverse cases. Compare old/new on the same host class, configuration, data, concurrency, cache state and network conditions.
- [ ] V-03: Define workload-specific budgets before optimization: p50/p95/p99 latency, throughput, error rate, CPU/RSS, database queries and execution plans, connection saturation, queue lag, browser LCP/INP/CLS, compressed JS/WASM size, long tasks and memory. Record repetitions, warmup, sample count and variability. Do not compare incomparable measurements.
- [ ] V-04: Treat GX-05 thresholds as proposed until baseline ratification. Define absolute SLOs and regression budgets per critical journey; require owner approval for trade-offs. No improvement claim without measurements; no global average hiding a critical-path regression.
- [ ] V-05: Test concurrency with synchronized contenders and repeated schedules; verify database state and side effects after completion. Inject timeout, disconnect, process termination, duplicate delivery, partial failure, disk exhaustion and interrupted upgrade where applicable.
- [ ] V-06: Verify financial and time rules using golden fixtures, boundary cases and property tests; compare native Rust, WASM and existing intended behavior. Verify SQL constraints independently of API validation.
- [ ] V-07: Run dependency/security scans, authorization negative tests, cross-tenant access tests, resource exhaustion checks and secret scanning. Record findings with severity, exploitability, owner and resolution; unresolved release-blocking findings prevent acceptance.
- [ ] V-08: Preserve exact-SHA existing CI and independent review requirements. Documentation checks do not prove runtime readiness. Physical-device, hosted environment and offsite recovery evidence must be explicitly distinguished from local simulation.

### 27.5 Failure handling and operational readiness

- [ ] O-01: For each API operation define error categories (validation, authentication, authorization, conflict, unavailable, timeout/unknown outcome, internal), safe public error shape, correlation ID, retry eligibility and reconciliation. Never automatically retry a non-idempotent ambiguous mutation.
- [ ] O-02: For each worker define queue bounds, lease duration, heartbeat, retry budget, backoff/jitter, deduplication, terminal failure, alert and manual reconciliation. Derive values from workload evidence and record in configuration.
- [ ] O-03: Define health/readiness separately, graceful shutdown, connection draining, resource limits, startup ordering and failure isolation. Verify restart under load without losing accepted work.
- [ ] O-04: Establish deployment preflight, compatibility matrix, backup verification, staged cutover, rollback decision points, irreversible migration handling and operator runbooks. Never assume schema rollback is safe after writes; use reviewed forward recovery when required.
- [ ] O-05: Establish RPO/RTO targets with owner approval, restore drills, backup integrity and encryption checks, credential recovery and independent recovery evidence. Record actual measured recovery time and data loss.
- [ ] O-06: Define alert severity, responsible owner, escalation, incident evidence, privacy-safe logs and post-incident regression tests. No real external notifications or production actions without authorization.

### 27.6 Agent execution and final sign-off

- [ ] E-01: Sol initializes registries, validates actual orchestration capability, pins source, identifies critical path and assigns only dependency-ready tasks. No agent may invent evidence, silently substitute models or expand scope beyond authorization.
- [ ] E-02: Terra leads independently reconcile inventory, architecture decisions and acceptance matrices. Cross-review sensitive changes; reject missing evidence and unresolved conflicts. Workers submit structured results; only coordinator advances integrated acceptance.
- [ ] E-03: On failure, stop affected dependent tasks, preserve logs and worktree, classify root cause, propose bounded remediation and rerun affected tests. Escalate after the existing correction budget; never weaken tests or bypass repository protections.
- [ ] E-04: On interruption, resume from persisted registry and verified Git state. Reconcile stale reservations, running jobs, branches, test environments and evidence before dispatch. Do not duplicate accepted work or stop unrelated services.
- [ ] E-05: Final review must reconcile every requirement, feature, runtime entry point, exception, risk, test and gate. Produce a signed-off evidence index, unresolved-item report (empty for final acceptance), before/after architecture and performance comparison, migration/rollback history and operator handover.
- [ ] E-06: The owner and required repository reviewers retain approval authority. Planning completeness, PR readiness, merged source, local acceptance and production readiness are distinct states. Never claim one from another.

**Gate GC — completeness:** all applicable C/A/V/O/E obligations and feature-matrix requirements are mapped and accepted, all existing gates including GR/GF/GX pass, no unapproved exceptions or blockers remain, and exact-revision evidence is independently reviewed. GC is mandatory for final programme completion. Discovery may reveal new requirements; add them to the registry rather than claiming the original inventory was exhaustive.
