# Rust data access

## Review criteria for changes

- Keep persistence in typed DAOs. Build queries with SeaQuery and bind
  request values through SQLx. Keep access rules and transaction boundaries
  explicit when changing a query or a framework.
- Check the supported Rust toolchain, maintained dependency versions, feature
  flags, build cost and upgrade path before adding or replacing a library.
  Prefer existing workspace components when they meet the requirements.
- Check empty inputs, query count per request, bounded memory use, batch
  ordering and index-friendly filters. Measure representative workloads
  before claiming a performance improvement.
- Compare behavior against the previous release, including missing rows,
  stale versions, mixed permissions and rollback on failure. Run the
  affected Rust tests and exercise the real DAO on disposable storage.

## Shared read projections

The closed projection DAO shares 399 fixed statement shapes across 406
read sites. Each shape fixes the view, field order, casts, sort order,
limit and lock mode. Only immutable statement text and fixed limits
are cached. Another 265 shapes serve 271 keyed reads. UUIDs and UUID
arrays are bound per request. Execution takes ownership of the parameters
to avoid copying large arrays. Session claims, rows and transactions stay
request scoped.

The 48 reads that formerly bound the shared overflow limit directly use
`ROW_BOUND`. It includes one extra row so callers can reject oversized results
instead of reporting a partial total. The limit follows the key, if any, and
precedes the row lock. Request-specific pagination stays separate.

## Course publication by email

A newly published course assignment follows the same Rust publication path
for manual creation, publication of a draft and JSON import. A plan queues
the effect until its last operation. Preview, rollback and a job filled
during import produce no public announcement. The complete future schedule
must match the course and the claim deadline must still be open. The
publication reservation and notification inserts share the writer transaction.
The outbox consumes only fresh notification IDs in batches of up to 512.

Active lecturers and senior lecturers in the visible audience receive the
announcement regardless of topic, availability or language matches. Invitations,
company restrictions, blocks and channel preferences still apply. The native
`luminovia-notices` worker checks consent and visibility again and computes
the personal quote as the recipient. The subject uses the full job title,
including any course code in it. The body includes the description, period,
localized start and end times for up to 32 sessions, a count of additional
dates and the authorized job link. A single session uses the period alone.
Missing quotes are labelled as unavailable. Internal assignments omit the
quote. No customer budget or platform margin enters the message.

Delivery requires the native notices service, working SMTP configuration
and a confirmed recipient address. The outbox decouples delivery from
publication. A successful import does not certify SMTP delivery.

## Transaction-scoped writes

The shared insert DAO defines 98 single-row operations used at 101 sites.
Each declaration pairs a column with its value expression. The macro derives
both lists from those pairs. The function name identifies a static view.
A request can supply only the declared parameters. The actor comes from
the current database session. Course copies can omit a retry ID and job
drafts can omit a course run. Both cases bind a typed null. The caller
owns the transaction and decides how to handle a conflict. Prefer owned
arguments for already serialized commands, digests and timestamp strings
so they move directly into bound values. Keep typed arrays intact.

The takeover DAO chooses the profile or company view from the Rust target
enum. Its caller authorizes the operation before locking, compares the
expected flag and audits only a single changed row. The handover DAO
checks expiration at both lock and consumption using the storage clock.
This prevents a stale plan from authorizing a contact reassignment even
when the transaction began before expiry.

- Recorded catalogue offers use the same transaction identity for temporary
  staffing. Cleanup checks the current transaction without allocating a new ID.
- Direct assignment imports use `exchange/intake/staffing_dao.rs`.
  PostgreSQL supplies the transaction identity through `pg_current_xact_id`.
  This binds the temporary staffing record to the same transaction that
  accepts the job. The Rust caller removes the matching run and lecturer pair.
- Expertise changes use the existing scoped request path to decide when Rust
  handles withdrawal. Set both identifiers before deleting an unverified link.
  Withdraw only when one row changed, then clear both context values.
- Material drafts begin at revision one. Rust checks the next revision for
  overflow. The DAO compares the prior version on update and deletion.
  A missing returned version is a conflict, including on a stale retry.

## Where a change belongs

Start at the scoped transaction in `backend/src/invoice_repository`.
Obtain the actor and permissions on that transaction. Pass its connection
to the domain DAO. Keep input validation, status precedence, pricing,
eligibility and response shaping in Rust. Keep database permissions, keys,
constraints, atomic updates, locks and transaction isolation at the storage
boundary. A browser preview never grants access or authorizes a payment.

Use SeaQuery inside the Rust DAO and pass its bound arguments to SQLx
through `invoice_repository/builder.rs`. This preserves the caller's
transaction, session and row-level policies without introducing another
pool. SeaQuery builds statements. SQLx transports them. Neither validates
database schema changes at compile time. Keep identifiers and casts fixed
in the DAO, bind every external value, and never interpolate request data.
The shared adapter owns the one SQLx assertion for builder output. Review
custom functions, identifiers and expressions before expanding its use.

| Area | Data boundary | Rust responsibility |
| --- | --- | --- |
| Saved searches | `jobs/views/dao.rs` | Normalize filters, enforce the per-account limit, handle idempotent retries and compare versions |
| Discovery | `jobs/discovery/dao.rs` and `jobs/own/dao.rs` | Stream staffing status, capacity and schedules, rank offers, shape lecturer history |
| Assignment | `jobs/briefing/dao.rs`, `jobs/handoffs/dao.rs`, `jobs/dispatch/history/dao.rs` | Validate requests, handle transfers, group sessions and calculate budgets |
| Matching | `jobs/matching/dao.rs` and `jobs/picker/dao.rs` | Apply requirements, preferences and visibility rules |
| Training | `training/dao.rs` | Select permitted sections, retain company filters, apply payments and determine overdue invoices |
| Capacity | `training/capacity/dao.rs` | Merge availability, subtract absences and bookings, round the final weekly total |
| Readiness | `readiness/tasks/dao.rs` | Check repeated request payloads and audit changes |
| Academy | `academy/instructors/dao.rs` | Apply assignment policy and reject mismatched retries |
| Topic groups | `topics/groups_dao.rs` | Select the allowed candidate set for the course type |
| Changes | `jobs/changes/dao.rs` | Validate cursor inputs, check approvals and shape event history |
| Publication | `jobs/publish/dao.rs` | Validate publication windows, resolve guest status and compare replay receipts |
| Notifications | `notification_create/dao.rs` | Apply recipient policy and dispatch only inserted occurrences |
| Webhooks | `webhook_worker/dao.rs` | Recheck revocation and licence facts before signing |
| Preparation | `training/overview/dao.rs` and `training/readiness/dao.rs` | Rank the bounded page and evaluate checks |
| Scheduling | `training/operations/dao.rs` and `training/receipts/dao.rs` | Match slots and claims, aggregate coverage, compare acknowledgements |
| Delivery | `training/delivery_plan/dao.rs`, `training/delivery_view/dao.rs` and `training/venues_dao.rs` | Validate overrides, enforce version checks and resolve per-session details |
| Messaging | `messaging/changes/dao.rs` | Validate reactions and update history generation |
| Deletion | `deletion_review/roots_dao.rs` and `deletion_review/removal/dao.rs` | Keep review visibility separate from physical existence and fail closed on missing grants |

All nine training DAOs now build statements with SeaQuery. Shared paper lookups use the exam paper DAO. Its
readiness inputs and some delivery projections still return database rows.
The inventory test checks for direct SQLx execution calls in the training,
invoice records, work, workflow, progress, course readiness, recipient visibility, portfolio writes, series writes and coursework moderation modules and the nine jobs areas listed above. It caps dynamic SQL assertions by file. It runs in the standard
Cargo test suite. New operations must use DAO methods with bound values.
Keep business modules independent of SQL, including query strings.

Deletion checks reuse the validated primary-key columns in the current
catalogue snapshot. The access DAO checks all nonempty tables together
before external work and repeats the check before physical removal. It
rejects partial, unexpected and duplicate results. The execution allowlist
is separate from the preview registry. A payment remains ineligible for
physical deletion even when its preview is visible.

Outside these areas the boundaries cover individual operations. Other operations in the
same domains still issue queries directly. In particular the change page
and webhook adapters still expose PostgreSQL rows to their consumers.

## Scheduler, operator and signed writes

The maintenance and Academy binaries share the Rust SQLx binder with the
API. The scheduler locks up to 20 due jobs or course runs in due-time and
identifier order. It skips work held by other transactions and checks the
current plan again under the lock. The earliest session lookup orders by
the timestamp column before casting for transport. The comparison with
the deadline stays in Rust. Candidate reads use a UUID cursor with at most
100 people per page. Notification inserts keep conflict suppression.

The access guard covers publication, maintenance alerts, chat retention, Academy operator
commands, mail delivery and three consent modules. The following native
statements are still isolated for compatibility.

- The shared transaction DAO owns fixed table locks. Worker operations fail
  fast on conflicting writers. SeaQuery row locks cannot enforce this table-level exclusion.
- Academy uses an explicit READ COMMITTED write transaction so checks after
  lock waits observe concurrent commits. Read-only operations keep their
  repeatable snapshot. The session DAO reads the first entry in the ledger. These statements
  contain no user-supplied SQL. Deployment and database identity are checked
  before allowing administrative operations.
- The push key rotation, publication audit and offer status update, six mail delivery calls and
  thirteen consent writes retain exact statement identities checked by the
  installer. Replacing them requires changing the matching installer gates.
  Academy membership now shares generated statement signatures with the
  installer. Refresh reader permissions before switching the API. Existing
  signatures remain valid during the rollout.

## Review a checkout without Node

From the repository root run

```sh
cargo run --locked --manifest-path backend/Cargo.toml --example data_access_inventory > /tmp/luminovia-access.tsv
cargo run --locked --manifest-path backend/Cargo.toml --example data_access_inventory -- --repository > /tmp/luminovia-repository.tsv
cargo test --locked --manifest-path backend/Cargo.toml --example data_access_inventory
cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api
```

The tab-separated inventory lists occurrences in Rust sources under
`backend/src`. It counts explicit SQLx query prefixes, raw batch calls and
SQL safety assertions. These are textual review hints. They can include
comments and tests, miss aliases and generated code, and do not count
queries executed in production. Review the reader's view definitions
separately. A count of zero raw batch calls does not mean zero embedded SQL.

Run `cargo run --locked --example data_access_inventory -- --worklists`
from `backend` to see the six migration worklists. Each started with 466
markers. The baseline stays fixed in `examples/data_access_worklists.tsv`.
Rows are sorted by remaining count within each worklist. Each worklist
has a separate regression ceiling. A reduction in one cannot mask growth in
another. Individual files are also checked against their original baseline. Newly introduced
legacy files fail the audit until reviewed. A renamed file retains its
original worklist and baseline. Review completed paths before deleting them.

The inventory excludes Rust type references to `sqlx::query::Query`.
All 2,317 explicit SQLx query prefixes occur in 470 files named `dao.rs`
or ending in `_dao.rs`. The last column tracks the SQLx `query*_with`
family (2,314 calls including PostgreSQL fixture tests). The regression test rejects new sites outside DAOs,
direct executor batches, forwarded SQLx fetches in services, and increases above per-file exception limits.
The six historical worklists have ceilings of 0, 0, 1, 1, 1 and 0.

Three SQLx execution sites still require special handling. One in
`transaction_dao.rs` accepts a closed Rust enum for eight fixed table locks
and immediate constraint checking. This consolidates the nine statements at
one call site and preserves their PostgreSQL semantics. One baseline marker
from maintenance moved to the shared DAO in worklist 5. The remaining sites
are the dynamic deletion graph lock (validated numeric identifiers with a
second name/OID check after waiting) and mail snapshot import.

The Academy status DAO pairs each statement with its true PostgreSQL
subscript through SeaQuery and projects at most one element per version.
PostgreSQL 17 produced the same results as the former projection for all
nine comparison cases, including nonstandard lower bounds, NULLs, a
multidimensional array and a ledger entry with 10,000 statements.

Eleven SQLx transaction starts now use four Rust profiles in
`transaction_dao.rs`. Snapshot reads are repeatable and read-only. Deletion
previews need repeatable reads with write capability for locks. Operations
that check the latest state after waiting use read committed. Identity and
serializable writes use serializable isolation. Both direct and pooled
connections use the same definitions. A PostgreSQL fixture checks each
profile against conflicting session defaults and checks those defaults
again after commit and rollback.

Six offline evidence streams use the same snapshot profile. The auth
event provisioning script inherits the installation's write restrictions
while explicitly requesting read committed. All seven scripts stop on the
first error. The source guard rejects explicit isolation openers outside the
shared DAO in `backend/src`.

Worker role, search path, and timeout settings
are transaction-local bound values. The learning scanner locks 19 relations
sequentially to preserve permission checks after lock waits.

A PostgreSQL 17.12 fixture compared the original operational workspace write
with the bound DAO. The same role could insert through the workspace view
without a read grant. The workspace row, business activity and
`course.contact_changed` transition matched the original statement. The
published DAO uses the same query builder. The rollback fixture also checked
the original and bound enquiry projections under `FOR SHARE` and `FOR UPDATE`.

Install the reader rules before enabling the new DAO statements. Refresh
the forecast offer inputs, confirmed claims, active sessions, base and
staff session views together. Open internal prices require gross access.
The legacy finance schedule fallback is restricted to confirmed claims
without any assignment history, release events or emergency days. This
does not create sessions, enable invoicing or change teaching access.
The installer
accepts the previous and current signatures during rollout, including both
journal rules for class dispatch defaults and the organisation time-zone rule.

