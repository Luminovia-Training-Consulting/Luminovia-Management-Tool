# Rust backend migration closeout

**MIG-CLOSEOUT remains open.** Backend engineering, data operations, QA and release operations share responsibility. The original inventory used `9154851`. Its [phase plan](tasks.json) listed all 20 packages as planned, G0 and G1 open and G2 waiting for G1. The retired historical task register (`control/tasks.json`) tracked ten acceptance areas. Local checks and live acceptance have separate evidence.

## KVM 1 status and TODO

Last observed on 2026-12-20. Recheck these findings at the start of the maintenance window.

- [x] Compare the canonical migration inventory with the pinned Rust baseline.
- [x] Check foreign keys and physical Storage checksums, including course source PDFs.
- [x] Pause automatic activation and verify the legacy application remains available.
- [ ] Review incomplete account setup and stale invitations with the account owner. Keep referenced documents and user records intact.
- [ ] Confirm index candidates against representative query plans on a clone and measure course readiness and notification latency.
- [ ] Verify log retention through a complete retention period and confirm the old runtime can be retired after the rollback window.
- [ ] Verify desktop and mobile account reactivation on the exact candidate and retain the job results.

The live statement digest for all 784 migration entries through `20261213161000` matches `KVM_PREFIX_SHA256` in [migration.rs](../../../backend/src/bin/updater/migration.rs). This confirms the historical prefix only. The legacy application is running and the update timer is disabled. See the [first cutover checklist](../../MIGRATION.md) and [host procedure](../../../deploy/hostinger/MIGRATION_RUST_ONLY.md).

- [x] Capture the encrypted application backup on 2026-12-20. Verify all six encrypted parts, freshness and service recovery.
- [ ] Confirm the matching recovery identity, verify an independent copy and complete an isolated restore. Recheck the 26-hour limit before cutover. A provider snapshot can roll back the entire host but cannot prove application recovery.
- [ ] Stage the approved Rust release binaries and the separately pinned native database guard. Verify host settings and dedicated roles.
- [ ] With traffic fenced, install the base Reader and command projections, then execute the SQL emitted by `luminovia-reader --check-cutover READER COMMAND` as schema owner. Record its result before installing the remaining projections. Neither the live binaries nor these projections have been confirmed installed.
- [ ] Reconcile the data, test role restrictions and delivery ownership, and compare the active release and visible web build to the manifest. Keep automatic updates disabled until separately approved.

For each item record date, commit, environment, command, result, discrepancies and approver. Publish only sanitized counts, checksums and error classes. Unexplained business differences and missing live evidence keep acceptance open.

## Acceptance by work package

| Package | Owner | Required evidence |
| --- | --- | --- |
| [MIG-01 · Routes](closeout-routes.md) | Worker 1 | Exercise 11 families and 13 entry points without Deno using real roles, successful calls and refusals. |
| [MIG-02 · Delivery](closeout-delivery.md) | Worker 2 | One consumer per queue and schedule for relay, publication, notices, Auth events and maintenance. Reconcile pending work without loss or duplicate delivery. |
| [MIG-03 · Editions](closeout-editions.md) | Worker 3 | Verify Compose, gateway and complete CMS, LMS and Academy journeys without Edge. |
| [MIG-04 · Installation and upgrade](closeout-install.md) | Worker 4 | Verify a clean Schema 5 bootstrap and a supported upgrade with fixtures. Compare accounts, permissions, files, finances, journals and queued work. |
| [MIG-05 · Database](closeout-database.md) | Worker 5 | Verify the installed catalogue, effective permissions and external or dynamic callers before retiring any routine or adapter. |
| [MIG-06 · Operations](closeout-ops.md) | Worker 6 | Verify native updates, packaging, monitoring, reset, backup, recovery and Academy offboarding. Retain the H5P player and browser code. |
| MIG-07 · Application SQL | Worker 5 | Verify Rust DAO replacements on installation and upgrade. Preserve unchanged Supabase files. |
| MIG-08 · Supabase adapters | Workers 1 and 3 | Verify Rust replacements for first-party Edge, Auth, Storage, RPC and JavaScript, TypeScript or Python backend workers. Exclude unchanged upstream components and frontend code. |
| MIG-09 · Compatibility | Workers 2 and 6 | Catalogue former clients, package formats and worker fallbacks. Test cutover and controlled rejection before removing compatibility code. |
| [MIG-10 · KVM 1](retained-data.md) | Integration and data operations | Reconcile all retained business data and Storage on the sole production instance. Verify the running release, access and services. |