| Group | Builder calls | Other SQLx calls |
| --- | ---: | ---: |
| Fourteen additional DAOs for analytics, integration, planning, learning files, jobs and wiki links | 45 | 0 |
| Sixteen additional scoped domain DAOs for catalogue, messaging, planner, materials and assignments | 73 | 0 |
| Catalogue, assessments, attendance, mail, planner and staff service changes | 46 | 0 |
| Identity, coursework, deletion, calendar corrections, file lifecycle, releases and worker changes | 47 | 0 |
| Takeover exemptions, transfer waiting list, handover plans, planner series, budgets and launch expiry | 10 | 0 |
| Course announcements, delivery queue, inbox schedule and subscriber reads | 8 | 0 |
| Deletion confirmation and scoped document versions | 7 | 0 |
| Scoped updates and deletes (84 fixed shapes) | 1 | 0 |
| Release ownership, removal, workspace and framework changes | 4 | 0 |
| Shared single-row inserts | 1 | 0 |
| Catalogue directory, enquiries, availability and subscription reads | 8 | 0 |
| Subject, expertise, assignment release, staffing and material draft DAOs | 9 | 0 |
| Room, class note, deletion, planner slots, certificate and material review lookups | 7 | 0 |
| Closed scoped projections | 9 | 0 |
| Role, transport, address and learning pin lookups | 6 | 0 |
| All jobs DAOs including change listing, detail, revision and appeal writes | 217 | 0 |
| Replacement marketplace and signed offer transitions | 18 | 0 |
| Coursework moderation | 13 | 0 |
| Portfolio writes and evidence | 20 | 0 |
| Support change facts, alerts and receipts | 13 | 0 |
| Knowledge permissions, topics, related courses and qualifications | 12 | 0 |
| Series approvals, revocations, corrections and repayments | 16 | 0 |
| Notification recipient facts and snapshot | 6 | 1 |
| Catalogue, job and preference reads including appeal history | 42 | 0 |
| Topic ownership, groups and invitations | 38 | 0 |
| Coursework actions and question bank | 24 | 0 |
| SCORM and H5P packages | 10 | 0 |
| Company receivable intake | 12 | 0 |
| Nine training DAOs | 29 | 0 |
| Shared exam paper DAO | 3 | 0 |
| Course readiness DAOs | 68 | 0 |
| Work, workflow, templates and signed workflow writes | 23 | 0 |
| Progress, completion policy, statistics, status and closeout | 34 | 0 |
| Shared journal DAO | 2 | 0 |
| Saved chat archives and draft receipts | 9 | 0 |
| Academy support topic facts and bulletin acknowledgment | 4 | 0 |
| Invoice records and payment timeline | 6 | 0 |
| Removal scope and preflight checks | 4 | 1 |
| Commission and earnings | 10 | 0 |
| Academy including roles, courses, reporting and seats | 89 | 30 |
| Session, invoice overview and transaction context (includes fixture) | 15 | 0 |
| Notice policy and consent effects | 9 | 0 |
| Commerce queue and recorded orders | 4 | 0 |
| Submission and payment locking | 7 | 0 |
| Notification creation and outbox batch | 10 | 0 |
| Single-column projections and locks | 4 | 0 |
| Identity, installation and access files | 14 | 0 |
| Academy capacity, profile and uploads | 44 | 0 |
| Accounting access, search, notes, approval, invoice browser and claims | 13 | 0 |
| Accounting evidence, expenses, exports, journal, payments and register (excluding three payment calls above) | 56 | 0 |

Topic membership provenance is computed in Rust and written in one batch.
Membership and invitation authorization continue to use the transaction's
scoped views. Quiz assembly locks sources in key order and restores each
versioned question to its original position in Rust. Receipt approval locks
the review, reserves the submitted claims together and checks the expected
version before releasing them.

Replacement creation, cancellation and completion register three distinct
writer statements with the reader installer. The same builder constructs
the fingerprint and binds the live request. Closing an offer requires both
the open state and the expected version. The activity insert consumes only
the affected row, so a failed compare-and-set emits no event.

Portfolio writes lock the entry before reading the newest revision and
its contents in one ordered lookup. Archiving revokes active shares.
Deletion removes revision content and marks the existing opaque entry as
deleted. Support throttling loads only the timestamp at the threshold and
Rust evaluates the time window. Signed support changes, taxonomy mutations
and series fact reads still need conversion.

Accounting executes all its SQLx calls through builders. Seven statements
also record activity within the mutation. Unchanged rows still count toward
the expected match count. An update of just the delivery timestamp does
not generate a new event. The installer uses the same invoice line update
for its active-item guard. Commission and earnings share transaction-local
UTC configuration and sign their revision projections from the runtime
builders. Paired arrays preserve missing revisions at their original offsets.

The journal reads only authorized ledgers in one bounded statement. Rust
applies the 5,000-entry cap, handles reversal dates and aggregates exact
minor units. Register evidence is restricted to page keys and the shared
link budget includes references from already issued invoices.

The delivery evidence DAO generates the reader signature for
`evidence_invoice_items` from the exact same bound projection as the
runtime. Refresh this grant before updating the service. Keeping the old
signature can make links appear missing even when an invoice exists.

The row DAO provides 505 fixed projections for 563 call sites. Its four
execution methods cover optional, required and multi-row reads plus
draining lock queries without allocating a row vector. Each projection
fixes its source, predicate, order and lock mode. A scoped lookup takes
a UUID argument, with no public constructor for an unfiltered variant.
The reader installer takes the exact claim-rule window and job-lock
statements from the same projections the backend executes. Both gates also
accept the previous statement text during rollout. Refresh the reader
before updating the backend.
The six remaining Academy profile calls use existing activity or audit
statements. Change these together with their installer grants.

The access DAO checks the authenticated role and actor, then reads roles,
permissions and installation metadata in one snapshot. Both invoice and
payment tables must have active row security. The separate Academy support
probe retains its own scoped identity check.

The two notification DAOs cover 23 producer variants and queue email
and push from the same materialized occurrence set. A refresh uses
the prior statement snapshot so existing rows stay with their update
hook. The native insert context still checks the installation edition
and authenticated role before any trigger exception is enabled. Separate
preference and delivery modules still contain direct calls. Calendar
notice edge reads use the same builder to produce both the runtime query
and its installer fingerprint. Refresh the reader plan with the matching
release before enabling this build.

The session DAO starts each transaction at the required isolation level
in one round trip. It checks login capabilities through the builder and retains
a transaction-local authenticated role. The inventory counts SQLx query calls, so it excludes the
three fixed transaction opening commands. The context DAO binds marker
values, restores nested request paths and keeps advisory lock keys
compatible with the previous release. The fixture checks contention
from a second connection and transaction-local marker cleanup.

Academy management, setup, instructor workflows, membership, course
changes and chat retain 27 activity or audit calls tied to the installer.
Three cursor commands stream chat participants in bounded batches.
The offline seat inventory uses a typed builder to stream a single
materialized snapshot for licence, account and reservation facts. The shared Academy DAO uses
a closed set of relations for publication and instructor chat. A missing
target denies access even if the remaining markers are empty.

Support replies and internal notes use one bound statement to write the
message and its business activity. The reader installer registers the current
statement from that builder alongside the previous exact signature. Refresh
the reader before updating the backend. Announcement creation uses the same atomic
write and journal pattern. The plan accepts the previous and current
announcement statements so the reader can be updated first. Course import uses the
same atomic journal pattern for template creation and the transition from
published to filled. The reader retains both statement versions. Its
single-position capacity gate also registers both import job statements. New
support tickets also insert their journal event atomically. The reader
also retains the previous ticket creation and version update statements. The
version update and journal reject stale versions together. Class creation
and catalogue template copies also record their journal entries in the same
statement, with both signatures in the reader plan for rollout.

All 217 explicit SQLx calls under jobs use bound statements. The installer
pins the linked activity statements. Matching, publication, lifecycle and
replanning revisions use the same bound builder for execution and registration.
Install updated reader rules before activating the API and workers. Refresh
the maintenance audit guards for the new activity clearance signature.

Two fixed PostgreSQL table locks moved with their original baseline entries
into the catalogue knowledge and audit DAOs. SeaQuery row locks cannot
serialize concurrent insertions into an empty table. The guard checks each
exact table name and lock mode. No request parameter enters either command.

Schedule webhook delivery uses one batch of parallel arrays. The final
recipient view rechecks permissions. Repeated deliveries under the same
event key are ignored by the unique constraint. File search compares the
same UTF-8 bytes and UUID in the cursor and sort order. Target search uses
the PostgreSQL default escape character for bound literal patterns.

Invoice history decodes each record once. Its page cursor orders by descending
creation time and ascending ID. The payment timeline requires a visible parent
and checks ownership or finance permission in one round trip. Reversed payments
stay visible on the timeline and are excluded from receipt totals.

Removal checks combine the login privilege checks and trigger definitions in
one catalogue snapshot. The dedicated login keeps its own role. The session
DAO supplies the transaction opening mode. Eight transaction settings use one
bound context call. The fixed immediate-constraint command in the policy DAO
uses SQLx directly because SeaQuery does not model this transaction control.
It makes any deferred constraint failure visible before the storage handoff.
Refresh the reader before rolling out the API and workers. Confirmation,
completion and contact handoff share their generated audit signatures with
the installer. The three prior digests remain accepted during rollout.
Each review writes its audit row and the journal entry for supported kinds
in a single statement. The document selector uses the login-scoped target,
the uploading owner and the acknowledgement check even in nested scopes.
The policy DAO reads the worker role, storage permissions, FK definition,
trigger bodies, role policies and view definitions. The fingerprint retains
PostgreSQL signature order for functions and uses byte order in Rust for the
other sections to match the previous C collation. The policy's JSON array
serialization remains a catalogue compatibility requirement. It preserves
the exact bytes used by installed policy digests. Reader inspection runs
inside a read-only repeatable-read transaction. Dynamic reviewed selectors
and some legacy activity journals still need migration.

The capacity DAO shares five statement signatures with the reader.
Commission and price edits require the previous terms version. Batched
policy updates and retained teacher counts bind equal-length key and value
arrays. The reader accepts the prior and current signatures during rollout.
A textual scan cannot certify the origin of every builder expression,
coverage of aliased calls or the behavior of installed views and functions.

The removal DAO validates the numeric view suffix and binds an array of
reviewed keys. It breaks document version cycles, retries only foreign key
violations in SQLx savepoints and checks the base relation afterwards.
The catalogue DAO pairs foreign key columns by their declared array
position. Its PostgreSQL array expansion and the removal DAO's record key
representation are storage metadata operations. Neither determines which
resources the caller can delete. The selection DAO shares record capture, manifest reads, document
retention checks and foreign-key checks across preview and execution. A
nullable condition cannot establish ownership in a confirmed removal.
Independent query arms keep their own overflow sentinels. An existing
invoice or contract protects the document even with a matching scope.

Deletion key filters retain the canonical review text, including duplicate
entries and their original order. `deletion_review/key_filter.rs` recognizes
complete UUID equalities and UUID sets on a closed list of columns.
The same representation covers the child alias and the parent alias used
in foreign-key checks. Repeated alternatives on one column use one bound
array. The revenue ledger requires both job identity and membership of
the claim in the reviewed set. Course-wide rules check both sets independently.
When multiple jobs are merged, each job retains its own claim set. A balanced
OR tree keeps the expression depth logarithmic. A replacement must have both
endpoints in scope. Empty sets match no rows. The caller still
applies its own role, retention and coverage conditions.

The course selector constructs subqueries for session deliveries, material
revisions and evaluation revisions. It also checks the material category
on course resources. Only exact, complete fingerprints qualify. The fixed
category literal preserves PostgreSQL's resolution of the column type.
The run UUID is bound separately. Removed materials remain in scope,
while reports and resources from another course stay out.

The chat selector resolves message, reply request and reply links through
the reviewed room's messages. For a reply, either endpoint may match. Both
branches must refer to the same room and outer alias. Keeping membership
as a subquery preserves unknown results for missing keys under negation.
Room and active-state guards remain outside that disjunction.
The archive selector loads room and message keys independently. Draft
imports follow their first message. Archive links qualify through a
visible archive in the selected room or through a selected message.
A direct message review checks both reply endpoints against the same
message. A grouped list of submission versions binds a single UUID array
while keeping the original review order and duplicates.

The document selector checks version ownership for avatars, submitted
files and file links. All versions of the selected document qualify.
The academic selector also handles grouped document keys, selected run
and job IDs, and frozen UUID sets. Each projected key must match a visible
parent row. Course assignments join through their run. An attempt can match
an assignment or an independently selected file version. Reviews and feedback
follow the resulting attempts. The notification kind is checked separately.
A course alone does not establish ownership of an uploaded document.
Unsupported parent conditions retain the full compatibility path.

Frozen UUID and composite primary keys are bound as arrays. Composite keys
retain the database's record spelling and column order. Each foreign-key
check evaluates the parent filter in its own subquery, projecting only the
referenced columns. This avoids rewriting quoted key values like `x.notes`
when joining parent and child. Every column pair must match. Child coverage
and the existing treatment of unknown values remain specific to each mode.

Lifecycle requests use separate JSON key sets for jobs and claims. Only the
UUID result column can match either set. A merged selection still uses at
most three bound arrays. Replacement requests check the result ID or the
offer recorded in the payload. JSON values remain case-sensitive text.
The appeal selector checks the job through its claims. The notice and
delivery selectors additionally require the assignment removal appeal
kind.

Job notification groups retain the resource ID set for each kind. Nine
rule shapes cover published offers, matching, chat, claims, reminders,
withdrawals, substitutions, replacements and submitted invoices.
The receipt query matches a notice, organisation, client request or claim
through a separate subquery for each origin. A matching receipt can add a
notification and an email entry. It does not by itself add a push entry.
The typed path accepts a complete group only. An unknown arm, an additional
guard or a group nested beyond the parser limit leaves the full expression
for the compatibility adapter. The parser never executes a saved digest.

One transitional selector adapter remains in `deletion_review/selector_dao.rs`
for mixed columns, nested queries, JSON and other complex rules.
It consumes only scope predicates reconstructed by Rust. Previously saved
plan text must never be executed. The adapter binds UUIDs and key arrays,
including PostgreSQL composite keys with quoted punctuation. It retains
fixed enum labels and JSON keys and uses a single SeaQuery custom expression
for the existing predicate grammar. The review digest depends on this
grammar, so replacing it requires preserving the canonical representation
independently of the execution builder. The selector has no database handle.

The dedicated chat-key pool checks both directions of membership, unsafe
login capabilities, absence of Vault access and access to the key projection.
It sets read-only mode and the two-second timeout on the accepted session.
A connection with unexpected settings is discarded.

Refresh both reader rules and identity worker together for the new event
signatures. The course series, slot, attendance, Academy and reservation
adapters share their statement definitions with their corresponding guards.
The prior signatures remain recognized for in-flight operations.
The installer retains nine SHA-256 fingerprints from `5690dec` for calendar
assignments, exam settings and programme edits. Each fingerprint is scoped
to one resource kind. Only the prior step insertion also participates in the
curriculum identity guard. Retire these pins once older writers have drained.

The plan preview runs in a nested SQLx transaction. Rollback discards all
writes and queued publication events. Only the apply path can flush an
announcement. Operation replay rechecks the actor, request, resource kind,
target and operation ID. Physical deletion checks use the base relation even
when a restricted view supplies the preview. Company draft removal excludes
started sessions, attendance, curriculum links and readiness records.

The workspace projection DAO builds separate queries for summaries and full
details. Refresh the reader before enabling updated writers for corrections,
catalogue entries, jobs, imports, team discussions and course templates.
Older fingerprints in the installer keep the previous release compatible.
The mail transport DAO calls Supabase Vault to rotate an encrypted secret.
This is a storage operation restricted to that adapter. It never writes
plaintext to the activity journal.

The shared forecast DAO reads revision sources from a fixed allowlist.
Chat deletion compares the expected version before writing the new version.
Calendar reads, learning packages, file access, preferences, contact
qualification checks and webhook claims use parameterized builders.
The separate binary checks cover maintenance and calendar adapters.

Eleven readiness writes and five workflow writes share their generated statements
with the installer. The previous four state statements are used only to compare an existing
trigger with its exact previous definition during upgrade. The active event
gate admits the new statements. Accounting and readiness share the activity
writer so the mutation and event use one statement.

The work DAO shares one task projection between the listing, editing,
closeout and workflow paths. Closeout detail deliberately excludes escalation
descriptions. Draft selection reserves space for editable offers in a single
bounded read, then Rust sorts that page chronologically. A list never includes
a full payload. Detail only returns one for an editable draft in the exact
requested course scope. A missing course ID selects unlinked drafts only.

Progress streams session end times to Rust using the SQLx stream interface
from futures-core, already in the dependency graph. The same microsecond
cutoff applies to attendance and ratings. Attendance includes sessions ending
at the cutoff. Ratings require every session to have ended earlier and at least
one session to exist. Policy and subject views share a projection. The review
lookup streams keys and reads only the winning revision through the same
two bound statements signed by the installer.

Course readiness now uses a closed set of batch sources. The teaching
DAO limits each owner’s page separately and streams excess rows. The
confirmation DAO checks schedule and access changes on conflict. Advisory
locks and transaction-local settings still use PostgreSQL primitives.
The shared journal DAO produces 122 distinct statements. The 49 generic
routes bind action, optional resource and details. The other 73 have
producer-specific arguments. Fixed actions are part of the signed text.
Only the Academy branding command can populate changed fields. Batch
archive keys and payloads are projected together in their input order.
The activity and its optional journal event use the caller’s transaction.
Runtime and installer derive the exact signed statement from the same
builder. A change to its generated text requires refreshing the grants.

### Staff reporting and public access

Staff reports use one permission-checked transaction. The staff DAO filters by
lecturer and period, including payments linked to period invoices. Rust selects
the applicable fee and platform revisions separately. The DAO binds a batch
of claim IDs and the two corresponding revision lists. Missing revisions are
distinct from revision zero. A missing selected term fails the report through
the expected row-count check. The installer uses the same builders for its
four revision allowlists.

Public installation, branding and PWA reads share the read-only session
setup and verify the anonymous identity inside that transaction. Only the
branding GET route switches the request method. The icon query selects one
of three fixed columns. Favourites resolve labels only through currently
visible targets and check the full account limit under an actor lock.

Course imports, releases, catalogue changes, planner blocks and notification
preferences use additional bound DAOs. The reader retains the exact earlier
topic and template lock lookups because deployed views compare their text
directly. Current lookups come from the corresponding Rust builders.

The reader recognizes 21 retired writes from `ff39f5a` by SHA-256. These
cover 14 taxonomy operations, five capacity changes, one integration
enrolment and one avatar version. Only their original hooks accept these
pins. The taxonomy installer adds current DAO signatures separately and
keeps the previous ordering. The old avatar, enrolment and taxonomy SQL
modules have been removed. This change does not drop installed triggers.

### Job discovery, offer changes and course duplication

All 27 discovery projections and 18 lifecycle and duplication commands now
use typed builders. Course duplication grants do not authorize a job status
change. The duplicate target must be unpublished. A new linked offer must
be a draft created by the current actor. Reopening notices are restricted
to the cancelled lecturer and the matching job.

Local PostgreSQL 17 fixtures compared 48 views including companions with
7c3061a. Both writer configurations retained grants, columns, types, view
options and row multisets across 24 scenarios. Authenticated draft creation
and updates were checked separately with a substituted local writer login.
The revision views restrict access to exact DAO statements. Running all
three bound statements under the authenticated role on both definitions
preserved explicit zero, numeric internal fees and the agreed amount when
no internal fee was present. Modified statements did not disclose fees.

### Analytics, reconciliation and expenses

The installer uses SeaQuery for 13 analytics, 16 statement/reconciliation
and five expense read models. Nine expense command definitions and their
journal view use the same typed predicates. The actor gate requires an
operational internal installation. Gross visibility, personal fees and
platform margin remain separate. A staff reviewer cannot approve their
own expense. Receipt reservations require a clean scan, matching digest
and ownership, and exclude documents under deletion or storage fences.

Local PostgreSQL 17 fixtures compared the previous and current installer
output with and without a writer. Column order, types, view options and
grants matched for all 44 views. Twenty read contexts covered personal,
membership, jobs, finance and gross access, released sessions and disabled
actors. Separate writes under the authenticated role with a local writer
login checked ownership, review mode, route restrictions, audit linkage
and receipt binding. These checks cover synthetic data only.

### JSON course planning

The catalogue, preferences and batch installer now build eight projections
and 34 command definitions with SeaQuery. The role check for entering the
planner is shared. Recording an assignment or an import receipt retains
the more restrictive management and course permissions. Draft receipts
can refer to an unowned template and run when the selected company is
absent. A recorded job still requires the selected company and job.
An explicit zero platform override counts as a configured price.

Local PostgreSQL 17 checks compared 47 generated views against `b92a584`
including the supporting journal and activity views, with and without a
writer. Forty scenarios varied role, grant, edition, request, company and
route. Authenticated writes covered mismatched owners and request keys,
drafts, internal assignments and attempts to change the personal fee.
The fixture distinguished a missing run from an intact previous import.
This verifies read and write boundaries on synthetic data only.

### Course tools, learning and operational plans

Sixteen planning projections and twelve lock or write definitions use
SeaQuery. Staff selection checks active assignments, visibility and
teaching roles. For admins, any assigned role may supply the jobs grant.
Outline files require matching ownership, a clean version and a valid
lowercase SHA-256 digest. Class links and contact notes remain restricted
to the corresponding lock views. Exam and quiz facts are editor-scoped.

Local PostgreSQL 17 fixtures compared all 28 definitions with `ccf5d37`
in both writer configurations. Forty cases varied role, grant, edition,
course, document and assessment state. Authenticated checks covered private
workflows, mismatched creators, secondary roles, malformed digests and
restricted contacts. No installed data was involved.

### Shared worker installation guards

The maintenance binary builds access checks for retention, course alerts,
publication and local push setup through a shared SeaQuery module. Auth
event installation and runtime checks share the role restrictions, trigger
fingerprint and retired clear-function check. Only scheduled workers
require the cron database. The push operator remains socket-only. These
are print-only provisioning commands. They never enable a live timer.

Local PostgreSQL 17 checks compared 32c537c with the new definitions.
All 37 views in the retention, core alert, auth event and push fixture
accepted replacement with matching grants and signature pins. Across
455 reads, the old and new results matched. Four alert writes exercised
a valid staff notice and rejection of an inactive recipient, incorrect
deadline and incorrect stage. The publication fixture separately matched
560 reads. Reader output stayed byte-identical after sharing the exam
builders. The scanner flags 30 candidate statements across these worker
provisioning modules, down from 79. It includes DDL and trigger text.

The operator tests covered inherited roles, memberships in both directions,
role creation, replication, login and RLS bypass flags. The positive cron
catalogue case used a fixture extension name. Auth identity tests used
a fixture trigger digest. Neither substitutes for checking the installed
pg_cron extension, trigger body, effective privileges or queue ownership
on KVM 1. The installer retains transaction control, DDL, grants, the
auth handoff and server-enforced row and time limits.

### Typed publication scheduler

The maintenance binary builds all 36 publication views from SeaQuery
statements. The installer accepts a typed query and a fixed grant profile.
The job installer and the paused refresh share one dependency order for
13 views. Refresh drops those views in reverse order with RESTRICT. It
leaves the schedule, credentials and existing course views intact.

Local PostgreSQL 17 checks compared the definitions emitted by f512d93
with the replacement. All 36 views accepted CREATE OR REPLACE with
matching grants. Twenty scenarios across 28 readable views gave 560
matching results, excluding the moving observation clock. Both versions
accepted nine authorized writes and rejected nine invalid ones. Cases
included legacy cron detection, a disabled scheduler, academy licensing,
MFA, pending password setup, recursive assignment cycles, blocked organisations
and overlapping versus adjacent slots. The test used isolated fixture
tables and a restricted scheduler login. It did not activate a live timer.

Database-side access checks still enforce the selected installation,
transaction locks and allowed state changes. Publishing decisions and
delivery are separate Rust worker operations. Provisioning DDL, role
preconditions and audit triggers remain separate review items.

### Typed deletion index and activity

The Reader accepts only builder-backed projections. The installer creates
the login gate first and reserves its name for both reads and commands.
The former string-based command entry point has been removed. The activity
writer checks the actor, authenticated role, trigger depth and exact
statement signature. The installed trigger definitions remain unchanged.

On local PostgreSQL 17, an upgrade from 3d50ee2 matched 97 deletion
queries across resource, operation and status routes. The fixture covered
company membership, account rank, private messages, retained course data,
inactive accounts and edition restrictions. The internal course candidate
view still has no direct grant to authenticated users. PostgreSQL decoded
the same 49 approved activity statements in each profile. Apart from the
three deletion views and the activity writer, both installer outputs were
byte-identical to their respective baselines. This check covers the
Reader registration paths only. Technical DDL, trigger bodies and other
application access paths require separate review.

### Typed coursework, exams and support

Coursework, assessment, exam, grading and assistance register 77 reads
and 24 command groups through typed SeaQuery builders. The PostgreSQL 17
JSON_TABLE expansion preserves array positions with ordinality. Companies
can see published results without submission filenames or version IDs.
Exam scheduling, time allowances, grade changes and PDF sharing retain
separate permissions.

An isolated PostgreSQL 17 upgrade from 1bded7c compared 209 definitions
and their grants, including 1,618 column attributes. Across 184 readable
views and 27 request contexts, 4,968 comparisons matched. Both versions
also passed 36 targeted access cases and 14 allowed and 14 denied writes.
The upgrade caught a missing team_title alias before release. Refresh
the Reader views during deployment and verify production separately.

### Typed pathways, workspace and participants

These three reader modules use typed builders for 92 more projections
and 15 groups of commands. The invitation acceptance path takes both
actor and target from the verified learner. A pending invitation stays
visible during the licence grace period. Membership writes require a
writable installation. Hidden company files retain management controls
without exposing the version identifier or digest.

The old quiz scoring guard expected a hand-written projection. SQLx now
sends the typed projection with quoted identifiers and an explicit cast.
The reader compares the statement digest with the signature produced by
the scoring DAO. Install the matching reader definitions on PostgreSQL 17
with the application. The prompt expansion uses JSON_TABLE with
ordinality. Learners see only their drawn prompts and no answer keys
or question bank identifiers. The scoring query is private to the backend.

Local PostgreSQL 17 comparisons against caec6bf covered 197 definitions,
including their grants and column layout, and 2,816 matching results from
176 readable views across 16 routes. Each version passed 17 permitted and
17 denied writes and 28 targeted checks. A separate test sent the actual
scoring statement. The old guard returned no rows. The new guard returned
the published quiz for the enrolled learner and denied modified statements,
unpublished quizzes, removed enrolments and inactive premium access.
The staff and learner prompt checks used the bound draw query. These
fixtures exercise reader behaviour independently of production data.

### Typed Academy reader

The Academy, profile and upload modules now construct 47 additional
views and 21 command groups with SeaQuery. The existing seat and exam
candidate builders remain in place. Upload status allows an optional
session or room filter. Retries and writes require an exact match,
including nulls, on both dimensions. The retry projection discloses a
storage path only for an owned, unfenced document and matching intake.

Local PostgreSQL 17 fixtures compared the previous reader at 0415d94
with the new definitions. The generated Academy views had matching
column names, order, types and grants. Across 41 routes, 129 readable
views returned 5,289 matching results. Both versions passed 11 allowed
and 11 rejected writes and 16 additional cases covering uploader,
release, membership, exam audience, premium and licence checks.

The exact staffing query returned eight boundaries in a fixture with
one course interval and three overlapping commitments. Only the lesson
start carried a timestamp. An adjacent event and a zero-length event
contributed no boundaries. A direct read and a modified query disclosed
no private boundaries. This comparison used synthetic data on an
isolated server. Deployment still requires applying the reader definitions.

### Typed learning packages and LTI

The four reader modules for packages, uploads, LTI placements and launches
use typed builders for 27 views and 66 command targets. A missing Auth
sessions table still results in a zero-row session view. The separately
privileged xAPI identity installer retains its role checks and technical
DDL. This change does not grant access to the identity key.

The old xAPI statement guard compared the wire query with a stale string.
The current SQLx projection uses quoted identifiers and a bound limit.
The reader now pins the digest of that very projection. The view and
the attempt selection each cap output at 2,001 rows. Rust rejects more
than 2,000 events. The answer expansion uses PostgreSQL 17 JSON_TABLE
with ordinality. Deploy the matching reader definitions on PostgreSQL 17
before relying on the export. An application binary alone cannot update
existing view definitions.