## Historical runtime inventory

Use commit `9154851` for parity checks only. The eleven former Edge entry points were accounts, calendar-feed, company-integration, course-documents, files, human-login, invite-lecturer, learning-lti, mail-admin, portal-api and website-enquiries. Keep the corresponding client routes stable and verify the [native preflight](native-only-preflight.md) before retiring any live adapter.

That revision contained 34 Edge tests among 140 TypeScript files and 539 scripts with the MJS extension, including 283 database tests, 64 API checks and 65 other test files. The 29 host service templates referenced 13 Rust commands, nine socket proxies, six Python commands and one Node command. Check active services independently. Verify [RPC consumers](rpc-consumer-evidence.md) and the [optional Auth projection](auth-event-projection.md) before changing hooks.

## Acceptance checks

Follow the [framework and DAO review criteria](data-access.md#review-criteria-for-changes). Check dependency maintenance, typed access, database round trips, empty or stale results and denied access.

- **Data operations.** Compare a consistent snapshot on both sides, including data retained in place. Reconcile later writes through cutover. Compare per-table and per-tenant counts, missing and extra keys, normalized row hashes, foreign keys and sequences. Include Auth IDs, roles, contracts, assignments, sessions, receipts and pending deliveries. Reconcile Storage keys, sizes and content hashes against metadata. Document each deliberate transformation. Resolve duplicates and orphaned objects.
- **Business acceptance.** Rehearse imports, retries, assignments, rescheduling, settlements and deletions on an isolated copy. Compare customer charges, instructor fees and platform shares to the cent per assignment, currency and period. Check role visibility and retries after disconnection for duplicate bookings or messages.
- **Backend.** Compare functions, triggers, views, policies, generated columns, scheduled jobs and direct consumers to the [SQL inventory](sql-inventory.md). Map business rules to Rust code and regression tests. Review installer and trigger paths in `backend/src/bin/reader/{academy_capacity,consent_effects,worker_transitions}.rs`. Identify all writers before retiring old signatures. Follow the [consumer review](rpc-consumer-evidence.md) and [RPC retirement plan](rpc-retirement.md), then recheck the installed catalogue and dynamic or archived application SQL.
- **Data access.** Review transactions, parameter binding, privileges and generated or embedded SQL for every HTTP endpoint, worker and maintenance command. Inspect the three historical `AssertSqlSafe` sites under `backend/src/invoice_repository/` in `builder.rs`, `deletion_review/graph_dao.rs` and `mail_worker/recipient/snapshot_dao.rs`. Limit exceptions to builder output, approved lock targets and server-issued snapshot IDs. Preserve tenant separation and consistency.
- **Operations.** Verify handlers, authentication, failures and effects for all 11 [legacy Edge entries](#historical-runtime-inventory) and internal callers. Check deployed copies for the old accounts and invite-lecturer adapters, `_shared/rpc-client-legacy.ts`, `deploy/hostinger/updates/package.mjs`, `updater.py` and Caddy fallback routes. Failure of Rust must never cause a second write through Edge or PostgREST. Keep Supabase Auth, database and Storage available. Reconcile former Node push and Python mail timers, leases and receipts with native workers. Identify host-only Python dependencies and document frontend Node/npm requirements separately.
- **QA.** Map each assertion in the 34 historical Edge test files and the [database, API and script inventory](#historical-runtime-inventory) to a Rust test or justified consolidation. Run all three [Cargo profiles](STATUS.md#native-regression-coverage) and [isolated database tests](data-access.md#disposable-local-checks) at one commit. Record skipped, ignored and environment-disabled cases separately. Rebuild from a clean checkout after removing obsolete files.
- **Release operations.** Compare remote main, manifest, installed commit, running binaries and CMS build. Run both [profile probes](native-only-preflight.md#read-the-installed-profile), `--installed-profile` and `--installed-residuals`, with the matching tools. Verify effective Compose, containers, systemd timers, process arguments, gateway and Supabase access. The accepted package baseline `d9d0bed6` does not identify the live release. Test authorized reads, writes, refusals and delivery in an approved context.

## Reader conversion and deletion integrity

The historical MIG-05 count includes empty registrations and fixtures. One command group can contain several targets.

```sh
git grep -cE '\bProjection::new\(|\bc\.install\(' -- 'backend/src/bin/reader/*.rs'
```

The initial estimate of 428 used an unconfirmed method. The command above found 385 matches at `8b86fb5`, 328 at `8e15731`, 284 at `0415d94`, 216 at `caec6bf`, 109 at `1bded7c` and eight at `3d50ee2`. The final scan found zero. Three deletion views, the event command and three test registrations now use typed builders. The access gate installs before the views. The [local comparison](data-access.md#typed-deletion-index-and-activity) covers both Reader profiles.

| Deletion invariant | Local evidence |
| --- | --- |
| UUID and composite keys use bound arrays. Combined alternatives on one column share a parameter. Checksums remain compatible. | `deletion_key_filters_match_compatibility_and_preserve_scope` compares selected keys independently. |
| All 26 course relationships use direct keys or session ownership. Keep claims paired with their own jobs. | `endpoint_arrays_keep_both_ownership_checks_and_branch_pairing` checks crossed claims, missing keys and inactive rows. |
| Select course materials, material revisions, grading revisions and delivery sessions independently. | `course_owned_selectors_keep_run_category_and_resource_edges` compares four rules in isolated tables. |
| Resolve room references through messages and accept either side of a reply. Resolve avatars, submissions and links against owned versions. | `chat_message_selectors_preserve_room_ownership` and `document_links_resolve_only_owned_versions` cover grouping, missing keys and multiple versions. |
| Isolate the parent filter in a subquery to preserve quoted composite values such as `x.notes`. | `reference_checks_preserve_quoted_keys_and_both_join_columns` checks three modes and revision mismatch. |
| Validate job and replacement request results separately from JSON fields. Reject reversed IDs. Follow assignment-removal appeals to their notices, mail and push entries. | Nine notice shapes and four receipt links use typed subqueries. Receipt matches include notices and mail. Push needs its own mapping. Unknown conditions preserve the whole legacy group. |
| Keep course and file ownership independent for coursework, attempts, grades and feedback. Require visible parents for drafts, exams and course references. | `academic_scope_preserves_independent_course_and_file_ownership` and `course_and_job_projections_preserve_source_membership` compare both implementations and expected IDs. |
| Resolve confirmations and refusals via assignments, reminders via sessions, and objections and deliveries by assignment or job. | `merged_claim_receipts_keep_typed_notification_and_outbox_paths` checks combined selection and historical fingerprints. |
| Select archives and drafts by room, message or both. Include both reply endpoints and bind submitted file versions together. | `archives_keep_room_and_message_ownership_independent` covers the selection paths. |

Historical tests used simulated Auth roles, a PostgreSQL 17.12 socket and Supabase Vault 0.3.2. Eight groups in `company-job-deletion-db-tests.mjs`, the `deletion-review-db-tests.mjs` check and 44 groups in `permanent-deletion-db-tests.mjs` passed. Native API preview versus physical deletion still needs end-to-end verification for organizations, courses, notices and finance records. Freeze keys before deleting anything. Never execute instructions from stored plans.

## Database bootstrap and optional services

All seven tracked SQL files belong to `deploy/hostinger/supabase/upstream/volumes/db/`. The upstream Compose mounts all seven. Packaging and activation agree on three optional initializers. The [local configuration test](../../../backend/examples/selfhost_check/standalone.rs) verifies that overlays retain four intended mounts at the original targets. Check actual dependencies on KVM 1 before removing anything.

The release carries a verified SeaQuery bundle. Remove an old SQL file only after checking its installed identity and unchanged contents. The [local installation test](closeout-install.md) exercised a fresh database with 784 migrations and an upgrade from 18 to 784 using fixtures. Service installation, upgrade of a representative retained copy and live reconciliation remain open. Preserve `supabase/migration-history.gz` and its 784 entries until a verified replacement supports installation, upgrades and test setup. Current consumers include `scripts/revamp/migration-history/src/sources.rs` and `luminovia-ops --academy-installation`. Historical tooling included `scripts/migration-history.mjs`.

| Replacement | Evidence |
| --- | --- |
| `backend/examples/catalogue_inventory.rs` | Three database exports matched byte for byte before SQL removal. |
| [Dependency export](../../../backend/examples/catalogue_dependencies.rs) | Compare every edge against the historical export on the same fixture. |
| `backend/examples/catalogue_access.rs` | Three local permission matrices matched byte for byte. |
| [Course privacy fixture](../../../backend/examples/course_registry_fixture/main.rs) | Both installation orders and both locking orders [passed locally](closeout-database.md#course-document-privacy). |
| Academy export | Rust operator filters and `backend/src/bin/academy_export/*_dao.rs` replaced the SQL fixture. |
| Daily fee | All 5,768 cases in `backend/tests/platform_daily.rs` matched PostgreSQL 17. |

Run these checks from `scripts/revamp/migration-history`. Configure `PGHOST`, `PGPORT`, `PGUSER` and a protected password file for the selected target. The optional inventory never prompts for passwords.

- `migration-history bootstrap-inventory OWNER JWT_SECONDS` checks the owner of `_supabase` and `_realtime` in `postgres`, stored and effective JWT lifetime and LOGIN for five roles in `roles.sql`. Supply the simple `POSTGRES_USER` name and positive `JWT_EXPIRY` in seconds. A mismatch fails. Output contains booleans and a format version. Password validity, token verification, Realtime delivery and external use require separate proof.
- `cargo run --locked -- optional-service-inventory` checks `postgres` and `_supabase` in separate read-only repeatable-read transactions. Missing connections or incomplete results fail the run. Seven flags per database cover Logflare, Supavisor, `pg_net`, webhook schemas, triggers including event triggers, routine text and catalogue dependencies. Text can match comments or miss dynamic names. Check callers, effective rights and real deliveries separately.
- `cargo test --locked --test optional_services -- --ignored` uses an unprivileged user and PostgreSQL 17 tools on PATH. The disposable cluster disables TCP and tests missing databases, original startup scripts and webhook definitions. Set `LUMINOVIA_TEST_PG_NET=1` with the extension installed to include `issue_pg_net_access`. Both variants passed locally. No live delivery is implied.

## Historical assignments

- [ ] Reconcile confirmed claims without assignment sessions per job and currency. Finance reads the stored course schedule for published and filled jobs only when claim sessions, releases, substitutions and emergency days are all absent. This fallback does not migrate rows. Backfill only unambiguous records and compare amounts before and after each change.
- [ ] Distinguish an explicit zero instructor fee from a missing internal price. Allocate a single internal price exactly once across all instructors and periods. Keep vacancies and submitted requests separate from confirmed forecast amounts.

## Historical local evidence, 16 December 2026

These results come from successive local revisions. Counts describe each run independently. Repeat the relevant checks on the release commit and verify installed roles, routines and data separately.

- Finance changes at `8d83c4d` passed Rust library tests with `--features calendar-api --lib -- --include-ignored` after correcting the database date fixture. Other local targets, the separate calendar check, three standalone PR package tests and launcher integration passed. Nine frontend suites passed 193 analytics, finance, forecast and revenue tests. TypeScript, scoped ESLint and a Vite build with fictional CI settings passed. Swagger exceeded the 1,000 kB warning threshold.
- After `c0b0cbe` merged into `79f4e15`, eleven DAO checks ran again. Counts moved from 15 SQL files and 747 textual matches to 14 and 743 after routine grants moved to Rust. Eleven DAO checks and 28 migration tool tests passed. See the [database record](closeout-database.md).
- [Local comparisons](closeout-database.md) of object, permission and dependency exports permitted removing two further SQL files, leaving 12 files and 741 matches. After comparing 17 Academy sections, 11 files and 739 matches remained. Removal of Supabase demo data, the empty initializer, unused development profile and reset script left eight files. Seven upstream scripts remain today. Text scans also include comments, documentation and tests.
- Refresh the Reader definitions before using the forecast path. The historical runs did not identify the release serving KVM 1.

### Typed PostgreSQL comparisons

Unless specified, these are local PostgreSQL 17 results. Write counts apply per implementation where both versions were tested.

| Area | Scope and evidence |
| --- | --- |
| [Coursework, exams and support](data-access.md#typed-coursework-exams-and-support) | 77 read views and 24 write groups. Checked company access and submission privacy. |
| [Pathways, workspace and participation](data-access.md#typed-pathways-workspace-and-participants) | 92 views and 15 write groups. Quiz grading exercised the actual Rust DAO query. Install matching Reader definitions with the backend. |
| [Academy, profiles and uploads](data-access.md#typed-academy-reader) | 47 views and 21 write groups. Covered protected calendar access, delegated roles and repeat downloads. |
| [Learning packages, LTI and xAPI](data-access.md#typed-learning-packages-and-lti) | 27 views and 66 command targets. Tested the actual xAPI query for eight event types, denied access and row limits. |
| [Integrations, courses and jobs](data-access.md#typed-portal-and-order-access) | 45 views and 72 command targets. Rust verifies and stages Cargo sources. |
| [Isolated load tests](../../../deploy/hostinger/monitoring/README.md) | 15 or 25 sessions. Local Rust HTTP tests used synthetic responses. The historical system test required the local Supabase Edge environment. |
| [Self-host verification](../../../deploy/hostinger/selfhost/README.md#verification-and-limits) | Rust replaced two Node scripts. Tested compatibility, Edge-disabled transition and standalone Schema 5 configurations. All 66 routes passed on Envoy 1.40.2 over loopback. Container startup remains separate. |
| [Service accounts and schedules](data-access.md#shared-worker-installation-guards) | 455 matching reads for maintenance, course starts, Auth events and push using shared role checks. |
| [Publication scheduler](data-access.md#typed-publication-scheduler) | 36 views, 560 matching reads, nine permitted writes and nine denials. Verify the live schedule. |
| [Notifications and publication](data-access.md#typed-notification-and-publication-checks) | 17 sources, 180 matching reads, matching privileges and six write checks. Existing triggers remain. |
| [Company imports and course notices](data-access.md#typed-import-receipts-and-course-offer-mail) | Two views, 16 targets, 672 matches and 27 writes through the local delivery queue. |
| [Accounts and invitation reservations](data-access.md#typed-account-management-and-invitation-reservations) | 12 views, 20 targets, 4,680 matches and 25 write checks. |
| [Branding, enquiries and qualifications](data-access.md#typed-branding-enquiry-and-qualification-access) | 19 views, 20 targets and six journal views. 4,620 matches, 452 identical action names and 14 write checks. |
| [Enrolment, invitations and uploads](data-access.md#typed-enrolments-invitations-and-upload-reservations) | 33 views, 33 targets, 7,320 matches and 23 write checks. |
| [Course editor, classes and series](data-access.md#typed-course-editor-classes-and-series) | 26 views, 37 targets, 7,290 matches, equivalent grants and 26 write checks including foreign classes and assigned courses. |
| [Course library, teaching comments and tasks](data-access.md#typed-course-library-teaching-comments-and-task-workflows) | 33 views, 36 targets, 14,640 matches, 22 writes, seven template-comment visibility checks and 25 company-change dependency checks. |
| [Wiki, knowledge base and forum](data-access.md#typed-wiki-knowledge-and-forum-access) | 24 views, 33 targets, 10,560 matches and 21 writes covering publication, attachments, replies, recipients, categories, module links and logs. |
| [Delivery evidence and staff operations](data-access.md#typed-delivery-evidence-and-staff-operations) | 14 views and 32 targets including favourites, test mail and tokens. 7,605 matches, 17 writes and four parameterized invoice query checks. |
| [Agreements and unified search](data-access.md#typed-agreement-access-and-unified-search) | 19 views, five targets, 1,026 matches and 16 writes for review, registration, notifications and audit. |
| [Profiles, qualifications and preferences](data-access.md#typed-profiles-qualifications-and-preferences) | 24 views, 18 targets, 8,112 matches and 16 writes for certificates, accounts and calendars. |
| [Change requests and organizations](data-access.md#typed-change-requests-and-organisation-access) | 33 views, 26 targets, 6,864 matches across 11 routes and 15 writes for requests, assignments, LMS settings and company creation. |
| [Corrections and replacements](data-access.md#typed-direct-corrections-and-replacements) | 13 views, 43 targets, 4,704 matches across eight routes and 11 writes including unauthorized jobs, mismatched teachers and invalid replacements. |
| [Delivery settings and mail writer](data-access.md#typed-delivery-settings-and-mail-writer) | Six views and 18 targets with typed permission checks. One installer transaction and 816 matching results. Verify real Vault separately. |
| [Course and assignment notices](data-access.md#typed-course-and-assignment-notices) | 26 views, 874 matches with and without optional website tables. One table check precedes installation. |
| [Inbox and replacement offers](data-access.md#typed-inbox-and-replacement-links) | 20 views, two targets and 1,134 matches. Only the writer could update its own read status. Direct internal contact access remained blocked. |
| [Receipt recipients and mail diagnostics](data-access.md#typed-receipt-recipients-and-mail-diagnostics) | 12 views, three targets, five catalogue checks, 285 matches and 12 writes. Retain the isolated trigger installer until external callers are verified. No mail sent. |
| [Invoice series and submission](data-access.md#typed-invoice-series-and-submissions) | 15 views, 17 targets, 1,944 matches, eight permitted and eight rejected writes. |
| [Invoice review and payments](data-access.md#typed-invoice-reviews-and-payments) | Five views, 14 access targets, 630 matches and 11 writes. Checked locking after cancellation of the payment selection. |
| [Finance access](data-access.md#typed-finance-access) | All 33 views in `reader/access.rs` plus 23 company, invoice, payment, fee, commission and staff views. Tested 18 scenarios per view with and without query restrictions. |
| [Forecast and account settings](data-access.md#typed-forecast-and-account-inputs) | 15 views, 11 targets, 180 matching reads and 25 writer visibility checks. Passed 192 Reader and 12 DAO tests. |
| [Login and API access](data-access.md#typed-login-and-api-access) | MFA, identity, installation, accounts, token metadata and four write paths. 53 matching cases, 187 Reader tests and 12 DAO checks. Verified target and route binding and token hash privacy. |
| [Room sources](data-access.md#typed-room-sources) | 13 queries select local or private sources in deletion preview. 42 cases per version covered separate writer roles and multiple memberships. |
| [Room review and contact handover](data-access.md#isolated-room-review-and-contact-handover) | Fixed six reused queries that referenced external Reader views instead of local definitions. Checked 19 room and content cases, 20 handover and access cases and 131 lock and permission entries. |
| [Deletion preview and execution](data-access.md#shared-deletion-preview-and-execution-queries) | Shared role, document, account, column and plan checks. The installer no longer parses SQL from preview scripts. 775 matching access and view records across 232 fixtures. |
| [Account references and execution rights](data-access.md#account-references-and-execution-access) | 64 checks per version covered Auth references, inventory, account targets and additional access rules. |
| [Dynamic removal and completion](data-access.md#dynamic-removal-targets-and-completion) | Ten cases per version and repeated installation of three triggers. Review remaining dynamic DDL, templates and database checksums. |
| [Removal and Storage permits](data-access.md#removal-access-and-storage-permits) | Role, account, assignment and Storage checks included actual row-policy deletion attempts. Dynamic views and existing triggers need separate review. |
| [Privileged roles, passwords and journals](data-access.md#privileged-roles-password-setup-and-transition-journals) | Four journal sources, 157 Reader tests, 48 maintenance tests and 12 DAO checks. Verified four Auth configurations, 56 role and password cases, 18 writes and eight trigger updates. |
| [Identity and Academy seats](data-access.md#identity-scope-and-academy-seats) | 27 views and a shared occupancy query. 155 Reader tests, 12 DAO checks and 106 comparisons for permissions, roles, profile modes, seat counts and provisioning handover. Rolled back fixture writes. |
| [Activity events and provisioning](data-access.md#activity-events-and-profile-provisioning) | 65 triggers and four profile views. 152 Reader tests, 12 DAO checks, 12 journal writes and 24 provisioning cases. Keep live triggers pending verification. |
| [LTI and calendar access](data-access.md#lti-worker-and-calendar-access) | 36 LTI views, 151 Reader tests, 12 DAO checks, both session modes, 50 LTI cases and 32 calendar cases. Synthetic routines covered six calendar and 17 learning triggers. A real external launch remains open. |
| [Company integrations and webhooks](data-access.md#company-integration-and-webhook-delivery) | 27 views including a signature-protected journal source. 150 Reader tests, 12 DAO checks, 21 integration cases, five webhook cases and 17 role checks. Verify delivery and queue ownership on KVM 1. |
| [Learning files and enrolment revisions](data-access.md#learning-files-and-enrolment-revisions) | 18 views, 25 commands, two trigger checks, 90 enrolment cases and 68 file comparisons. Also tested website attachments, empty courses and modified triggers. Retain compatibility until callers are verified. |
| [Course materials and lesson evidence](data-access.md#course-materials-and-lesson-history) | 12 views and 23 commands for materials, H5P and SCORM. Load signed content only for the current page. Instructor changes preserve the next revision number without exposing earlier records. |
| [Delivery, attendance and signatures](data-access.md#delivery-attendance-and-lesson-signatures) | 23 views and 27 commands. Compared 52 views in both writer configurations, 82 access cases and nine signature attempts. PostgreSQL still checks license periods and signing time. |
| [Feedback and attendance](data-access.md#evaluations-feedback-and-attendance) | 26 views and 11 commands. Rust counts incrementally and retains 50 displayed people plus one pagination row. Statistics skip evaluations for ongoing courses. |
| [Accounting and learning progress](data-access.md#accounting-settlements-and-learning-progress) | 42 read views and 25 commands. Compared 70 views including helpers in both write configurations. 113 cases covered invoice access, own progress and completion. PostgreSQL enforces access and expands JSON lists. |
| [Calendar and training blocks](data-access.md#calendar-and-training-blocks) | 26 read views, 30 commands, 58 compared views, 55 role and route combinations and 12 offer states. Rust decides moderated allocation and invitation deadlines. Install `block_offer_facts` before the API. Retain the previous view for older clients. |
| [Course tools and operational plans](data-access.md#course-tools-learning-and-operational-plans) | 16 read views and 12 lock or write definitions. 40 scenarios plus separate role-switching checks. |
| [JSON course planning](data-access.md#json-course-planning) | Eight read views and 34 commands. 47 generated views, 40 scenarios and separate writes for drafts and import receipts. |
| [Receivables, incoming invoices, payments and credits](data-access.md#customer-receivables) | Ten read views and 22 commands. 75 role and route combinations plus separate document and write checks. |
| [Analytics, reconciliation and expenses](data-access.md#analytics-reconciliation-and-expenses) | 34 read views, nine write views and journal expressions. 20 read contexts and separate writes under changed roles. |
| [Isolated DAO contracts](data-access.md#isolated-dao-contracts) | Six checks on PostgreSQL 17.12 covered sessions, materials, learning paths, grading, fee settlements and notification details. |

### File, notification and learning services

Each row below records a separate PostgreSQL 17 run with 12 passing DAO checks. Verify deployed service roles, actual files and delivery separately.

| Scope | Reader tests | Other evidence |
| --- | ---: | --- |
| Mail, push, recipients and reminders | 147 | 26 views, 66 comparisons and 14 writes. Two connections checked locking and release. Only the matching ID completed delivery. No messages sent. |
| Invoice and receipt uploads | 144 | Four user access paths and seven service views. Six services share role checks. Mail also checks Vault. 42 comparisons, 18 writes and 34 role checks. |
| General files | 142 | Nine read and 16 write views with installation, attachment and version checks. Shared LMS login and role checks. Matching grants and columns with or without website enquiries, 65 comparisons and ten writes. |
| Learning overview and files | 139 | 14 overview queries and 23 file views. 43 overview and 45 file checks. After access revocation an existing upload lock could still be released, while document status changes failed. |
| LMS uploads, permissions and deadlines | 141 | Six queries, seven matching source views and 57 comparisons. The database enforces deadlines and locks. |
| Upload status, completion, reminders, wiki and quiz | 137 | Four views and seven commands. Matching metadata and grants on 12 views with and without a writer, 35 comparisons and rolled-back writes. |
| Learning notifications | 135 | Four views and write access. 22 recipient cases and matching columns and grants in both writer modes. One catalogue query checks 19 LMS triggers. Synthetic routines covered altered privileges and unknown triggers. |

### Installer compatibility

The private document registry passed 22 groups on PostgreSQL 17. Its SQL fixture was removed. Checksums replaced 290 historical activity statements and 33 former signatures for 28 views. The installer checks the prior invoice-item write by SHA-256 and the current write byte for byte. A scan still flagged 661 files including tests and comments. PostgreSQL 17.12 passed 7,784 generated access comparisons and 705 additional job, booking and Academy checks. Active trigger logic remains a separate work item.

- **Accounts, reminders and delivery.** The installer retains SHA-256 digests for 16 historical account, invitation, mail, reminder and push-key writes. Rust DAOs supply current signatures. An unused password-mode command was removed. Exact activity query text remains in the installer for trigger comparison. Local tests passed 28 Reader checks, 12 DAO checks and 288 comparisons using original, modified and unrelated commands. Outputs for Reader, mail, three account service modes and trigger inventory matched `c01753d` byte for byte.
- **Calendar and service journals.** Seven typed operations generate signatures once per process on demand. The installer retains six calendar trigger texts and the profile lock after removal of `calendar_effects_sql.rs`. Four older file, learning, accounting and LTI writes became digests. The `finance-db` profile passed 514 regular library tests, 25 separate database tests, 30 Reader tests and 37 maintenance tests. Eleven outputs matched `f72e0e8`. Thirty comparisons covered old and new definitions and a different login. The inventory detected all six altered functions.
- **Administration and publication.** Removed `admin_activity.rs` and `admin_worker_activity.rs` from the library. Ten historical writes remain as digests. Account, company integration, deletion and publication journal sources bind to their own services. Scheduled publication retains the original trigger command while Rust performs the write. Sixteen installer outputs matched `6600892`, including both removal services and publication setup and refresh. PostgreSQL 17 passed 160 comparisons with historical, modified and unrelated commands.

### Transactions and scheduling

A shared Rust DAO handles eight fixed table locks and immediate integrity checks. PostgreSQL commands remain technical exceptions. Academy reads migrations through the typed status DAO. Three unbound call sites remain for locking, integrity checks and snapshot import.

Two local PostgreSQL 17 connections tested skipping locked jobs and plans, rescheduling, changed reviewer data, opening and closing against simplified views. Genuine serialization conflicts remain retryable. Stale job versions block publication. With a default of REPEATABLE READ the Academy write transaction saw an intervening user commit. Deletion review confirmed table and object ID after locking. A conflicting maintenance write produced SQLSTATE `55P03`.

### Academy status and export

The production operator reads status and quotas through Rust DAOs. Compose access requires a Unix socket tied to the selected container. Only `academy_inventory_fixture` retains historical psql and response formats. The production operator rejects `--inventory-plan` and `--read-inventory`. Strict journal checks require exactly one entry per version at position one.

Temporary PostgreSQL 17 tables and signed fixtures verified `status`, `exact_status` and `inventory`. Document versions of 60 and 30 bytes reached a 90-byte quota. A license mismatch and missing identity each returned exit code 42. A missing table returned 1. Socket tests used simulated Docker responses.

The [Linux operator](../../../deploy/academy/OFFBOARDING.md) runs `luminovia-academy --offboard` under a lock excluding concurrent backups. It requests limited Docker fields and checks identity and the private Storage mount before and after export. Once all database processes succeed, it retrieves each file, verifies size and SHA-256 and streams the ZIP to age. Recipient format and handover contents remain unchanged. The Storage client requires the documented read-only mount.

Rust replaced the Python export controller, its tests and the separate packaging protocol. The installed legacy host still needs its separate backup helper until native recovery is verified. Thirty-six operator tests passed locally, including five using real encryption with simulated sources. The Docker CLI processed the inventory template against an isolated API simulation. The static Linux client preserved 2,560,218 gzip-encoded bytes over local HTTP. Seven Rust tests cover transport boundaries. Target-container acceptance remains open.