Local PostgreSQL 17 checks compared 2,528 results over 32 routes,
409 additional access cases and 46 writes per version against 8e15731.
The column shapes and grants matched. The actual bound DAO query returned
no rows on the old guard. With the new guard, all eight event types matched
the old approved export. A modified query, missing membership, lack of
management rights and disabled premium access produced no events. Additional
cases covered reordered, short, nullable and zero-based quiz draws and
the server-side cap with a higher bound supplied by the caller.

### Typed portal and order access

The reader uses SeaQuery for 39 projections and 28 command targets in
integrations, people, customer requests and management controls. A second
group covers the deletion actor, sign-in, installation, catalogue targets,
course visibility, order receipts and assignment changes. It adds six
typed projections and 44 command targets. Both former no-op command
registrations were removed. The role checks share the reader scope.

Local PostgreSQL 17 comparisons against 8b86fb5 covered 12,444 results
in the first group and 4,510 in the second. Both versions passed 30 write
checks, including denied requests, webhook scope and archive updates.
The tests used synthetic data. They do not prove installed permissions
or live delivery.

### Typed notification and publication checks

SeaQuery builds the scope for six notification targets, the published
job projection and the recipient check for publication notices. The
17 source mappings share one builder. Static column projections, trigger
installation and signature checks remain in the reader.

On local PostgreSQL 17 the grants and 180 results across six readable
views matched d68043d. Each version passed six write checks covering
email state, push subscription generation and the selected publication
recipient tuple. Tests used savepoints and local outboxes only.

### Typed import receipts and course offer mail

Company imports use two projections and eight command targets scoped to
the current company. Eight mail command targets check the publication,
recipients, and delivery preferences. Chat writes and offer notifications
share a transaction check that covers writes made inside savepoints.

On PostgreSQL 17, 672 results matched eee9f1a across fourteen readable
views, sixteen scenarios and three routes. Grants matched. Each build
passed 27 write checks including cross-company receipts, disabled
notifications and malformed or unconfirmed addresses. The mail checks
stop at the local outbox and never contact a provider.

### Typed account management and invitation reservations

Twelve projections and twenty command targets now use SeaQuery. The
reservation and retry handlers share the permission checks used to
read invitation history. Staff changes retain the selected organisation
and account, including restrictions for management acting on admins.

PostgreSQL 17 matched 4,680 local results against ce89390 across 30
readable views, 13 scenarios and twelve routes. Grants matched. Each
build passed 25 write checks, including invalid actor, address, key,
organisation and role combinations.

### Typed branding, enquiry and qualification access

The Rust reader builds 19 projections and 20 command targets for public
branding, scanned icons, website enquiries and personal qualification
exports. The logo and icon readers share the publisher's edition check.
Six administration journal projections use typed selectors, with a
shared digest predicate for service commands. The installer still
renders technical DDL, trigger guards and legacy source descriptors.

Local PostgreSQL 17 matched 4,620 results against c349e06 across 35
readable views, 12 scenarios and eleven routes. Both builds passed 14
write checks including rejection of an unsigned journal insert. All
452 action labels matched. This does not verify installed trigger state.

### Typed enrolments, invitations and upload reservations

SeaQuery builds 33 additional projections and 33 write targets.
The existing typed welcome file projection remains in place. Enrolment
updates pin both the person and the course. Replies require an active
invitation for the current event revision. Reservation access distinguishes
personal files, course chat, support, contracts and financial documents.

On PostgreSQL 17, 7,320 results matched 27e09f0 across 61 distinct readable
views, 15 scenarios and eight routes. Grants matched. Both builds passed
23 write checks. The invitations test inspects generated view DDL and
accounts for a scanner finding.

### Typed course editor, classes and series

SeaQuery builds 26 projections and 37 write targets. Company authors
can edit their own uncommitted drafts. A linked job blocks direct run
edits even for managers. Directory visibility and series access use
separate edition and membership rules. Series revisions check the
anchor and actor. Copy operations retain the existing column order.

Local PostgreSQL 17 matched 7,290 results against 458c077 across
54 readable views, 15 scenarios and nine routes. Grants matched and
both builds passed 26 write checks covering class notes, exams, run
edits, series changes, class assignments and copied tasks.

### Typed course library, teaching comments and task workflows

SeaQuery now builds 22 catalogue, seven comment and four workflow
projections and 36 command targets. Editing or withdrawing a comment
derives its target from the stored comment. Template access reuses the
knowledge reader's organisation check. Teaching permits recheck the slot,
lecturer, times and zone against current assignments. The existing typed
outline reader retains file restrictions.

On PostgreSQL 17, 14,640 results matched 3cace67 across 61 readable views,
15 scenarios and 16 routes. Each build passed 22 write checks and seven
additional template visibility cases. Each of 25 separately populated
dependency groups blocked reassignment of an otherwise movable course.
The local fixture exercised metadata access without fetching file bytes.

### Typed wiki, knowledge and forum access

SeaQuery builds 24 views and 33 command targets. Wiki readers and editors
resolve attachments against the selected published or draft revision.
Topics, course links and training history retain organisation and module
scope. Archived threads can disappear while reports remain visible to
their authors and moderators. Subscription notifications match the
selected thread and exclude the posting account.

PostgreSQL 17 matched 10,560 local results against d004142 across 44
readable views, 15 scenarios and 16 routes. Grants and revocations matched
including activity and journal companions. Both builds passed 21 write
checks covering replies, recipients, draft attachments, publishing,
categories, module scope and forum audit actions. These synthetic checks
did not retrieve files or deliver notifications.

### Typed delivery evidence and staff operations

SeaQuery builds six evidence views, eight timesheet and favourite views
and 32 command targets including mail tests and token metering. Company
members see the latest confirmed submission without private notes or
correction reasons. Timesheet writes pair the lecturer with the selected
session. Token lookup compares the supplied digest without projecting it.

Local PostgreSQL 17 matched 7,605 results against c40ccf3 across 39
readable views, 15 scenarios and 13 routes. Both builds passed 17 write
checks and four additional invoice checks using the exact registered
query with a bound claim array. The owner and finance reviewer received
the expected invoice row. Company membership and a disabled reader did
not grant access. The fixture used synthetic accounts and no mail provider.

### Typed agreement access and unified search

SeaQuery builds eight contract views, five command targets and eleven
search views. Personal and company documents share the removal and storage
checks. Company evidence also checks pending organisation removal. Search
projects customer names only after disclosure and distinguishes published
wiki revisions from editor drafts. Archived runs can establish organisation
visibility without appearing as course hits.

Local PostgreSQL 17 matched 1,026 results against 9271d73 across 19 readable
views, 18 scenarios and three routes. Grants and revocations matched,
including the two internal views and the journal companions. Sixteen write
checks per build exercised review, registration, recipient matching and
audit restrictions. The fixture did not fetch PDF bytes or send notices.

### Typed profiles, qualifications and preferences

SeaQuery builds 13 directory and profile views, five qualification views,
six preference views and 18 command targets. The private certificate
picker is scoped to the owner. Shared proof requires a current evidence
link, matching owner, topic and hash, a clean document version and no
withdrawal. Management availability requires explicit sharing and omits
personal notes. The account projection keeps email tied to the caller.

PostgreSQL 17 matched 8,112 results against 2d0ad70 across 39 readable
views, 13 routes and 16 scenarios. Grant and revoke statements matched
including the journal companions. Sixteen write checks per build covered
certificate ownership, verification privileges, guest and participant
access, profile edits and calendar ownership. These local fixture checks
do not establish production delivery or access on KVM 1.

### Typed change requests and organisation access

SeaQuery builds 17 assignment change views, 16 organisation views and
26 command targets across staff changes, customer proposals and organisation
administration. Both schedule readers use the same projections for LMS
facts and nullable request metadata. Course occupancy returns at most 21
job tokens per offer. Retained LMS facts preserve multiplicity without
returning message text. Customer submissions correlate the claim, lecturer
and customer. Review actions retain the proposal pin and management check.

Against f17fc38, local PostgreSQL 17 matched 6,864 results from 52 readable
views across 12 scenarios and eleven routes. Both installers preserved
grant and revoke statements, including four journal companions. Fifteen
write checks per build covered proposal ownership, reviewer access, claims,
platform settings and the organisation creation target. These checks used
synthetic data and do not replay signed production queries.

### Typed direct corrections and replacements

SeaQuery builds eight correction views and 36 command targets, plus five
replacement views and seven command targets. The editor keeps the job pin
and limits writes to the apply and decision routes. Assignment changes
match both the claim and lecturer. An amendment must also match its change.
Invited teachers can access the replacement parties through the claim
route. New offers require the selected release target and current actor.

On an isolated PostgreSQL 17 fixture, 49 readable views across 12 scenarios
and eight routes matched 4,704 results against 148551d. Grants and revokes
matched for both sets of views and their journal companions. Eleven write
checks per build covered the job pin, snapshot route, mismatched lecturers,
offer requester, release target and route restrictions. These fixture
queries do not demonstrate production traffic or replay pinned HTTP calls.

### Typed delivery settings and mail writer

Six delivery and retry views and eighteen command targets use SeaQuery.
Mail diagnostics and retries share eleven eligible event kinds. Email
and push inserts require the reminder occurrence to match. Push also
requires the active device and its current consent generation. The mail
writer uses a typed privilege probe and the enclosing installer transaction.
This removes duplicate transaction boundaries while retaining the lock
timeout and the restricted Vault grants.

PostgreSQL 17 matched 816 results against c3d02a4f across 17 scenarios,
three routes and sixteen readable views. Each build passed scoped device
and quiet-hour updates and eight outbox insertion tests. The local Vault
fixture used test tables and a stub create_secret function. It rejected
ten invalid role configurations per build and passed six SMTP and IMAP
reference checks per build, including stale and wrong-purpose references.
No real credentials, delivery providers or production settings were used.

### Typed course and assignment notices

The remaining eight learning and eighteen assignment projections use
SeaQuery. Feedback links require an individual attempt or membership
in the matching assignment team and a non-draft review. Course event
links require a visible run and an owned notice. The projection installer
checks optional enquiry and attachment tables together before its loop,
replacing sixteen attachment probes and one enquiry probe. The separate
enquiry installer still checks its own prerequisites.

PostgreSQL 17 matched 23 readable views across 19 scenarios both with
and without the optional website tables against c2a25138. The 874 results
included removed chat members, suspended course access, released sessions,
withdrawn evidence, missing teaching roles and restricted company offers.
The statement restriction on removal details matched separately. A second
fixture pass omitted that restriction to compare the latest cancellation
when audit rows share a timestamp. These checks cover synthetic data.

### Typed inbox and replacement links

Two inbox identity and ownership views, thirteen general link views and
five replacement views now use typed builders. Read-state and installation
lock commands use typed predicates. Marketplace eligibility and receipt
visibility remain separate. The CV check requires the current clean
personal document version. Busy slots include unreleased assignments,
personal events and explicit unavailability.

PostgreSQL 17 compared the generated views with f0a2cb0f on 18 scenarios
and three routes. All 1,134 results from 21 readable views matched.
The internal contacts relation remained inaccessible directly. Synthetic
updates through the writer changed only the two owned notifications.
The reader changed none. The fixture rolled back both operations.
This covers link visibility and read state, not a live replacement claim.

### Typed receipt recipients and mail diagnostics

The reader builds two recipient views, ten administrative oversight views
and three command gates with SeaQuery. The teacher recipient is linked
to a specific claim, including repayment events linked via a correction.
An active manager must have finance permission. Mail diagnostics expose
the address only for active users with confirmed email. The transport
projection reports credential presence without returning secret IDs.

PostgreSQL 17 matched 285 results across 19 synthetic scenarios against
532f01f1. Each build passed twelve rolled-back notification insert probes.
No messages were delivered externally. The five existing invoice hook
checks now use typed catalogue probes. Reinstallation with a changed
writer name matched for known, disabled, absent and modified hooks.
The offline trigger DDL remains isolated in receipts/hooks.rs until the
remaining callers are verified. The scanner also flags literal assertions
in three oversight test modules, increasing the file count despite the
removal of inline application queries.

### Typed invoice series and submissions

Nine invoice series views, six submission and review views and seventeen
command targets use SeaQuery. The proposal and repayment gates follow
other people's claims. Responses follow the lecturer's own claims. The
submission key, document version and approval remain separate transaction
settings. Active invoice lines and the payment history have distinct
scopes so an inactive line does not erase evidence of a voided payment.

A PostgreSQL 17 fixture upgraded the generated views from 6bd949d1.
Across 12 scenarios and six routes, 27 readable views returned 1,944
matching results. The grant lists matched. Each build allowed eight
writes and rejected eight others through the local check options.
The probes paired invoice PDF versions, credited payments, claim items,
submission audits, correction proposals, repayments and two correction
audit actions with eligible and ineligible targets. These synthetic tests
did not change production records or exercise external clients.

### Typed invoice reviews and payments

The five invoice case views and fourteen command targets for review
requests, labels, payments, credits, audits and notices now use SeaQuery
expressions. Labels keep their separate owner gate. Voids require the
finance route, the pinned payment and a compatible actor. The notification
recipient must own the referenced invoice.

A local PostgreSQL 17 fixture compared the installer at 8fa692e8 and the
replacement across nine role and data scenarios, five paths and fourteen
readable views. All 630 results matched. For each build, eleven rolled-back
write attempts checked allowed and denied case submissions, audit rows,
payments, voids and notifications. A cleared payment pin selected no rows.
Grant statements were unchanged. The fixture supplied synthetic actors
and did not contact a payment provider or send a notification.

### Typed finance access

All 33 finance input views registered in reader/access.rs now use typed
builders. The 23 converted here cover company demand, invoices, payments,
earnings, commissions and staff reporting. The management and gross-read
permissions are distinct. A lecturer can see their own eligible earnings.
Internal staff reporting additionally requires an internal installation
and an admin or management role. Staff platform adjustments must match
both the claim and the ledger currency.

A local PostgreSQL 17 fixture replaced the 0a9af700 views in place and
compared 33 results across each of 18 scenarios. The same 594 comparisons
ran again without the current-query restriction in the fixture, exposing
the underlying rows for independent checks. They included an inactive
invoice holder, an interim invoice, currency mismatch, an internal course
with zero personal fee, missing gross-read permission and an Academy
installation. Generated statement restrictions and grants were unchanged.
This verifies synthetic cases only. The production ledger still needs
reconciliation.

### Typed forecast and account inputs

Ten forecast views share typed permission and claim predicates. The
schedule anchor has no price dependencies. A confirmed claim can use
planned sessions only when the job is published or filled, a plan exists
and no assignment history, cancellation, substitution, emergency release
or emergency assignment disqualifies it. Five account views and eleven
write targets now use builders too. An unavailable avatar version hides
the version metadata while preserving the avatar update timestamp.

An isolated PostgreSQL 17 fixture upgraded the views from fc8a6675.
Twelve scenarios across fifteen views and 25 writer visibility checks
matched before and after the change. The comparison ran with the original
statement restrictions and again with the current-query filter omitted
in the fixture to examine underlying rows. The generated filter suffixes
were compared separately. These checks cover synthetic data and roles,
not live Supabase access or actual ledger totals.

### Typed login and API access

Reader identity, installation visibility, API accounts, token metadata and
the four API write gates use SeaQuery. The API account and session reader
share the verified TOTP predicate but bind it to different users. Without
both native relations a session cannot prove AAL2. An installation with
only factors still reports enrolment. No rendered SQL is edited to switch
between capabilities.

An isolated PostgreSQL 17 fixture compared the generated views from
d20a0576 and the replacement on 53 cases across three auth schemas.
Cases included expired sessions, mismatched users, pending passwords,
guest routes, participant eligibility and API scope visibility. For each
schema and build the writer could issue for the selected target. A
different target, a different route and reading the token hash were
denied. The fixture used synthetic roles and claims. It does not verify
the installed Supabase catalogue or production grants.

### Typed room sources

The ordinary reader and the deletion preview now construct the same 13
ordered relations from one registry per module. The ordinary reader uses
private views. The preview binds the same dependencies to local CTEs with
its own identity and authorization. Physical tables remain explicitly
qualified. No rendered room SQL is scanned or rewritten. Dashboard login
checks are built from the validated reader and optional writer names.

Local PostgreSQL 17 compared the unmodified prior executable and the new
build on 19 preview cases, 17 reader and isolation cases and six login
checks per binary. These include removed memberships, ambiguous internal
LMS clients, disabled ordinary reader access and an optional writer. The
reader passed 183 tests and the DAO scanner passed 12. Production identity
and deployed grants on KVM 1 still need independent verification.

### Isolated room review and contact handover

Company jobs, contract access and download, contact reassignment, block
labels, eight content key projections and the final room lookup use
SeaQuery. One catalogue builder discovers lock targets across base,
handover, content and digest installations. Content locks and audit locks
do not grant underlying table reads. The handover path includes direct
contact dependencies plus the workspace and dispatch settings.

Six reused room projections retained quoted references to ordinary reader
views. In an isolated PostgreSQL 17 fixture the old installer failed on
`private.reader_company_blocks`. The new installer resolves quoted and
unquoted references to the local reviewer CTEs. The ordinary reader views
are unchanged. The typed room sources above supersede the temporary
name rewriting used in this first correction.

The local fixture compared 19 room and content cases against an old script
with its quoted references localized, after reproducing the original
failure. Unmodified baseline comparisons covered 20 download, job and
contact cases and 131 lock and privilege rows. The 232-table digest check,
182 reader tests and 12 DAO scanner tests passed locally. No production
catalogue or KVM 1 data was queried.

### Shared deletion preview and execution queries

The execution installer no longer generates three preview scripts and
parses SQL fragments out of them. Preview and execution call the same
typed actor, document and inventory builders. Execution appends only the
confirmed branches. Both relation lists (132 and 162 entries) feed the
same catalogue pipeline. Only preview emits key-column and lock grants.
The isolated reviewer preflight and platform plan receipts use SeaQuery.

On a synthetic PostgreSQL 17 schema with 232 distinct inventory tables,
the previous and current installers produced identical results for 775
column-grant and view entries and two scoped document reads. The fixture
also checked account, document and audit visibility, confirmation fences,
one accepted plan receipt and eight rejected variants. Separate execution
checks ran with account removal enabled and disabled. All 177 reader tests
and 12 DAO scanner tests passed locally.

Dynamic view DDL, database-side row digests and
installed KVM 1 verification remain open. The fixture does not establish
the production catalogue or the contents of production data.

### Account references and execution access

The account installer uses SeaQuery for role checks, guarded profile and
role roots, inventory and direct Auth references. Reference discovery and
removal targets share primary-key ordering. The lateral join emits a null
marker for an empty reference, an unsupported marker for a matching row
without a key and a SHA-256 digest otherwise. The 50,001-row limit and
the Rust comparison against the live constraint inventory are unchanged.

Execution authorization, context, actor branches and the extra confirmed
material projection use typed queries. Preview definitions, catalogue CTEs
and the reviewer digest gate now share the builders described above.
PostgreSQL still formats dynamic DDL and produces the existing row digests
at the access boundary. These are outstanding migration surfaces.

Local PostgreSQL 17 compared 64 checks per binary. Ten covered inventory,
roots and Auth references including quoted identifiers and a reversed
composite key. Each account mode exercised six privilege checks, thirteen
actor and document cases and eight digest reads with fixture inventories.
The reader passed 171 tests and the DAO scanner passed 12. No live data
or installed KVM 1 catalogue was used.

### Dynamic removal targets and completion

SeaQuery now discovers eligible guarded tables, preserves composite key
order, builds per-row permit predicates and checks the pinned fence
definition. Account targets additionally require a matching actor, target,
plan scope, empty blockers and an Auth digest. Assignment and dependent
removal share one login privilege check. Cleanup views and trigger
verification use typed builders. The offline installer still needs DDL
templates for catalogue-derived relation and column names. Those slots
are populated by PostgreSQL format using relation OIDs, regclass output,
quoted key identifiers and escaped labels.

Local PostgreSQL 17 fixtures compared ten cases per version including
reversed composite keys, a reserved column name, scope mismatch, document
updates, account isolation, inactive dependents and completion. Three
cleanup triggers and the fence patch were installed twice using fixture
digests. Missing settings kept the hooks active. The reader passed 166
tests and the DAO scanner passed 12. Remaining trigger bodies need
separate migration and installed verification.

### Removal access and Storage permits

The reader builds login and privilege checks, scoped grant discovery,
operation and permit projections, account identity checks, assignment
handover views and Storage access predicates with SeaQuery. The removal
worker requires BYPASSRLS and no memberships. Ordinary workers keep their
separate non-bypass requirement. A missing Auth identity returns a null
fingerprint. An inaccessible identity returns no row.

Local PostgreSQL 17 fixtures compared the previous and current installers
for role rejection, column grants, account mode, plan and actor checks,
assignment capture and member access after claim removal. Both Storage
modes were exercised with real row policies and DELETE RETURNING. Invalid
headers, expired permits, applied operations, public or versioned buckets
and payment operations denied deletion. The reader passed 162 tests and
the DAO scanner passed 12. Physical DDL and the installed fence body remain separate work. This does not verify KVM 1.

### Privileged roles, password setup and transition journals

The reader builds MFA eligibility and password setup projections through
SeaQuery. Missing provider columns yield no password setup authorization.
The password hook check is shared with the explicit profile handoff.
Reader and maintenance installers share the statement digest builder.
Identity, integration, removal and publication journal sources accept
typed predicates and fixed projections. The installer no longer parses
an SQL string to recover an audit predicate.

Local PostgreSQL 17 checks compared four provider layouts, 56 role and
password cases and 18 publication and assignment-removal audit writes.
Eight transition triggers accepted stock, repeat and upgrade installation.
The 161 digest references matched in order. Changed function, disabled
trigger and invalid seal checks failed closed. Fixtures used synthetic
routines and local pins. The installed Auth and activity hooks remain
required until all callers and replacement behavior are verified.

### Identity scope and Academy seats

SeaQuery now builds all 27 core identity worker projections, including
the journal source, scoped request writes and computed lock columns.
The worker and Academy reader share a seat query with separate authority
checks. Reservation tokens remain local to each statement. Refresh
compares PostgreSQL's view definitions for both profile modes before
installing grants. The explicit signup handoff remains operator-only.

Local PostgreSQL 17 fixtures compared column types and privileges, eight
refresh combinations, 48 operation and isolation cases, nine assignment
writes, 20 Academy seat cases and twelve worker preflight cases. Nine
handoff cases used synthetic Auth routines with local digest pins and
rolled back the entire operation. These checks cover installation gates,
not live account provisioning. Placement triggers, password setup and
role admission still require independent retirement evidence.

### Activity events and profile provisioning

The business activity installer shares the typed catalog verifier and
seal generator with the other write guards. Each event predicate and
its matching trigger use the same Rust expression for command digests.
The initial profile, delivery, inbox and target projections use SeaQuery.
The handoff still requires five column privileges, both worker signatures
and both enabled preference triggers.

On isolated PostgreSQL 17, all 65 activity triggers accepted stock,
repeat, previous and current installations. The sequence of 1,317 digest
references matched. A disabled trigger, a changed function and a damaged
seal failed verification. Twelve journal write cases varied action,
actor, resource and command text. Twenty-four synthetic profile cases
covered creation, invitation and Academy. The fixture substituted
local routine digests and pinned test commands. Both handoff checks
rejected a lost column grant and a disabled preference trigger.
No production signup or audit hook was removed.

### LTI worker and calendar access

The LTI installer now builds 36 views with SeaQuery. The session view has
two definitions. Without auth.sessions it returns no rows and grants no
update privilege. Local PostgreSQL 17 fixtures matched the previous column
types, options and grants in both configurations. Fifty comparisons with
sessions covered all twelve operations, including invalid proof, a different
installation, obsolete token versions and missing scopes.

Calendar profile locks and confirmed assignment reads use typed gates.
The two exact lock commands still use the C collation. Thirty-two local
checks per installer covered request methods, routes, lock commands and
released or unconfirmed assignments. The shared trigger verifier compares
the installed definition with the original or a normalized probe. Six
calendar and seventeen learning hooks passed with synthetic routines.
The previous calendar command strings remain necessary for existing
trigger definitions. These checks do not prove live LTI interoperability
or authorize removing production triggers.

### Company integration and webhook delivery

Rust builds 22 company integration views, the signed audit source and four
webhook views with SeaQuery. Both integration audit paths use the same
enrolment predicate. The journal additionally checks the worker session,
trigger depth and current or pinned command digest. The webhook login
must have no role memberships in either direction and no direct access
to modify or read the queue via the checked privileges.

Isolated PostgreSQL 17 fixtures compared column types, grants and view
options with the previous installer. Twenty-one company cases covered
the index, report and enrolment scopes, including mismatched proof,
installation, expiry, inactive profiles and request counts of 60 and 61.
Five webhook comparisons covered pending and delivered states, lease
mismatch, expiry and installation isolation. Seventeen role cases agreed
across installers. The mail installer produced identical output.
No external deliveries or production changes were performed. The capacity
and activity hooks still require separate retirement evidence.

### Mail and push relay

All 26 relay projections for transport tests, credentials, queue access,
preparation, recipients, reminder delivery and channel consent use typed
SeaQuery statements. A shared installer applies the security barrier,
write checks and column grants. Reminder receipts remain scoped to the
creating top-level transaction. A savepoint wrapping the insert assigns
a subtransaction ID and must not be used for that step.

Local PostgreSQL 17 fixtures matched the previous installer on metadata,
privileges and 66 result comparisons. Fourteen reminder writes covered
recipient, occurrence and consent generation checks. Two sessions verified
that a locked delivery is skipped and available again after rollback.
Only the matching token could finish it. No external messages were sent.
The files and billing installers emitted identical output. Reader tests
passed 147 cases and the DAO audit suite passed 12. This does not establish
live relay delivery, production queue ownership or removal of audit triggers.

### Billing uploads and service account checks

Rust builds three billing upload reads, the user receipt reservation and
seven service views through SeaQuery. An invoice may be uploaded by an
authorised finance operator for a teaching account. Receipt reservations
remain tied to the uploader and version. The scanner checks the lease,
deletion fences and digest before recording a successful result.

File, billing, integration, launch and entry workers share a typed role
preflight. Mail adds checks for direct access to decrypted secrets and
writes to the vault. On PostgreSQL 17 the prior and new installers matched
for 16 user and 26 worker comparisons, six reservation inserts, twelve
worker writes and 34 role checks. All writes used disposable test data.
144 reader tests and twelve DAO audit tests passed. These checks cover
installation predicates, not live queue ownership or production grants.

### General file worker

Rust now builds the installation, optional website attachment registry,
nine read projections, sixteen scoped write projections and the shared
version guards with SeaQuery. Both file services use the same validated
login and role predicate. The installation gate is appended centrally to
every write before rendering the local check option. The offline installer
retains its psql registry branch, view DDL, revocations and column grants.

Local PostgreSQL 17 fixtures compared the prior and current installers
with and without the website table. Metadata and privileges matched.
65 comparisons covered licences, uploads, leases, contract retention,
attachment exclusions, storage paths and download audits. Ten rolled-back
write checks exercised allowed and denied operations using the service role.
The unchanged learning scope emitted identical statements. Reader tests
passed 142 cases and the DAO audit suite passed 12. Live role and storage
verification on KVM 1 remains outstanding.

### Learning overview and scan worker writes

Fourteen learning projections use typed SeaQuery builders. Customer visibility
controls organisation and class names separately from run access. Revision
history queries still require the approved statement. The learning file worker
builds 23 row-lock and write projections through a typed DAO. A held lease can
be released after revocation while result writes require current authorization.

Local PostgreSQL 17 fixtures compared column metadata and grants, with 43
learning checks including bound history requests and 45 worker comparisons.
Changed history statements returned no rows. Rollback tests exercised lease
release and denied document changes after revocation. The reader suite passed
139 tests and the DAO audit suite passed 12. Worker scope and eligibility are covered below.

### Learning file worker eligibility

Rust builds the uploader, upload scope, authorisation facts, candidate
versions, submission window and final access predicate using SeaQuery.
The candidate branches share a single target CTE. Rust selects the version
pins and computes the submission interval. Database predicates still enforce
the current account, time, lease and storage fences at the point of access.
Offline provisioning retains view DDL, grants and revocations.

A local PostgreSQL 17 fixture compared all seven source views including
the existing paper query. Metadata and privileges matched. The 57 checks
covered the worker session, actors, upload versions, licence expiry, role
changes, account deletion, storage fences, late submissions, stale pins,
withdrawn submissions and replaced papers. The reader suite passed 141 tests
and the DAO audit suite passed 12. This evidence does not establish the
installed role configuration or worker ownership on KVM 1.

### Upload status, course reminders and learning effects

Four projections and seven command definitions now use typed builders.
Portfolio and contract status share document/version pins and deletion and
fence checks. A client role requires membership even with both management
grants. Completion branding uses the licensed release. Reminder delivery
respects the responsible account and its preferences. Wiki revision copies
and quiz draft cleanup bind the exact revision or accepted attempt.

A local PostgreSQL 17 fixture compared 12 views including the dependent
contract view with and without a writer. Metadata and grants matched, as did
35 row comparisons. Rolled-back writes exercised wiki links and quiz draft
deletes, including a wrong-route attempt. The reader suite passed 137 tests
and the DAO audit suite passed 12. Legacy trigger guards remain in place.

### Learning notification recipients and hook checks

Rust builds the four learning notice views and the notification write gate
with SeaQuery. The saved row, actor, route and audience constrain recipients.
Workspace groups deduplicate before the separate grade, enrolment and assignment
branches. Updates remain limited to the notification timestamps.

A local PostgreSQL 17 comparison checked view metadata and privileges with
and without a writer and 22 recipient scenarios against the prior installer.
The shared typed catalogue check for 19 LMS hooks accepted original and repeated
installs and rejected changed hashes, disabled triggers, changed privilege modes,
search paths and unknown trigger predicates on synthetic routines. Trigger DDL
and deployed legacy effects still require live inventory before retirement.
The reader suite passed 135 tests and the DAO audit suite passed 12.

### Learning files and enrolment revisions

The installer builds 16 more file projections, 25 command definitions and
two enrolment projections with SeaQuery. Shared teacher and learner predicates
now govern both materials and file access. Permission to view one resource
does not bypass historical storage fences. With the optional website registry
installed, enquiry attachments are excluded from personal and course lists.

Rust selects the latest curriculum and policy revisions under the existing
course lock. An authorized course with no revisions returns one empty pair.
A missing authorization returns no row. Only an insert can pin a completion
policy. The installer uses a typed catalogue check for both enrolment hooks,
including function digest, execution settings and original or recognized
guard shapes. Trigger DDL and compatibility predicates remain until all
other callers have been verified.

Local PostgreSQL 17 comparisons against `c1e3673` covered 90 enrolment
cases, 36 file role and route combinations, and 32 file lifecycle cases.
Additional checks distinguished empty and denied scopes and tested website
attachment exclusion. Isolated fixture functions with fixture-specific hashes
accepted repeat installation and the preceding installer. The check rejected
a wrong digest, disabled trigger, changed security mode, altered search path
and unknown condition for each hook. Production functions were not inspected.

### Course materials and lesson history

The materials installer now builds the remaining 12 read projections and
23 command definitions with SeaQuery. The existing resource projection is
shared with welcome resources. The database enforces licence and membership
boundaries, draft visibility, the learner's pinned curriculum revision and
the separation of H5P and SCORM progress between users.

Rust removes the pagination lookahead before it loads signed lesson content.
Only sessions eligible for a signature at the request cutoff need revision
numbers. A read-only page skips that query entirely. The DAO requests the
newest number per eligible session in one batch, separately from visible
history. A replacement lecturer can therefore submit the next revision
without reading the predecessor's private receipt. The signing path requests
a single number under its existing locks. An isolated DAO test covers the
timestamp and identifier cursor, a read-only page without a revision table,
and a later page with a hidden prior history.

Local PostgreSQL 17 fixtures compared the reader with `c4a70dc`. All 39
installed definitions matched on column metadata, grants and options
in both writer configurations. Thirty role and route combinations and
26 lifecycle cases covered blocked teachers, licence expiry, read-only
grace periods, withdrawal and file deletion fences. Both approved catalogue
queries returned the scoped source and rejected altered statements.

### Delivery, attendance and lesson signatures

The reader uses SeaQuery for six delivery projections, 17 attendance
projections and 27 command definitions. The existing typed attendance evidence
projection remains in place. Course membership alone never grants instructor
access to every session. A confirmed, unreleased assignment must match both
session boundaries and the customer job. The listing exposes city and country
without the full venue address. The reader keeps separate scopes for signed
history and signing a new revision. PostgreSQL still enforces the licence
window, organisational access, and the final scheduled-end check on inserts.

On PostgreSQL 17, fixtures compared 52 views against `c9e0555` with and
without the writer. Column names, types, view options and grants matched.
Six roles across ten routes and 22 further licence, assignment and access
cases produced matching results. In both versions an isolated insert into
the signing view succeeded for a valid senior lecturer. The check option
rejected early signatures, the wrong session, organisation, teacher or
route, a blocked teacher, a released assignment and a cancelled claim.
These are local view checks with a fixture writer, not a production audit.

### Evaluations, feedback and attendance

The reader uses typed builders for 26 evaluation, feedback and class rating
projections and 11 command definitions. Company feedback omits author names
and comments. On profile reviews only the author or a moderator can see the
reviewer identifier and moderation reason. Access predicates remain database
enforced.

Course statistics read participants and elapsed marks in one ordered stream.
Keeping the time cutoff in the left join preserves members with no elapsed
marks. Rust accumulates one participant at a time, retaining up to 50 results
and a single lookahead. Course totals include members outside the visible
page and filter. Before the last session ends, the lecturer query omits
the ratings relation entirely. The existing database restriction additionally
guards the release of individual scores.

On local PostgreSQL 17 the reader matched `886e040` on column metadata,
grants and options for 38 views in both writer configurations. Fixtures
compared six roles across eight course states and separately checked reviewer
identity and moderation reason disclosure with and without moderation access.
The isolated statistics DAO test also queried an ongoing course without a
scores table and checked the attendance cutoff at microsecond precision.

### Accounting, settlements and learning progress

The reader builds 42 projections and 25 command definitions through SeaQuery.
Company invoice access still masks claim identifiers and difference reasons,
including for a user with gross access viewing the company register. Claim
positions remain one-based. The progress context binds the selected course
and learner to the request. Workspace and academy learning actions share
the completion status scope. Confirmation requires an additional jobs grant.

Local PostgreSQL 17 fixtures compared the reader against `ad77f42` with
and without the writer. Column names, types, view options and grants matched
for 70 views including generated command companions. The comparison covered
100 role, route and subject combinations, ten finance access cases and
three closeout cases including duplicate quiz attempts and follow-up tasks.
The installer uses typed expressions. PostgreSQL still evaluates the access
predicates and expands JSON arrays. These checks do not verify deployed
policies or production data.

### Calendar and training blocks

The calendar and training block installers build 26 projections and 30
command definitions with SeaQuery. An authorized course can have a hidden
template. Subscription digests remain restricted to the owner's command
connection. Original imports and internal documents require both management
conditions. The API reads scoped facts from
`block_offer_facts` and uses one Rust timestamp for the block. Rust checks
moderated assignment restrictions, existing confirmations, company access,
invitations, publication windows, start times and qualifications. A started
session or contradictory access decisions make the block unavailable.
Database access controls still govern source visibility, including the
caller's own unblocked jobs. Install the reader before the API. Only older
clients use `block_offer_slots` with its database eligibility decision.
Each view requires its own approved statement. The API never retries the
old query. A local PostgreSQL 17 comparison checked the Rust audience rule
against the previous decision in twelve states, including revoked invitations.

A local PostgreSQL 17 comparison against `e934c1b` checked metadata and
grants on 58 views in both writer configurations and 55 route and role
scenarios. Authenticated checks covered private appointments, global events,
responses and document release. For the two statement-protected window
views, separate parameter-bound queries used the fixture schema names.
Twelve states covered company membership, restrictions, invitations and
confirmed assignments. The prior reservation start and assignment end
remained distinct. A changed offer query returned no rows.

### Customer receivables

The reader installer builds the ten receivable projections and 22 command
definitions with SeaQuery. An empty selection setting is normalized before
casting it to a UUID array, as with scalar session keys. The credit note
writer checks the invoice and document version as a pair. A reviewer can
use the submitted PDF only during approval of that exact intake.

The local PostgreSQL 17 comparison against `e0897e3` covered 34 installed
views including journal and generated supporting views. Grants, columns
and view options matched with and without a writer. Five actor contexts
covered 14 routes plus an unknown route. Separate checks covered cleared
session keys, shared files in eight other workflows, changed versions and
storage fences. Authenticated writes checked company scope, reviewer
permissions, payment routes and mismatched credit note keys. These checks
used synthetic fixtures.

### Commercial records and commission changes

The reader installer builds ten commercial projections and three command
definitions with SeaQuery. Contract acknowledgements require a document
version and a matching owner and digest. Spending queries retain the original
distinction between a JSON key that is present with value false and one
that is absent. Only confirmed claims enter the corresponding spend view.

Claim, commission and job-effect triggers now share a catalogue verifier.
The claim installer checks the function set before changing any trigger.
Commission and job effects check the bound routine digest per trigger.
Versioned seals, previous-release markers and stock conditions remain
specific to the trigger family. PostgreSQL still executes the trigger DDL
and guards. The commission predicate also protects public rate clearance.

Local PostgreSQL 17 checks against 14823fe compared 14 views across 14
states with and without a writer. Fresh replay and an upgrade from the
bb322746 data fixture both exercised the old installer, replacement and
repeat installation for 25 trigger definitions. Separate recording fixtures
covered 64 commission and 74 claim cases. Rust tests compare equivalent
day rates, fixed totals and percentages, including full retention, full
payout and half-cent rounding. None of these fixtures use production data.

### Claim triggers and installed catalogue evidence

SeaQuery now builds the 22 routine fingerprint checks, six trigger checks,
command guards, seal expressions and trigger inventory queries. The installer
still emits PostgreSQL trigger DDL, psql execution directives and transaction
settings. The original trigger functions remain installed. Only a matching
Rust command with the correct session, role, markers, route and statement
signature skips the corresponding effects. The four admission guards check
expiry again. The two financial hooks preserve their existing ledger gate.

Local PostgreSQL 17 checks used a fresh 784-entry replay and an update
from the 18-entry bb322746 fixture with retained data. The installer block
from 6c5f101, its replacement and a repeat installation all passed. Before
installation, after the old block and after replacement, the old and new
inventory commands emitted byte-identical evidence for 493 triggers per
snapshot. A separate fixture used recording functions and fixture statement
digests to compare 74 scenarios, including expired and missing authorizations.
Disabled triggers and altered seals were rejected.

The local routine source inventory still links calculate_training_components
to capture_claim_revenue, lecturer_job_quote and training_offer_compensation.
It links training_block_eligibility to confirm_training_block_assignment,
guard_training_block_claim, respond_to_training_block and training_block_review.
These are static references. Confirm effective privileges, dynamic calls and
external consumers on the installation before retiring these dependencies.
The local replay used a socket adapter for psql and does not attest KVM 1.

### Claim admission and concurrent assignments

The reader installer builds the claim context, training windows and job lock
with SeaQuery. The two callable views compare the UTF-8 bytes of the current
statement with the DAO statement and retain a separate previous-release
digest per view. The issuer, request and route gates still apply. The private
context returns scoped facts. Rust checks admission, folds the earliest
start and latest previous end, and decides whether a position is occupied.
The installer still emits PostgreSQL view DDL and retains the existing
write-trigger protections. These changes do not retire those triggers.

The existing lecturer lock call sets JIT off locally for the remainder of
the transaction. This avoids compilation stalls on the expanded views when
statistics are missing. In a small synthetic PostgreSQL 17 fixture, three
runs per mode gave median lock-plus-window times of 1919 ms with JIT enabled
and 14 ms disabled before ANALYZE. After ANALYZE the medians were 15 ms
and 17 ms respectively. These include client startup and are not production
benchmarks. The DAO transaction test checks restoration after rollback.

Against 64267bc the fixture compared the original backend statements across
23 scenarios, including cyclic replacements, assignments, imports and plan
authorization. Column metadata, grants, row sets and surrounding installer
output matched. Modified queries and a different session identity returned
no rows. Two concurrent sessions verified lock contention and reacquisition
after release on both installations.

### Marketplace visibility and invitation management

The installer uses SeaQuery for 11 audience projections, seven marketplace
projections and 11 writer definitions. The audience and marketplace share
the current reader's teaching-role check. Company blocks propagate through
emergency replacements with distinct recursion. Invitation acceptance
requires a confirmed claim for both the job and the invited lecturer.
These are still database views. Moving their construction to Rust retains
the existing visibility and time predicates in PostgreSQL.

An isolated PostgreSQL 17.12 fixture compared 30 views including the audit
journal against 8c9dcf2 in both command-login modes. Grants, column metadata,
view options and bidirectional row differences matched across 21 states.
Cases covered cyclic replacements, ambiguous ownership, expired priority,
cancelled invitations, released claims, enrolments and Academy licence terms.
The pinned session-time query returned only the unreleased session with the
bound claim identifier. A changed statement returned no rows. Authenticated
writes covered personal searches, invitation management and draft-only
matching requirements. No production notifications were dispatched.

### Directory, account administration and class placement

SeaQuery now builds 19 read projections and 49 command definitions for the
catalogue and class placement. The placement join keeps the assignment
version visible to an authorised teacher while withholding class details
until disclosure. A write requires a manager or client, the selected run and
its organisation. Unassigning a class remains possible. Self-service expertise
edits still require an authenticated POST and exclude verified links.

On PostgreSQL 17, the installer output was compared with 347756f for 70
views including two journal projections. Both command-login modes matched
on grants, column metadata and row sets over 10 paths, 11 fixture states
and three alternate target combinations. Authenticated checks covered
disclosure, fenced courses, own-account restrictions, directory notes,
expertise access, valid assignment and removal, and rejected cross-company
or wrong-run writes. This was an isolated fixture with synthetic records.

### Course drafts, job creation and assignment

The reader installer builds 15 projections and 41 command definitions with
SeaQuery. Four derived journal/activity views inherit the same gates. Course
drafts are owner-bound. Editing uses the template owner's organisation and
the organisation in the draft payload. Created courses use the actual run's
organisation. Commercial presets require gross-price access as well as a
management route. Assignment follows emergency replacements with a distinct
recursive union so a cycle cannot keep adding previously visited jobs.

An isolated PostgreSQL 17 comparison against fdf2774 covered 60 views with
and without the command login. It checked columns, grants, view options and
bidirectional row differences across 18 paths and 13 fixture states, including
archived sources and revoked visibility. The SQL scanner still flags test
assertions on rendered statements in these modules. These checks cover
installer behavior on synthetic data, not installed permissions on KVM 1.

### Personal fee precedence and handoffs

The Rust fee resolver now chooses the internal fixed total, selected amendment
or original amount in that order. An explicit zero takes precedence. The two
discovery fee views append the internal total separately and retain the
confirmed internal assignment and viewer restrictions. All three bound
statements changed together. The dashboard displays an explicit personal fee
for internal teaching. Without one it still shows the external billing notice.
The dashboard no longer queries the claims table if the fee endpoint fails.

Stop previous API readers before updating the projections and start the
matching backend afterwards. The old owned-amounts digest and the previous
statement shapes cannot be used with the separate fee inputs. This avoids
silently displaying a superseded amount. Local PostgreSQL 17 tests installed
the projections from fb9ad6b and then replaced them in the same schema.
Authenticated requests checked all three statements with zero, a numeric fee
and absent internal data, and verified that old statements no longer read
the new shape. This is a projection upgrade test, not a host upgrade.

Nine waitlist and handoff views and fifteen write definitions use typed
builders. The full quote and stripped terms remain mutually exclusive.
A local PostgreSQL 17 comparison of 51 unchanged view shapes across 28
scenarios per writer configuration preserved row multiplicity and visibility.
Checks covered recipient-only notices, term redaction and authenticated
writes using the fixture login. Verification on KVM 1 is outstanding.

### Company rosters and job dispatch

Typed builders define seven roster views, sixteen dispatch views and ten
command predicates. Import, publication and roster queries share the test
for lecturer and senior lecturer roles. Each caller retains its own activity
and visibility checks. Company membership, permission to view a job, customer
release and an individual lecturer's assignment remain separate decisions.
The roster permission subquery uses an inner join with a true condition
because the builder renders an ON clause for a subquery join.

Against 9cb4220, local PostgreSQL 17 checks compared 35 views including
journal companions in both writer configurations. All 17 scenarios matched
for rows and multiplicity, including duplicate memberships, archived records,
released sessions and missing grants. Columns, types, view options and grants
matched. With a local writer login and the authenticated role, adding active
lecturers of either rank succeeded for internal management. Inactive profiles,
guest roles, missing privileges and the Academy edition were rejected. These
fixtures did not inspect the installed data or roles on KVM 1.

### Publication, emergency cover and removal appeals

The installer builds all 16 publication projections, two emergency and five
appeal projections, and the 18 emergency and appeal command predicates with
SeaQuery. Publication queries share a single access predicate. Busy intervals
retain duplicates across calendars and exclude released assignments. Active
management recipients are resolved consistently for releases and appeals.
An appeal reviewer cannot review their own removal. The emergency write gate
uses the service's canonical hyphenated UUID and requires capacity one.

Local PostgreSQL 17 fixtures compared 43 views including generated companions
against 8e74b89. Both writer configurations retained grants, columns, types
and view options, with identical multisets across 28 scenarios each. Using
the local login as writer and the authenticated role, a foreign appeal was
reviewable, self-review updated no rows, and replacement writes rejected
mismatched job IDs and capacity two. These checks do not attest KVM 1.

### Portable course data and assignment changes

The portable export uses typed projections for all ten views. Run and session
delivery share the venue lookup. The built-in JSON key check preserves a
present but unresolved venue ID without exporting the location details or
meeting URL. Current job attachments and pinned course resources use distinct
version rules. Both depend on the existing clean-file and deletion fences.

The 15 decision, release and handover views and 22 command definitions use
typed builders. Claim visibility and the write target share the replacement
and substitution predicates. The write target also checks the request route,
actor and requested claim. Withdrawal updates retain the lecturer check.

PostgreSQL 17 synthetic fixtures compared 50 distinct views against 67f538b.
Results matched in both directions across 28 scenarios in each writer
configuration, including unrelated requests, missing invitations, inactive
venues, disabled premium access and pending deletion. The comparison also
checked output columns, types, view options and grants. With no website
registry installed, an authenticated update changed exactly the eligible
withdrawal and changed zero rows without an invitation, without a teacher
role or on an unrelated route. The local writer login was substituted in
the fixture. Live data and production roles still require verification.

### Course imports, pricing and commission

Typed SeaQuery expressions now define the 12 import and 14 pricing read
projections and the predicates for 29 import and 12 financial commands.
Active lecturers and senior lecturers are discoverable across companies by
authorized staff. Company rosters, blocks, submitted requests and memberships
have separate scopes. Internal revenue edits require a confirmed claim.
Commission edits exclude jobs with claims or training block imports.

Local PostgreSQL 17 fixtures compared the generated views with f22a4c3.
Both writer configurations retained column order, types, ACLs and view options
across 75 views including journal and guard views. Eight scenarios per
configuration returned identical multisets in both directions. Authenticated
updates to an eligible job and confirmed internal revenue succeeded, as did
inserting one's own receipt. A foreign receipt failed the check option.
The isolated fixture substituted its own session login for the writer.
This does not establish the installed grants or data state on KVM 1.

### Document administration and writer decisions

All twelve document administration projections and 23 command definitions
use typed builders. Personal labels are scoped to the current user. Historical
versions referenced by contracts or invoices still protect the document.
Internal attendance resources and Academy scans use distinct write predicates.

The shared decision installer accepts a SeaQuery expression for each of
the four standalone gates covering pricing, commission, course import and
claim release. It applies the writer login to the entire predicate and
returns false when the writer is disabled. Other command installers can
still take literal predicates.

Local PostgreSQL 17 verification against `f9da30f` compared 42 views in
both writer modes across eleven requests and nine synthetic states. Ordered
columns, types, view options, grants and unrelated installation output
matched. Separate checks covered 64 authenticated write attempts, 44
writer decisions, six historical reference cases and four label reads.

### Document access and retained files

The reader now builds all fifteen file access projections and five lock
and audit definitions with SeaQuery. Request documents retain a left join
so an unavailable version yields no metadata. The material and readiness
projections share the pending deletion check with separate lists of
protected identifiers. All 16 projections subject to the optional website
attachment exclusion now add the predicate before rendering. The installer
rejects a protected projection without a guarded variant. The SQL suffix
adapter has been removed.

Local PostgreSQL 17 comparisons against `cc6f18c` covered the thirteen
new builders and the refactored evidence view across 27 synthetic states
with and without the registry. Row sets, ordered columns, view options
and grants matched. A requested pending revision retained its own status.
Access through a shared teaching block exposed only the current revision.
The tests used synthetic registry rows and did not connect to KVM 1.

Local PostgreSQL 17 verification against `dde6c12` compared 21 views
including the journal across twelve requests and thirteen synthetic
states. Both the writer profile with the website registry and the read-only
profile without it matched for rows, ordered columns, types and grants.
Another 32 authenticated audit attempts and 40 exam and retention checks
covered actor and resource mismatches, extra time, superseded versions,
archival, premium activation and the 100 MiB file limit.

### File verification receipts

The reader installer no longer substitutes scanner receipts into query
text. Eight projection builders use the shared Rust receipt predicates
alongside the two course discussion views. The retained contract path
requires a current receipt. Academy format receipts remain limited to
customer-managed and customer-self-hosted installations. Chat attachment
metadata and download access share the same version, sender, checksum,
intake and deletion checks. Their route and user gates remain separate.

PostgreSQL 17 comparisons covered all ten projections in 19 synthetic
states, both with the website attachment registry guard and without it.
The fixture included revoked portfolio shares, hidden messages, stale
versions, wrong uploaders, deletion fences and unknown receipts. Columns,
types and grants matched in both writer modes. The reader test suite also
checks receipt scope and deletion guards across these ten projections.

### Task visibility and course discussions

The ten task projections, thirteen discussion projections and eighteen
discussion write definitions use SeaQuery. Shared reader predicates cover
the operational identity and named grants. The task scope checks visibility
of its source room before exposing message-derived tasks to escalations
and course closeout. Course chat keeps inspection, read-only client access,
posting and origin management separate. Both attachment projections use
the verification worker's receipt constants.

Local PostgreSQL 17 verification against `4ef2a6c` compared 42 views
(including the audit journal) in both directions across eleven routes
and thirteen synthetic states. Ordered columns, types, view options and
grants matched with and without a writer. The states included revoked
task-room access, deleted messages, removed members, external Academy
receipts, file fences and license expiry. Another 48 authenticated writes
checked global and company protection, origin resolution and inspection
audit scope, including rejected attempts.

### Chat history, contacts and search

The reader builds ten history projections, seven pin command predicates
and seven chat visibility and search projections with SeaQuery. Contacts
and messaging share a permission expression parameterized by the peer.
Each caller retains its own membership and operational gates. The dedicated
key installer builds its role check and projection separately. Fixed DDL
still controls grants, view security and retirement of obsolete views.

Local PostgreSQL 17 comparisons against the projections in `2d339f6`
covered 18 history views across ten routes and seven chat views across
two routes, each in twelve synthetic states. Ordered columns, types, ACLs
and view options matched with and without a writer. Pin checks exercised
authorized, mismatched and unrelated-route inserts. With synthetic Vault
data the dedicated login read both key versions, role switching exposed
no rows, and six invalid login configurations failed installation.

### Chat message writes

The nine writer projections and 15 write definitions for messages,
attachments, mentions, replies and revisions now use SeaQuery. Shared route
lists bind receipt lookup, timing windows and mutation gates. The installer
checks the installed trigger identity and state using the same builder
for ciphertext and transactional effects. Fixed trigger DDL remains in
`reader/chat_trigger.rs`. Unmarked writers still use the stock functions.

Local PostgreSQL 17 verification against `82059eb` covered 24 views,
ten routes and ten synthetic states. ACLs, types, view options and
surrounding installation output matched. The test included 48 authenticated
write attempts and eight edit and moderation checks. Two instrumented
ciphertext triggers matched their prior firing behavior in 33 scenarios
on both upgrade and fresh installation. Reinstallation succeeded and a
disabled trigger was rejected. This verifies dispatch, not encryption
inside the production trigger functions.

### Chat archives and transactional effects

The eleven archive projections, five archive command groups and six
effect views now use typed builders. The writer-only message projection
requires a matching transaction or a savepoint lock held by this backend.
Retention, room visibility and personal hiding still constrain archive
access. The database enforces a maximum retention window even when a
caller supplies an older cutoff.

The installer builds the six trigger conditions and catalog checks with
SeaQuery. Static trigger DDL and the comparison against PostgreSQL's stock
trigger signature remain. Rust owns the effects on its marked top-level
writes. Unmarked and nested writes still require the installed functions.
Removing those functions depends on verifying all remaining callers.

Local PostgreSQL 17 checks against `b010223` compared 28 views across ten
paths and ten states, plus 28 write attempts and 48 transaction and target
checks. Six instrumented triggers matched the prior firing behavior in 36
cases each on fresh installation and upgrade. Reinstallation succeeded.
The instrumentation recorded invocations only. It did not validate the
production function bodies or establish that external writers are absent.

### Messaging visibility and personal state

The ten messaging read projections and eleven command groups now use
SeaQuery. Internal room access, staff and client contact rules, DM pair
keys, course visibility and private member state remain independently
scoped. The shared `commands::distinct` helper isolates the fixed PostgreSQL
null-safe comparison used for both ownership and chat effect selection.
The legacy effect marker remains compatible with the separate archive
and trigger paths in `chat_effects.rs`.

Local PostgreSQL 17 checks against `ed8dd8b` compared 31 views (including
two journal companions) over 14 paths and ten states. ACLs, types and
view options matched with and without a writer login. All 56 authenticated
write attempts had the expected outcomes, including denied reactions
to deleted messages, wrong DM keys and cross-account edits.

### Chat groups and topic invitations

All 12 topic projections and 13 command groups use SeaQuery builders.
The commands module shares session identity, route, membership and UUID
selection helpers with the reader. A cleared selection matches no profiles.
The course roster deduplicates members while grants retain each source.
SeaQuery 1.0 lacks a native null-safe distinct comparison. The fixed
PostgreSQL operator in `topics::different_owner` takes two builder operands
and preserves ownerless room semantics for departures and membership edits.

Local PostgreSQL 17 checks against `7394817` covered 33 views including
the signed journal companion, ten paths and eight synthetic states.
Both installation modes matched on ACLs, column types and view options.
All 40 authenticated chat write attempts had the expected outcomes.
Readiness regression checks repeated the 35-view matrix and 44 writes
after extracting shared command helpers.

### Course management and staffing visibility

Typed SeaQuery builders now supply 13 management and readiness inputs in
`reader/training.rs` and 12 start-of-course inputs in `reader/readiness.rs`.
The alert worker and reader share the outline eligibility checks and
delivery-slot join. The reader still applies its conditional website
attachment guard when the optional registry exists. A subsequent change replaced the final nine readiness
projections, bringing all 21 to typed builders. Installation now caches
the guarded and unguarded variants for 16 projections and
uses a typed empty UUID result when enquiries are unavailable. The 12 readiness
write groups now build their route and row predicates with SeaQuery.
The offline installer renders a group predicate once and reuses a buffer
for the row predicates. The shared installer still emits PostgreSQL DDL
for updatable security-barrier views, check options, journal companions
and fixed column privileges. Other command groups still use literal
predicates. PostgreSQL continues to enforce these access controls.

Local PostgreSQL 17 verification against `ac7a78a` compared 34 writable
views and the signed audit companion across 14 paths and four actor states.
Writer-enabled and read-only installations matched in column metadata,
grants and view options. All 44 authenticated write attempts across both
versions and modes had the expected outcomes, including cross-user and
wrong-route denials. These checks used synthetic data.

A separate local PostgreSQL 17 run against `6b56083` compared those nine
views across 13 states (117 bidirectional comparisons, including column
metadata). Cases covered company and lecturer visibility, restricted
files, in-progress deletions, premium access, Academy license expiry,
unscheduled meetings and a stale last-session timestamp. All matched.
The optional attachment guard was checked independently with attached
and unattached document IDs.

Local PostgreSQL 17 verification against `55b6aff` compared both directions
with duplicate preservation for 25 reader views and the alert outline
across eight synthetic states (208 comparisons). The fixture included
UUID run identifiers, overlapping availability, partial cover, senior
lecturers, separate admin and permission roles, released sessions,
document fences and Academy restrictions. Column metadata and emitted
grant statements matched. This does not verify installed production ACLs.

### Exam papers and course readiness

The reader and the course-start worker now share typed builders under
`backend/src/bin/common`. The two callers select either the restricted
alert target or the reader's readiness scope for sessions, staffing,
contacts, access, prepared days and exam configuration. Only the reader
adds delivery details to the exam settings. Lazy initialization lets
dependency ordering and installation use the same rendered query. The
dependency pass recognizes quoted private names generated by SeaQuery.

The exam-paper builder limits all six inputs to student material and
keeps removed and unclean revisions for the Rust selector. Learner
views also check the request route, submission state where applicable,
and file fences. The worker alone receives the paper key and excludes
pending account deletions, document deletions and storage fences across
all revisions. It receives no storage path or digest value. Installation
and refresh use the same pair of alert projections.

Local PostgreSQL 17 comparisons covered 14 projections against `c190cbb`
in two steps with 77 result comparisons, including duplicate rows, plus
ordered column names and types. The remaining grant and scope checks
were unchanged. The repository text scan counts assertions on rendered
output in the worker projection tests.

### Course-start alerts and worker compatibility

The alert installer uses SeaQuery for twelve read-only views. The target
limits the runs available to the projections for staffing, sessions,
contacts, access checks, prepared days, delivery and outlines. Both
lecturer roles qualify. The separate administrator branch requires
`jobs.manage`. Archived jobs, inactive profiles, unconfirmed claims and
released sessions stay out of the allocation view. The Rust worker reads
these views through its existing bound DAO. The installer still owns the
security barriers, grants, writable view checks and time-window guards.

Four former auth-event commands, three push transitions and one webhook
transition from `453991a` now have fixed SHA-256 pins. The installer
pairs them with the current DAO signatures in the original order. Its
auth-event, mail and webhook output was byte-identical in the local
comparison. No trigger or worker was enabled or disabled by this check.

### Business activity compatibility

The shared Rust registry stores 290 distinct SHA-256 fingerprints of the
fully expanded activity writes from `beacef5`. One statement applied to two
tables. The reader checks the original order, table, key and filter for all
291 entries with `registered_signatures_keep_original_table_scope_and_order`.
The historical SQL macros are retired. Current statements still come from
the writer DAOs. The installer uses a previously computed digest only for
an exact registry member and hashes all other inputs. Recheck the older
writer before changing the registry or its snapshot.

The reader also pins 12 identity and delivery transitions, three reminder
writes and one push key rotation from `c01753d`. These pins precede the
corresponding DAO fingerprints in the worker gates. Changing the order
can invalidate existing trigger definitions. The installer alone retains
the activity wire text in `backend/src/bin/reader/activity_wire.rs` to
reproduce historical and current trigger predicates. Removing that text
requires a verified replacement for every accepted trigger shape, including
the mixed API and mail worker versions. The application library no longer
exports those statements.

Calendar operations now select one of seven `CalendarCommand` variants.
Each variant caches its own placeholder-only signature from the matching
SeaQuery builder. The reader pairs that variant with its previous wire text
when reproducing the deployed calendar triggers. It never uses historical
text as an input to choose a DAO. File, learning, billing and LTI audit
producers retain four prior SHA-256 pins ahead of their current signatures.
Those producers cannot create a separate source view.

The identity, integration, removal and publication producers bind each
source view to one journal destination, its historical SHA-256 pin and
its current typed DAO signature. The installer cannot pass an arbitrary
source name or statement into that binding. Only the producer's own pair
is used for its source, even if a destination also accepts deletion events.
Support grants, enquiries and successful upload scans use six more pins
from `6600892`. Reader and maintenance share `invoice_repository::audit_signatures`
for the ordered list of current application writers. The historical update
text for scheduled publication remains in the job trigger installer because
the deployed definition compares the full wire command.

The previous invoice item insert is now compared by SHA-256 of the UTF-8
query. The current insert and review still require exact statement matches.
The session, request, transaction, trigger-depth and invoice checks remain
in force. The database still evaluates the trigger during the transition.
A local PostgreSQL 17 rehearsal exercised the original and updated trigger
definitions with a probe function and both generations of bound inserts.
This test checks which writes invoke the trigger, not the deployed claim
function or production privileges.

### Deletion review and graph locking

The connection DAO checks the dedicated login, role membership, plan
access and absence of destructive table privileges before admitting the
connection. Previews use repeatable read. Confirmations recheck their
scope at read committed after waiting for the actor and graph locks.

For a nonempty graph, the graph DAO resolves the validated catalogue
names in one read, locks the corresponding views in bytewise name order,
then reads the current backend's granted relation locks once. Every
source relation must have a sufficiently strong lock. The technical
exception is the single LOCK TABLE command. Its identifiers consist of
a fixed private prefix and checked, nonzero 32-bit catalogue identifiers.
No selector or name supplied by the request is interpolated. The worklist
moves one existing marker from confirmation to the graph DAO.

The operation DAO binds the exact actor scope, request ID, plan ID and
storage paths. Account operations record a target rank, whereas scoped
operations record the organisation and authorization context. Storage
fences remain idempotent and share the confirmation transaction. The
worker still checks the manifest and dependencies before physical removal.

### Reader upgrade requirement

Refresh the participant membership activity hooks and coordinate the
exam reader grants with the API release. Timed and written exam allowance
queries now share their builder definitions with the installer. Review the
remaining signed grading and roster writes before retiring older grants.


Coordinate the staff report allowlists with the new API. Drain requests
using the old report queries during the switch. Refresh the catalogue
activity hooks before enabling the new catalogue writes.


Refresh the writer grants on both confirmation views for this release.
The DAO supplies the preparation and confirmation timestamps on first
insert and on subsequent changes. Earlier grants only allowed those
fields on update. The path, lecturer and run restrictions still apply.

The installer and runtime now share the projection builders for lecturer
fees, confirmations and exam papers. A revision number, including a
missing revision, is always a bound value. Paper batches bind a single
array independent of page size. Exact query text is part of the reader
grant. Apply the matching reader definitions together with the Rust
release. An older reader allowlist can deny the new queries. Never disable
the allowlist to work around an installation mismatch.

### Outside the application query inventory

The optional `--repository` scan enumerates tracked code and configuration
files through Git and checks source text for likely DDL and data operations.
The current scan flagged 623 files for review. The previous scan also matched the Python replica CLI test that has since moved to Rust. In `extension_restore/globals.rs`
the matches identify exact role declarations in a private `pg_dumpall` stream
and exercise the parser in tests. The isolated operator replays that external
archive only in the verified, disconnected restore container. PostgreSQL utility
commands for roles and database settings remain a technical exception for
this drill. The scanner matches in
`preflight_dao.rs` and `preflight_catalogue.rs` are assertions on generated output. Thirteen of these files contain
course, academic, chat, archive, appeal, receipt and document ownership fingerprints and their comparison tests. The previous amendment
signature file has been removed. The new test-only `fixture_dao.rs` is
flagged because its variable name and SeaQuery table builder form a pair
of tokens recognized by the scanner. No DDL text is embedded there. Comments, documentation
strings, translated labels and fixtures can produce false positives.
Dynamic fragments, generated assets and compressed history are outside
its coverage. A hit is not proof of an executable statement.

The seven remaining tracked SQL files belong to the vendored Supabase
initialization tree. The historical course privacy fixture now uses bound
SeaQuery statements and Rust decisions. Its static test-table privilege
revocation is isolated in `examples/course_registry_fixture/schema.rs`.
These files fall outside the application SQLx marker count.
The operational database report is generated by Rust with SeaQuery during packaging and is still shipped as SQL. The repository also contains
inline statements in installer, maintenance and test tools. Check the
deployment profile and consumers separately before retiring them.

There are zero explicit SQLx raw batch calls and three SQL safety assertions.
One handles SeaQuery output, one constructs the reviewed deletion graph
lock, and one imports a validated mail snapshot. PostgreSQL
does not accept a bound value in every identifier or utility statement
position. Review the origin of each fragment before changing those paths.
Never put request strings in an assertion.

The recipient DAO exports the snapshot on the sender transaction. The
isolated `mail_worker/recipient/snapshot_dao.rs` opens a read-only repeatable
read transaction, imports the snapshot before any query, then assumes the
authenticated role and sets a transaction-scoped timeout. PostgreSQL requires
a string literal for snapshot import. Only a server-issued identifier with
two eight-digit hexadecimal fields and a decimal sequence is accepted.
Snapshot imports bypass statement caching. The role and timeout use one bound settings call. A failed import must abort the read, since a
new snapshot could give a stale or inconsistent authorization decision.

## Disposable local checks

Set `LUMINOVIA_DAO_FIXTURE_SOCKET` to an isolated local PostgreSQL socket
with a disposable `lum_saved_dao` database. The saved filter test expects
the market views and a fixed authenticated actor. The confirmation test
needs the same actor and writable day and access relations for the
fixture run ending in `0001`. These tests roll back their transactions.
The notice test needs writable chat notices, one device per recipient
and both outbox relations with unique occurrence keys. The context test needs two connections,
a stable authenticated actor and a non-service fixture login. It checks
lock contention, UUID normalization, role restrictions and transaction
cleanup. The transaction profile test uses the same socket and the
isolated `postgres` database to verify direct and pooled connections.
Run these five checks with the Rust backend feature set above and
`--lib -- --ignored --test-threads=1` on that disposable cluster.

### Isolated DAO contracts

Use a separate local database named `lum_dao_contracts` with an empty
`private` schema owned by the test login. The ownership tests also require permission
to create `public.course_sessions`, `public.messages`, `public.document_versions`,
`public.job_claims`, `public.organisations`, `public.notifications`, `public.jobs`,
`public.chat_rooms`, `public.assignment_sessions` and `public.course_runs` in that disposable database.
An existing table aborts the test before any rows are inserted. Set `LUMINOVIA_DAO_FIXTURE_SOCKET`
to its absolute Unix socket directory. In `backend/` run
`cargo test --locked --features finance-db --lib -- --ignored --test-threads=1`
when both disposable databases described above are present. For the new
contracts alone, add the test name filters `payload_dao_reads`,
`pending_path_attempt`, `grading_keeps`, `selected_financial`,
`removal_details_preserve`, `slot_dao_locks`, `deletion_key_filters`,
`endpoint_arrays_keep`, `course_owned_selectors`, `chat_message_selectors`,
`document_links_resolve`, `reference_checks_preserve`,
`lifecycle_and_replacement_request_keys`, `job_appeal_selectors`,
`job_notification_arms`, `receipt_origins_keep`, `academic_scope_preserves`,
`course_and_job_projections`, `claim_notification_fingerprint` and `archives_keep_room` after the test options.

The test-only fixture builds tables with SeaQuery and binds row values
through the regular SQLx adapter. A collision with an existing table fails
setup. Each transaction rolls back on drop. These cases check runtime
bindings, row decoding and selection against minimal relations. They do
not install production views, policies or triggers.

## Release boundaries

The native storage-only profile serves application requests through Rust.
The [host preflight](native-only-preflight.md) describes its prerequisites.
Supabase initialization inputs, historical catalogue queries and test
fixtures serve different purposes. Deleting those files would not remove
an installed function. Inspect active consumers and grants before retiring
any installed routine.

The browser build and the CMS package step still use npm and Node in
`.github/workflows/automatic-cms-release.yml`. Legacy Edge sources remain
for compatible installations. A local Rust build cannot establish which
profile is active on KVM 1.

### Internal course fees

Refresh the reader projections before serving the updated API. The internal
course price stores a separate fee basis, rate and total alongside its price
calculation. Rust checks the amount against the schedule and the previous
fee before writing. A positive job-level fee requires one confirmed claim.
An older price without a fee retains a zero cost. No historic payments are
created. Internal earnings remain outside the portal invoice workflow.


The revision guard in the reader installer recognizes 44 distinct retired
statements across 37 views by their exact UTF-8 SHA-256 digests. Two
statements each require two projections. The organisation start-time
query also needs the claims projection, and the reconciliation query
needs both terms and gross amounts. All other pins belong to a single
projection. The current allowlists use the same builders as the DAOs. The authorized-reader predicate still applies to every match. These pins protect older callers during rollout. Retire them only after all such readers are gone. The period DAO has no inline signature allowance.

For 28 views the previous 33 statements were compared
byte for byte between revisions `5fd07786` and `af8a555`. A local
PostgreSQL 17.12 check substituted candidate text for `current_query()`
in the actual installer output. Each of the 28 views was checked against
36 current statements, 33 previous statements, all 69 with appended
whitespace and an unknown statement, with and without authorization.
All 7,784 comparisons matched. Another 705 checks covered the two claim
guards, the six source-specific assignment inserts, the profile lock,
occupied times and Academy boundaries. These checks isolate the guards.
Installed roles, callers and actual application traffic still require verification.

Academy offboarding now builds all 17 projections with SeaQuery. The offline psql transport uses fixed transaction directives and literal constants from the DAO only. Rust checks the complete stream before writing the terminal marker.

### Isolated restore utility statements

The recovery planner uses SeaQuery for catalog reads and writes. PostgreSQL utility statements for database creation, ownership, connection limits, comments and per-role or extension settings have no corresponding SeaQuery 1.0 builders. The fixed grammar is confined to `database_restore.rs` and `extension_restore.rs` in the migration-history crate. Identifiers are checked and quoted individually. Free-form values are hex encoded. Catalog argument strings serve as lookup keys only. Transaction boundaries and temporary table lifetime are explicit. The planner does not accept an arbitrary SQL command. Captured role definitions and native database dumps remain separate inputs to the isolated recovery tools.
