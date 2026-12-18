# Backend revamp status

## Native backend on main

Track the remaining work and acceptance evidence in [MIG-CLOSEOUT](migration-closeout.md).

See [Rust data access](data-access.md) for the DAO inventory, remaining SQL boundaries and Node dependencies.

The Rust request registry now supplies the HTTP routes, generated gateway
paths and the list of RPCs eligible for retirement. The storage-only
profile runs application commands in Rust. SQLx handles data access,
transactions and row locks. PostgreSQL retains access controls and
integrity constraints.

The course mail failure list and retry command share a Rust policy for
failed state, occurrence, Academy notice types and the three-retry cap.
The list loads receipts for up to 80 deliveries in one statement. The
writer locks the delivery before reading its retry history and accepts
an exact replay even after the delivery leaves the failed state. It also
checks visibility and recipient preferences before queueing a new retry.
Refresh the reader before switching the API to supply the occurrence
flag on `oversight_failures`.

### Native regression coverage

Run these profiles from `backend/` with the pinned Rust toolchain.

```sh
cargo test --locked --features finance-db,calendar-api --no-fail-fast
cargo test --locked --features h5p-runtime --bin luminovia-h5p
cargo test --locked --features revamp-tools --bin luminovia-release-check
```

The login handler tests inject reservation, Auth and profile results at the
service boundary. Invalid identifiers are rejected before reserving a pool
slot. The upload suite uses real Office archives and bounded scanner streams.
The H5P tests exercise request routing, origin isolation and file replacement.
Finance tests verify caller binding against a loopback Auth server, query
scope, cent arithmetic and permission-dependent forecast fields. A process
test verifies that missing storage credentials cannot enable an RPC fallback.

The calendar service has only a direct reader. Its route tests supply
snapshots in memory. The separately provisioned disposable database test
in `backend/src/bin/calendar/direct.rs` checks grants and active and revoked
capabilities. It requires its own isolated fixture and must never target a
customer installation. The regular CI run excludes this opt-in fixture.

These tests do not establish full equivalence for all legacy Edge handlers,
a production data upgrade or the effective deployment profile on KVM 1.

### Native route coverage and remaining host checks

The [generated gateway reference](native-api.md) lists 790 distinct RPC
paths. The application source review resolved 642 distinct RPC names
through direct calls, literal unions and the callers of `nativeRead` and
`callRpc`. All 642 appear in the registry. This comparison checks routing
coverage, not response parity or the active host configuration.

The storage-only packager compares the gateway's function names with
the entry points in both retirement inventories. Eleven function families
have native handlers. The retired twelfth endpoint, `human-recovery`,
returns HTTP 410 and the browser uses Supabase Auth for recovery.
The removal coordinator handles deletion preview, confirmation and
execution internally. The compatibility pre-request hook
`require_portal_access` is not a browser RPC. Rust checks access on the
native request path. The Auth password setup guard remains synchronous
with Auth writes.

Schema 5 excludes the Edge runtime and legacy scheduler. Transitional
packages still need compatibility sources. An installation requires its
own [preflight](native-only-preflight.md), route and trigger inventory
before retiring installed objects. A main branch commit is not evidence
of the profile running on KVM 1.

### Native application changes

Rust selects the original client brief by numeric revision ID, the latest
editing draft, the matching PDF and the current written review. Course
repeats and lecturer room succession share the same timestamp and ID
ordering. Job correction rechecks the lecturer under the claim lock.
Refresh the reader projections before switching binaries. Only the
workspace repeat query can read the scoped request candidates. The old
ws_repeat projection is revoked on refresh and retired with the other
superseded projections.

The Rust registry verifies licence history and selects the original
predecessor, the requested export and the licence referenced by a handover.
Review and summary use a single decision. The handover-artifacts command
checks both signatures, compares the approved target and terms, and
hashes the original handoff file for the receipt. The CLI keeps private
file access and registry locking. Deploy it with the matching
luminovia-academy binary.

The deletion preview reads course reference facts in one snapshot.
Rust classifies grading history, claim history and whether a weighted
policy is unused before preparing the deletion scope. For linked invoices
Rust checks submission state, review and payment history, series approval
and unrelated claims before including an ID in the preview. Database locks
and reference checks still apply.

Publication, withdrawal, attendance and planner commands stream the
scoped timestamps into Rust. The course preparation overview keeps the
first 250 runs by start and UUID, with unscheduled courses first. Linked
template courses retain their creation cursor and load the first start
for the selected page. Exam exports rank released grade revisions in
Rust after paging eligible learners.

Refresh the reader and writer before API activation. The workspace uses
`ws_pending_draws` and `ws_prompt_facts_v2` for pooled quizzes. Display
and scoring bind the next attempt number. The question query binds its
draw ID and the learner draft must match. Retire `ws_prompt_facts` and
`ws_draw` together after the previous API stops.

Matching notices supply the first start and last end from the authorized
job schedule inside the transaction. The writer verifies that the bounds
belong to the same job and cover its schedule. The exact statement guard
on `np_calendar_edges` exposes only the order of anonymous calendar events.
Refresh it together with the notice producer.

Readiness and start planning share a Rust schedule window for each run.
The checklist orders undated courses first and returns at most 250 rows.
Planning requires the original start between yesterday and seven days
from the observation time, with an end after the lower bound. Both paths
reuse the window for display. Refresh `start_run_index_v2` and its
dependent projections before starting the new API.

Learning reports use a date range to find candidates and stream the full
schedule into Rust. The earliest session in the viewer's time zone fixes
the cohort. Unscheduled courses use their creation date. Archive pages,
learning paths and JSON target labels share a batched Rust start selector.
Only scheduled customer disclosures load active session times. A missing
start keeps scheduled customer data hidden.

Refresh reader and writer before API activation. The affected projections
include `learning_runs_v2`, `academy_archive_sessions`, `paths_runs_v2`,
`paths_run_sessions`, `target_catalogue_fields_v3`, `target_course_times`,
`reader_release_inputs_v2` and `reader_release_session_times`. Retire old
views with `--retire-aggregates` after refreshing dependent views.

Withdrawal reviews and replacement listings select the earliest assignment
and job starts in Rust. Withdrawals use the original block, including
released days. Refresh the reader and writer before activating the API.
The new views are `release_claims_v2`, `release_items_v2`,
`swap_assignments_v2`, `release_session_times` and `swap_job_times`.
The optional website intake uses `intake_detachment` to read the facts for
the Rust detachment decision in a single statement. Refresh dependent
views before retiring the old views with `--retire-aggregates`.

The catalogue batches session times for the visible offers through
`library_offers_v2` and `library_offer_slots`. Quiz draws and draft saves
read `assessment_quiz_slots` independently of the redacted option positions
in `assessment_quiz_shape_v2`. Rust checks the course start against the
request timestamp before permitting either action.

Roster decisions and financial corrections resolve assignment starts in
Rust. Refresh reader and writer before API activation for
`correction_terms_v2` and `correction_active_assignment_sessions`.
Retire `correction_assignment_terms` with `--retire-aggregates` after
updating dependent views.

Publication review, candidate selection and invitation scheduling use one
bounded Rust schedule loader. Targeted invitations reuse the ordered
sessions throughout the locked command. Publishing an already staffed
draft checks material, deadlines and the internal roster without running
another candidate search. Fully staffed previews skip that search as well.

Academy assignment uses a single guarded statement for eligibility and
the calendar sweep. Rust gets course opening times and ordered anonymous
busy edges. It checks the course start and treats adjacent bookings as
non-overlapping. Refresh `academy_staff_boundaries` with the reader before
restarting the API because the exact permitted statement has changed.

Delivery records and personal statements share the Rust invoice ranking.
Non-interim items take precedence, followed by newest creation time and
lowest invoice UUID. Each path retains its existing visibility and status
rules. Delivery pages fetch active item keys for distinct claims in a
single request after pagination. History and edit checks skip that request.
Only finance users and the lecturer on the claim can read invoice keys.
Reconciliation selects the lowest linked customer invoice UUID in Rust
before loading all its item keys to detect grouped invoices across periods.

Refresh the reader and writer before API activation for `evidence_sessions`
and `evidence_invoice_items`. The latter accepts only the invoice lookup
statement. Retire `evidence_records` with `--retire-aggregates` after
refreshing all dependent views.

Training block reservations and final claim admission now read separate
streams of offer starts and unreleased assignment ends. Rust checks the
reservation deadline and any active assignment for the same module. Final
admission uses the earliest start and the actor's latest end after acquiring
the lecturer and job locks. The job context stays private to the writer.
Refresh the reader and writer together before restarting the API to install
`block_offer_facts`, `block_prior_windows` and `claim_rule_windows`.
The API evaluates the facts in Rust. Keep the separately guarded
`block_offer_slots` until every previous API process has stopped.
The corresponding legacy views are eligible for `--retire-aggregates`
after the refresh.

Exam readiness uses the same Rust decision for training management, the
course checklist, start alerts and confirmation that a course has no exam.
For each course and document, the newest student revision supersedes all
earlier copies, even if withdrawn or quarantined. Only a live, clean PDF
with a digest is available. The read projections supply version identifiers
and file status without object paths, filenames, hashes or document bodies.
Download authorization remains separate.

The learner exam screen, reservation and final submission also use the Rust
paper selector. Only enrolled learners with the appropriate course access can
submit. Pending deletion fences and already submitted exams block new
reservations. The deadline includes the latest personal extension and is
exclusive. The allocator checks it again after waiting for quota locks.
Existing successful submissions retain their idempotent response.

The files worker uses the same Rust selector during exam submission scans.
It pins one live student paper for the transaction. Lease and write guards
reject a removed, superseded or fenced paper. Refresh `--files-worker`
with the old files worker stopped before starting the new binary. The
`learning_worker_paper_versions` projection requires the scoped service
role and supplies no file contents or storage keys.

Refresh `timed_student_versions` and `assessment_paper_versions` with the reader.
These views require the exact learner queries. The draft metadata guard and
the prior-submission marker are internal to the projections. Once old API
instances are stopped and all writer views refreshed, the optional
`--retire-aggregates` operation can remove the superseded private views
`training_settings`, `timed_preparation`, `assessment_papers` and
`assessment_files` with dependency checks.

Refresh the reader with the old API and alert worker stopped. This installs
`training_exam_settings`, `training_paper_versions`, `timed_preparation_v2`
and `timed_paper_versions`. A pre-existing alert scope receives matching
views in the same transaction. The refresh revokes previous view grants
without touching the schedule or activating an alert login.

The inbox compares cancellation timestamps and event IDs in Rust before
loading the current reason and appeal eligibility. Chat ordering uses the
visible message after a personal clear and the room creation time only for
an empty room. Refresh reader projections before API activation for
`notice_claim_facts`, `notice_removal_keys`, `notice_removal_details` and
`history_room_activity`. The old list and claim shapes are excluded from
the active grants.

Rust also selects the default contact and timed exam upload by timestamp
and UUID. Grade policies, competency frameworks and assignment reviews
read revision keys before fetching the selected text. Both invitation paths
count the hourly and fifteen-minute windows in a single unordered pass.

Coursework and grading share Rust revision selection. The assignment list
pages attempts before attaching reviews. Eligibility considers the newest
attempt and its latest non-draft review. Grade exports page people before
selecting scores, and the weighted gradebook checks the current published
paper even when its learner has no released review. Completion combines
quiz attempts, certificate revocations, framework pins and levels in Rust.

Learning programmes and JSON planning use the same curriculum revision.
Portfolio lists fetch the chosen bodies by entry and revision while detail
and export retain history. Invitation workers and administrators share the
same Rust retry limits over their separately authorized activity streams.
These changes use existing projections and do not require new schema objects.

Rust resolves course boundaries for readiness, meeting edits, reminders,
ratings, repeat requests, enrolment and evaluations. Readiness paging uses
an indexed start and existence filters. Meeting writes verify the observed
boundary again. Lecturer assignment reports fold later sessions into the
course end without adding hours outside the selected reporting period.

Current grades, extensions, competency decisions, requirement status, mail
checks and material references use ordered rows with selection in Rust.
Written assessment lists page attempts before selecting authorized reviews.
Learners can only read released feedback. Refresh reader projections before
the API for `assessment_review_versions`, `assessment_review_current`,
`notice_grade_releases`, `start_run_index_v2`, `start_run_times`,
`start_meeting_target` and `start_meeting_times`. Existing alert installations
already expose the scoped training slots used by the maintenance process.

Course file search, copy and editing resolve the current metadata revision
in Rust. Only the selected, still-current payload is readable through the
ordinary file endpoint. The library resolves the pinned competency framework
in Rust as well. Refresh reader projections before upgrading the API.

Workspace detail and navigation stream the selected course's session
boundaries into Rust. The first indexed start remains the catalogue seek
key to avoid scanning unrelated courses when paging. Meeting links retain
their independent time-based access check. Refresh the reader before the API
for `ws_course_base`, `ws_course_times` and `ws_catalogue_index`.

PDF submission and upload preflight use the same Rust allowance selector
as timed exam scheduling. Written exam deadlines, learner lists and edits
use one latest revision per learner and paper. An explicit zero for a paper
overrides the general extension. The learner page is selected before joining
allowances so older revisions cannot repeat a person or consume page slots.
Refresh reader and writer before API activation for `assessment_clock`,
`assessment_own_allowances`, `assessment_text_roster` and `assessment_time_history`.

The timed exam schedule selects the latest allowance for each learner
before deciding when grading can start. Only managers see individual
allowances for enrolled participants. The signing path takes the session
lock before checking the lesson log revision, including earlier receipts
whose contents are outside the current lecturer's history.

Learning analytics chooses competency pins in Rust. Completion considers
the most recent assignment attempt even when no review has been released.
The planning tools and training handover read scoped session end times
instead of requesting a preselected end. Refresh reader and writer together
with the old API stopped before activating these changes.

Course workspaces and exam file downloads select a learner's current
time allowance in Rust, including zero-minute revocations. The selected
revision and deadline are transaction-local. Reads reject a newer revision
before serving extended access. Refresh the reader before the API to provide
`ws_exam_revisions` and `access_file_exam_revisions`.

The file scanner resolves extension, attempt, review and timed exam
allowance identifiers in Rust before calculating admission. It binds them
to the current transaction. Subsequent reads and writes reject changed
identifiers and deadlines, including a new review after admission.
Stop the old scanner and refresh the worker views before activation.
`learning_worker_window_versions` returns identifiers only.

Commission reports and the platform dashboard now use a shared Rust
selector for agreement and financial versions. A change to the agreement
alone preserves the previous financial snapshot. Open offers have no claim
and remain visible in reports. Refresh the reader before the API to provide
`commission_base`, `commission_versions`, `commission_terms` and
`commission_prices`.

The earnings snapshot, export and dated statement share the same Rust
amendment selector. Only confirmed assignments use amendments. Cancellation
records retain their original terms. Review requests are resolved by request
time and then UUID before the resolution note is fetched. Refresh the reader
before API activation for `earning_base`, `earning_versions`, `earning_terms`
and `earning_reviews`.

Weighted grading and competency decisions use the latest assignment
attempt and its latest non-draft review. Rust selects both before checking
release status, so an unreviewed resubmission supersedes old evidence.
Their distinct assessor scopes remain in `grading_attempt_history` and
`paths_attempt_history`. Replacement uploads derive the next document
version from `reservation_versions` under the document lock. Any contract
binding still prevents replacement. Refresh the reader before the API.

Learning analytics streams grade and non-draft review revision numbers
for the authorized roster. Rust selects one revision per course and learner
or submission attempt. Only the chosen scores and states are requested.
The report limit counts distinct records, so editing one grade repeatedly
does not exhaust it. Refresh the reader before the API to provide
`learning_grade_history` and `learning_submission_history`.

The curriculum catalogue reads up to 64 scoped course IDs at a time,
resolves revision numbers in Rust, then requests up to eight documents
in catalogue order. Copying a lesson compares the requested version
before fetching its content. Refresh the reader before the API to install
`materials_source_scope`, `materials_source_versions` and
`materials_source_payload` together.

Forecasts, internal dashboard revenue and staff reports select the latest
lecturer amendment in Rust. Staff reports resolve the latest matching
platform amendment independently, using only the ledger currency. The
reader exposes version numbers and selected amounts through separate
statement guards. Refresh both reader and writer before API activation.

Enrolment capacity checks use the single authorized run and learner from
`learning_pin_scope`. Rust pins the highest content and policy versions
under the existing course lock. No revisions means an unpinned enrolment,
while no authorized scope denies the request. The qualification passport
selects the most recent attestation per topic before fetching evidence.

Rust orders contract versions per lecturer for allocation, schedule changes,
imports, publication and notifications. Replacement offers reuse the same
validated chain and derive their first and last session from raw times.
Chat retention retries only fenced subgroups in chronological order, with
a cap of 16 failed bulk attempts per page before individual retries.

Rust resolves the highest accepted assignment revision for dashboard
fees, personal fee lists, assignment detail and confirmation documents.
One repeatable-read transaction reads the authorized version numbers and
then requests terms for the selected claim/version pairs. A null version
identifies the original assignment. Revised currency follows the revised
amount in the confirmation and its document hash. Session lists and
customer job titles use the unversioned index, avoiding duplicate entries.

Assignment reconciliation and exports resolve lecturer terms by version
and customer prices independently by creation time in Rust. Tied prices
use the lowest amendment UUID. Only readers with gross access receive
price metadata. Invoice lines still use their original amendment IDs.
Refresh the reader to install `reconcile_base`, `reconcile_versions`,
`reconcile_prices`, `reconcile_terms` and `reconcile_gross` together.

Direct corrections, change requests, invoice series and invoice submissions
share this Rust selector. Corrections select up to two distinct confirmed
claims before reading revisions so multiple revisions of one assignment
cannot appear as multiple lecturers. Submission locks claims before
resolving the submitting lecturer's terms and keeps the selected amendment
ID with the invoice. The series reader retains its independent case scope.

Refresh the reader and writer with the API stopped before switching versions. The
new assignment projections keep finance and customer access independent.
The reader limits revision data to the exact Rust statements that bind
selected versions. Refresh the reader again whenever those SQL constants
change. The former latest-only views lose their API grants. No stored
assignment, accepted document or payment record is rewritten.

Rust applies the same CV and full-block contract prerequisites to ordinary
lecturer bookings, targeted job notices and personal recommendations. An
account exemption still bypasses both requirements. Topic preferences
affect recommendations only. Browsing, general course announcements and
dashboard visibility remain independent. Job notices stream confidential
calendar boundaries once per recipient pool, before batching contract and
credential lookups. Event timestamps never leave the guarded query.

Refresh the reader and writer before API activation. The writer adds the
current CV flag to `np_people` and restricts `np_contracts` to opted-in
non-exempt recipients with a clean CV for actionable jobs. The reader
retires the duplicate `discovery_contracts` grant in favor of the existing
account-scoped `notice_agreements`. Its new `discovery_owned_index` keeps
dashboard counts separate from fee reads. Rust retains five sessions for
display and requests terms only for their assignments.

Offer schedules now use one Rust ordering by start time and session UUID.
The marketplace, replacement board, assignments, publication, email and
pricing paths keep delivery overrides attached to those sessions. Scheduled
matching includes the session identifier required by component pricing.
For editable offers the component preview uses exact fixed and daily
platform shares. Accepted compensation stays on the stored snapshot.

Refresh the reader before switching API processes. The scoped
`private.pricing_jobs` projection adds the fixed and daily share fields
and `private.swap_board` includes the capacity needed for component quotes.
The change adds no tables or stored routines.

All builds with `PORTAL_RUST_PACKAGE=1` use the isolated Rust runtime
planner to validate image pins and PostgreSQL evidence. The `mixed` profile
accepts a complete ordered history with a byte-matching proven prefix
or a verified installed baseline with later migrations. The package builder
compares that inventory with the final staged files. Storage-only profiles
still require the exact baseline and reject loose migrations. Legacy builds
without Rust retain their separate Node.js validator.

Releases with `projectionPlan: native-projections-v1` use a single sandboxed
`luminovia-reader --refresh-plan` call with the updated host controller.
Rust validates the locally selected logins and refresh order against the
embedded inventory. Operator-only selectors are excluded. The controller
checks the entire framed output before applying any script. Database sessions
remain separate, so a database error can still leave earlier steps committed.
Older signed readers retain the per-selector protocol.

The API requires the matching reader before activation. In particular,
`history_room_list.empty_room_created_at` supplies the private tie-breaking
fallback for rooms without visible messages. Rust orders rooms across all
decryption batches. The chat list no longer probes the system catalog or
depends on the order of an older view.

The workspace catalogue computes the latest end, elapsed count and nearest
future session in one Rust pass over the page's sessions. Compact cards omit
the next session. The first start and course ID still drive cursor pagination.
A course without sessions has a null end and zero elapsed sessions.

Dedicated Academy Premium routes and protected learning resources require
the verified full LMS module. Unknown module sets cannot grant Premium.
Internal organisations retain their separate activation checks. Refresh the
API reader and worker views together to apply the access filters to file
processing, launch requests and course notices.

Dashboard, forecast, lecturer reports and financial analytics now share
one Rust rule for assigning internal job revenue. Earliest active start wins,
with the claim UUID breaking ties. For each internal job in scope, Rust
streams the active sessions across all lecturers and periods. A claim
starting in December and continuing in January belongs to December.
Later sessions still contribute teaching time in the relevant period.
Each confirmed claim retains its fee. Duplicate claim IDs in amount
projections reject the report. An individual ledger price takes priority
over the job price. A missing price stays unknown.

Refresh the reader and writer before activating the API. The new views
are `forecast_confirmed`, `forecast_active_sessions`, `forecast_base_v2`,
`forecast_versions_v2`, `staff_finance_base_v2` and
`forecast_offer_inputs_v2`. Active session reads are restricted to the
forecast, staff and revenue queries. No stored prices are modified.

Published jobs use the same Rust vacancy calculation for forecasts,
operational queues and analytics. Each scope reads its own schedule.
`analytics_jobs_v2` and `analytics_job_times` require analytics access.
`control_jobs_v2` and `control_job_times` require job management access.
A session in the requested period makes a job a candidate. Rust checks
the actual first session, then subtracts every confirmed position.
Retire the preceding views with `--retire-aggregates` after updating
dependent views and stopping all old API instances.

Financial analytics derives each booking instant in Rust from the authorized
sessions already used to calculate teaching time. A prior-session existence
check prevents counting a previous period's claim again. A session crossing
the opening boundary contributes time only. Missing or duplicate claim rows
in the same read snapshot fail the report rather than silently changing
totals. The internal revenue anchor still covers other lecturers and periods.

Analytics reads revision numbers only where net amounts are visible.
Rust selects a single version per assignment and checks the result against
the session IDs. Both queries apply the same lecturer and organisation filters.
Refresh the reader before the API to provide `analytics_revisions`, `analytics_terms`,
`ws_catalogue_index` and `ws_detail_facts`. The workspace catalogue now reads
only the fields used for cards, details and teacher lookup. After old APIs
stop, `--retire-aggregates` can remove the superseded `analytics_claims`,
`ws_catalogue_facts` and `ws_details` views with RESTRICT.

Course planning and file reports now pass named arguments directly to
Rust handlers. The route registry supplies both the external and internal
request types. Each nested operation captures the parent path and switches
scope in one round trip, checks target authorization and restores the
parent scope even on validation failure. All writes stay in the original
transaction.

Company scheduling, group changes and assignment corrections now share
one Rust rule for client requests. A job without a client request passes
this check. A linked request must match both the course-job kind and the
current run. Missing values fail closed. Only scoped comparison flags
are transferred. The company list and change desk also share the same
staffing and publication status check for grouped offers. Invalid or
overfilled positions block the group. The company reader records a single
bit mask per session to detect duplicate and missing links across up to
20 offers. It retains only the scoped session IDs and coverage flags.

Install the matching reader before switching the API. It provides
`change_offer_facts`, `change_source_v4` and `organisation_offer_facts`.
After all old API instances stop, the optional `--retire-aggregates`
operation can drop `change_offers`, `change_source_v2` and
`organisation_schedule_jobs` with RESTRICT.

The company assignment list and change desk share the Rust restriction
for changes to a group schedule. Completed enrolments, active enrolments
without premium access, quiz attempts, exam documents and required exams
block changes. Both readers use the same set of anonymous course facts
under their own access scopes. Install the matching reader before the API.
The API needs `organisation_schedule_state`, `starts_at` on
`organisation_schedule_slots`, `organisation_course_jobs_v2`,
`organisation_course_claims` and `organisation_course_claim_times`.
Rust selects the lowest confirmed claim UUID and its earliest active start.
Only the company's own course slots carry a start time. Rust determines whether any session has started and whether
any start is still in the future while matching job and course slots.
A start equal to the observation time counts as started. An empty schedule
does not qualify for a group change. After all old API instances stop,
`--retire-aggregates` can remove `organisation_schedule_course` and
`organisation_schedule_facts` with RESTRICT.

The readiness checklist and alert worker order allocations, delivery
overrides and staffing in Rust. Confirmation digests use canonical UUID
ordering and the existing delimiters. Unconfirmed runs skip those digests.
No stored confirmations need rewriting.

Gradebook previews, publication and competency evidence use the same Rust
ranking for the current published quiz. Higher scores win, then later
submissions, then smaller UUIDs. The learner workspace reports the latest
score regardless of the best score. Both use the same timestamp tie-break.
The reader scopes attempts by course, subject and operation. Answers are
excluded. Grade publication still rechecks the submitted attempt under lock.
Preview and publication select the highest qualifying grade band even
when older stored bands are out of order.

Install the matching reader before the API to provide `ws_grade_attempts`
and the attempt ID on `ws_quiz_attempt_facts`. Retire `ws_best` with
`--retire-aggregates` only after all older API instances have stopped.

For completion status and certificate issuance, Rust decides whether
the current published quiz has a successful attempt. A quiz with no attempts
keeps the requirement open. Absence of a published quiz waives it. The
reader exposes the subject's result flags without answer content. Deploy
the matching reader before the API. Only after switching all API processes
can the optional `--retire-aggregates` operation remove `progress_quiz`.

The completion read combines pinned policy, review, competency and
certificate facts in one statement. Rust streams the attendance rows
and selects the last end time without a database sort. The LMS entitlement
request reads a single flag and navigation reads the syllabus only when
requested.

Course closeout reads participants and evidence for the current published
quiz, exam scores and clean submissions in a single scoped statement.
Rust matches evidence by learner and emits missing grades and submissions
after attendance issues. Install the matching reader projections before
switching the API. Only after every old API instance has stopped may the
optional `--retire-aggregates` operation remove `progress_closeout_people`.

The attendance summary reads the run list, roster and marks in one
statement. Rust counts runs and streams attendance into a maximum of
50 learner totals. The extra cursor row carries no marks. Material copies
read both revisions together and recheck the destination under lock.

For threshold checks, Rust binds the offset of the last allowed row and
the database returns at most one anonymous result. This also applies
to the enrolment API and integration worker under the course lock.
Actual reporting totals and operations that lock multiple records
continue to read their required rows.

The Rust H5P importer validates at most 20 questions before acquiring
the organisation and package lock. New questions use four scoped writes
for heads, revisions, audit entries and attributions. A single bank read
returns the current versions in package order through the Rust ID map.
Retries still compare each original revision and its attribution. Refresh
the command projections with the matching reader before enabling this
writer because the signed audit statement now accepts a batch of IDs.

Quiz, timed exam and written exam evidence share one read when requested
together. Rust computes the grades and aggregates pathway percentages
during the same traversal as report assembly. Each competency page loads
a given framework revision once. Course and pathway enrolments share the
membership lock sequence and the rule for preserving manual chat access.

Rust ranks withdrawal requests, account tokens and invitation failures.
Each list reads two disjoint ranges in one statement, bounded per range
by the public page size. The worker merges them by priority, time and UUID
before returning the page. Withdrawal case history uses resolution time
and the pending queue uses creation time. The cursor query reads one
extra row to detect another page.

Wiki pages and course templates use the same Rust limit of 20 links.
A separate target lookup in the same statement lets the worker recognize
an existing link even on older pages above that limit. Archive imports
check the exact request before considering other matching fingerprints.

The Rust course planner reuses the authorized origin within a single
locked series and reapplies it for each run. Replanning an independent
job sends up to 60 validated time pairs in one command. The reader and
writer share the exact statement for activity capture. Refresh the
command projections with the matching reader before enabling the writer.
Each inserted session must still produce one activity record.

Invoice submission locks the profile, actor and invoice in that order
in a single request. Enrolment reads the current membership and its
origin under the room lock. Deletion review fences all planned storage
paths in bucket order with one insert. The maintenance workers share
transaction setup while keeping separate role and timeout settings.

The Rust reader can compare [installed trigger bindings](rpc-retirement.md#inspect-installed-trigger-bindings)
with function definitions pinned by the native installers. The report
separates missing and changed bindings from unclassified triggers.
It never changes the installation.

Course readiness and start planning read authorized runs in groups of 32.
Rust groups the rows by run ID and calculates each checklist in the
original course order. Each query retains at most 4,096 rows per group.
If a query exceeds that threshold, its partial results are discarded and
the worker reads that dataset separately per run. Most datasets retain
a 50,000-row cap. The staffing query reads a combined stream of up to
150,000 session, position and assignment records per run. Rust limits
expanded matches to 50,000 and rejects overflow before saving a receipt.

Course confirmation, training overview, readiness and start alerts share
one Rust staffing calculation. It matches the job, session and exact time
window. Only positions missing a session reference can cover simultaneous
sessions by time alone. The receipt preserves the original timestamp text,
sorted instructor IDs and empty suffix for unstaffed sessions. The account
and alert readers keep their separate access scopes. Publication notices
also require matching start and end times for each linked session.

The LTI grade reader loads the first 100 results per selected line item
in one request, preserving name and subject ordering. Rust still counts
all graded entries, including those outside the displayed results.

Native portal planning requests pass their validated JSON value directly
to the account-token service. The compatibility worker still decodes its
wire envelope at the boundary. Both use the same permission checks and
transaction. The Rust account and company key paths now share a fixed
60-request window of 60 seconds per key, sampled after acquiring the
corresponding row lock. A negative active counter fails closed.

Company index, enrolment and participation requests enter Rust through
the direct HTTP adapter or the `company_integration_http` worker command.
Both validate the HTTP envelope before taking a connection and pass typed
commands to the repository. The native worker no longer accepts raw
`integration_course_index` or `integration_course_operation` messages.
Use the matching Edge adapter when updating the worker. On mixed hosts
with the integration worker disabled, those names still identify legacy
PostgREST operations.

The calendar planner picks an organisation label in Rust. Only callers with
customer visibility can receive the fallback name, and only when the
organisation name is absent. Update the API before the reader. The API also
accepts the older combined name column.

The Rust package verifier pins each mounted Supabase initialization script
and the read-only database inventory used by host maintenance. Profile 4
retains seven initializers. Profile 5 ships four. It omits logs.sql and pooler.sql because
the native stack runs neither Logflare nor Supavisor. It also omits
webhooks.sql, which installs pg_net and the HTTP trigger function.
The system database is still required by host maintenance.
Company webhook delivery uses the native worker. Complete older sets of six or seven
initializers remain readable during upgrades. The host updater removes a previous initializer
only when the installation recorded its path, the incoming native profile
omits it and its bytes match the pinned upstream script. A local edit is
preserved. The package verifier rejects additional backend SQL scripts. The builder omits the empty upstream development seed and
checks the packaged bytes against the bytes submitted for verification.
These build checks do not change installed database routines.

Training block imports select stored rows by organisation, source and the
external IDs in the request. Rust matches complete ordered session lists.
Identical schedules count once per job or unassigned run. A matching title
requires review and a different title produces a parallel-course warning.
A fully recognised package skips the native candidate scan. The 50,000-row
limit still applies to candidate sessions when a scan is required.

The company assignment reader now returns the earliest unreleased session
of a confirmed claim. Rust uses one clock reading for both the claim and
the overall course. A missing session or a start at or before that instant
rules out a change request. The API detects earlier reader views during
the membership lookup and can still consume their slot and start flags.
Rust orders rooms by activity, with ascending room UUID as the tie-breaker.
After a personal clear, the reader excludes hidden messages before it
returns the latest visible message or, for empty rooms, the room creation
time. That fallback stays out of the public last-message field. The compact
room list can skip the preview lookup for other rooms.

The Rust expense report takes the organisation name first and falls back
to the job customer name. The reader limits both fields to staff review
and withholds the job label when an organisation name exists. Personal
reports receive neither customer name.

Deploy the API before refreshing the chat and expense readers. During the
transition the API recognizes older views and uses their existing ordering
and customer labels. Both new columns are appended to their views.

Deploy the updated Rust API before refreshing the company assignment,
attendance and training block reader views. The API accepts both the
previous zero revision and an absent
revision for an unsigned lesson. The new views leave that default and the
public display of empty course codes to Rust. The API response shapes and
the database grants stay unchanged.

Rust now accumulates session durations and four cash movement streams
directly into report months. Each stream has its own row limit. Claim IDs
remain distinct and the first appointment still determines the booking
period. Expense options and training block review share the bounded reader.

Use the matching luminovia-academy binary with the handoff scripts. Its
registry planner prepares the canonical target for signing and returns
the verified target on read. The signing key stays with the caller.

Keep API, worker and database clocks synchronized. Rust compares licence
windows, publication deadlines, attendance and catalogue cutoffs against
the application clock. Lock-sensitive lease checks and deletion guards
still use database time. The files worker selects PDF rendering parameters
and the passport snapshot time. Storage-only bundles omit the public
Academy asset adapter and the Portal HTTP PostgREST transport.

The [schema 4 gateway](../../../deploy/hostinger/finance/README.md#native-gateway-without-the-edge-container)
runs without executable Edge functions, Deno or the Python mail relay.
Earlier compatibility profiles still use adapters. The standalone
[relay setup command](../../../deploy/hostinger/selfhost/README.md#create-configuration-once)
is part of the Rust maintenance binary.

The release packager builds the repository’s Rust migration-history tool in
the isolated Cargo workspace from tracked sources and its own lockfile.
The compose subcommand reads a bounded JSON array on standard input. Profile
4 expects the self-host file and native relay fragment. Profile 5 adds the
database readiness fragment and verifies the legacy scheduler digest before
replacement. Only the rendered Compose file enters the package.

Schema 5 removes the Deno service definition and the SQL scheduler fallback
from the packaged database health check. The Rust preflight validates the
readiness command. Rust timers own retention on installations that completed
the handoff.

Storage-only updates call the verified candidate's
`luminovia-maintenance --plan-activation-v2` under the existing transient
systemd sandbox before stopping services. The host supplies relative file
names, byte-match flags, the preceding inventory and image and site state.
Rust chooses the activation mode and identifies controller replacement
and web bind-mount recreation. It returns sorted Edge and delivery paths
from the selected runtime files. The controller checks both sets against
local ownership rules and records hashes from the verified manifest only.
Older controllers can still request the original `--plan-activation` output.
Missing support or contradictory output
stops the update before downtime. Ship the controller and maintenance
binary together. Mixed profiles retain migration-aware host planning.

Storage-only runtime image decisions use the verified sandboxed candidate's
`--plan-runtime-images` action before service restart. Rust receives only the
installed, candidate and declared service/image pairs, plus the reviewed and
removal-account flags. It returns whether runtime and database images change
and the names of changed services. The host checks that response against its
own rendered Compose inventory before acting on it. Mixed installations retain
the existing host-side image planning path.

The [deployment monitor](../../../deploy/hostinger/maintenance/deployment-monitor.md)
in schemas 4 and 5 reads installation and GitHub release evidence directly
in Rust. The previously installed systemd unit can reach it through a
compatibility launcher. The Python controller still handles installation. Installing a new unit or enabling the timer is separate
from building a release.

The [Academy operator](../../../deploy/academy/README.md#rust-only-installation-commands)
validates Ed25519 licence envelopes and reports seat and storage capacity.
The operator uses its own UTC clock for installation pinning, initial profile
admission, status and licence windows. It compares the stored validity dates
with the persisted terms and checks activation again before committing a
prepare or enable command. Expired licences can still disable access.
Every installation profile requires a pinned `luminovia-academy` operator
for writes, installation status and health inventory. Configure its absolute
path in `PORTAL_ACADEMY_OPERATOR_BIN` and provide the private PostgreSQL
socket to the invoking account. Health verifies the socket against the
inspected database container. Only disposable historical fixtures retain
the psql status and mutation adapters. Schema replay remains a separate
upgrade command using the database container's psql.
Storage-only health checks compare the installed ledger with the release pin
without unpacking a local SQL archive. The operator validates container
ownership and ingress before database access and computes the Academy
health report. Docker inspection and backup file access stay in the
local monitor. Rust also evaluates historical inventory facts. The duplicate
JavaScript monitor, licence transitions, handoff checks and public HTTP
client have been retired. The operator validates terms before signing and
verifies the resulting signature independently. Node retains private-key
handling and local file coordination.

The Rust Academy operator validates browser manifests, bounded inventories
and detached Ed25519 signatures. The operator receives the digest of the
original manifest bytes, the licence digest, signature and public key for
release verification. Rust builds deterministic stored ZIPs from the sorted
inventory and validates archive entries, bounds, modes, CRCs and names.
The index contains only ranges into the same archive that Node hashed.
The same Rust process checks the HTML entry point, PWA manifest, worker
cache rules, installation identity, known private credential markers and
the dependency inventory against the delivered files. Rust's
`--browser-clients` action emits the TypeScript and Python client assets from
the supplied OpenAPI contract. Archive verification compares their exact
bytes with the contract-generated assets. Legacy packages may omit both
client files; a partial pair is rejected. Both SBOM and
notices may be absent from older releases. A partial pair is rejected.
The operator compares the packaged catalogue and workflows with the
reference generated by the local build. Nonempty historic catalogues
require both a reviewed fingerprint and a detached signature bound to
the original manifest and archive. Node retains public-file I/O, pre-open path
checks, reference generation, asset approvals and private signing. The
native `--browser-inventory` action replaces the TypeScript inventory
generator. Its bounded JSON input supplies paths to the private module trace,
build output, locked modules and package lock, plus revision and edition.
The npm tree stays in the source checkout. The trace and staged lock remain
private to the build. Rust sorts dependency and shipped-file paths
deterministically. The previous generator used English locale collation for
dependency names and default JavaScript sorting for file names, so regenerated
SBOM and notice bytes can differ and require a fresh package signature. A
reserialized manifest is never substituted for signed bytes. Existing
packages keep their original ZIP bytes and signatures.
Regenerated packages require a fresh signature because the ZIP headers
can differ from older builds.

The Academy browser installer uses the matching Rust maintenance binary.
After signature verification, `--plan-academy-staging` binds the browser
release to its target, checks licence eligibility and builds the offline
plan. Under the maintenance lock, `--academy-exchange` checks the installed
receipt before replacement or renewal and identifies retries of an already
staged renewal. Only receipts and digests enter the exchange command.
The operator still manages the filesystem and checks the live licence
before swapping directories.
The API and identity worker count
each pending reservation once in Rust using statement-local tokens.
The database restricts which matches they can see. No contact details or
account creation times are returned by those two seat projections.

The native [forecast](../../../backend/src/invoice_repository/forecast.rs)
groups commitments and payments by month in Rust. Its pipeline module
handles optional scenarios. The older SQL inventory below describes the
historical comparison target.

Deletion previews resolve table permissions once per snapshot. Rust groups up to
eight UUID lookups and twelve reference checks per statement, streams row
fingerprints and preserves the existing digest order. Restricted tables still
expose only their review digests. Confirmation rebuilds the snapshot under lock.
Course and job previews stream related keys in groups with independent limits.
A single lookup maps submissions to all documents for each job or course.
The mail worker streams schedule facts and Rust checks publication eligibility.
Storage accounting streams byte counts and checks owner and installation limits
without exposing object names.

The Rust calendar checks requested sessions in start order for each run,
class, room and venue. Sessions that meet at an endpoint do not conflict.
If several conflicts apply, the response prioritizes a collision within
the run, then a shared class, then a shared room or venue. The response
keeps the caller's run and session order. Catalogue imports resolve up to
50 topic labels in a single locked lookup and reject ambiguous labels.

The Rust notice policy selects one scoped preference per optional event.
Forum replies use forum consent. Course questions and answers use chat
consent. Preparation changes, resource sharing and published quizzes use job
updates. The writer installer derives its learning event lists from the same
Rust mapping. Refresh with both reader and writer logins before upgrading
the API. A reader-only refresh preserves the previous writer grants.

Job matching processes up to 256 candidate accounts per batch. The writer
streams ordered start and end markers to Rust for lessons, unreleased
assignments, personal events and unavailable periods. Only the fixed
ordering query is authorized. Busy period timestamps stay in PostgreSQL.
Rust tracks overlapping periods per account, including periods that begin
in a break and extend into the next lesson. Account exemptions bypass the
contract check in recommendations and matching notices. They do not bypass
schedule conflicts, company blocks, audience limits or notification consent.
General course announcements remain independent of calendar availability.

For recommendations, Rust indexes contract versions once per teacher and
resolves each course using one version for its full duration. The highest
version effective at the first lesson takes precedence. Missing, revoked
or cyclic parent chains invalidate coverage.

Academy publication and chat release use at most three anonymous rows per
decision. A separate target marker distinguishes a course with no links from
a course that the writer can no longer access. Rust requires a session and
an eligible confirmed instructor for publication. Another confirmed assignment
or an active or completed enrolment preserves chat membership on release.

Academy instructor assignment checks conflicts in Rust under the existing
teacher and course locks. The reader returns ordered opening and closing
markers for the course and busy periods within its date span. An exact query
guard prevents the reader login from retrieving calendar timestamps through
this view. Closing markers sort first, so adjoining lessons remain possible.
The database exclusion constraint still protects concurrent reservations.

Stop the old API and refresh the reader before activating the new API. The
refresh revokes grants on the old conflict view. After all older
API processes have stopped, the optional `--retire-aggregates` script can
retire the former conflict, publication and chat reference views with
dependency checks.

Academy course chat creation reads the authorized membership set from one
cursor snapshot in batches of 256. Rust assigns manual membership to the
creator and course membership to each seeded user. An enrolled creator keeps
both flags on one row. Both writes use the scoped views in the room creation
transaction and must affect the complete batch before the audit is written.

Chat history uses a timestamp and message ID cursor. A context page includes
its visible anchor. Later pages exclude the boundary message. Reply previews
verify message versions and retrieve visible parents in one snapshot. Rust
decrypts a quoted message once per room within a batch. Hidden or removed
parents yield a null preview.

To check a specific installation, use the [routine inventory](rpc-retirement.md#measure-remaining-routines)
and compare its fingerprint with the retirement queue. A successful build
does not establish which routes are active on the host.

See the [service installation guide](../../../deploy/hostinger/finance/README.md)
and [host requirements](native-only-preflight.md). Building the binaries
does not activate this profile or remove installed routines. The sections
below describe earlier migration stages.

## Supabase client boundaries

In storage-only Edge packages the full Supabase JavaScript client is
excluded. The remaining transport adapters use the dedicated Auth and
Storage SDKs. Their requests are restricted to the configured gateway and
service path, and redirects are rejected. Shared SDK versions and integrity
hashes for both release profiles are listed in
`supabase/functions/_shared/deno.lock` for the runtime inventory.

Rust resolves the signed-in actor for ordinary file delivery. Academy
branding and Academy account creation use Supabase Auth for the session
and their dedicated Rust authorization checks, including during setup.
The mixed installation profile still packages the PostgREST adapters.
These changes do not switch deployment profiles or remove installed SQL.

## H5P runtime

The isolated [H5P runtime](../../../deploy/lms-content/h5p/README.md) has a
separate Rust binary and systemd service. Both `npm run build` and
`npm run build:native` produce only static browser assets. The portal update does
not switch the independent wildcard host to the new service.

## Native worker contracts

Native HTTP handlers pass login reservations, invitation metadata, LTI
roster queries, download requests and PDF input directly to Rust services.
Login reservations receive the identifier and UTF-16 password length only.
Logo and icon publication accepts validated PNG bytes without embedding
the image in JSON. The private socket still accepts its existing wire
format. Both paths use the same validation and authorization rules.

Native LTI handlers now pass registration, assertion verification, token
issuance, deep linking, grades and membership requests into the launch
worker as Rust types. Each command opens its own scoped transaction.
Protocol projections take parsed fields directly and require no database
connection. Native uploads check the multipart mode and byte limit before
reading the stream. Document requests reuse parsed metadata for both
authorization and storage grant validation.

Native file commands borrow the fields assembled by the HTTP service.
Upload leases, scan results, invoice uploads, LMS materials and download
receipts use the same Rust handlers as authenticated socket requests.
The socket parses bytes directly into each command type. Download grants
retain the 32 KiB envelope limit. A complete grant can be returned
without opening a database connection. Learning scans lock the same rows
in the same order using four groups of statements. The lock queries
return a constant instead of loading the contents of those rows.

Deploy the Rust API and workers from the same commit as the Edge adapters.
A native worker failure ends the request. Replaying a write through the
legacy RPC path could duplicate an enrolment or consume a second login attempt.

| Capability | Rust owner | Remaining boundary |
| --- | --- | --- |
| Portal HTTP aliases | The platform worker resolves the operation, method and credential class and checks action, record ID and version selectors | Edge enforces allowed origins and body limits, authenticates the bearer and forwards original request bytes |
| Company integrations | Rust validates the HTTP request before acquiring a connection and authorizes the operation under lock | [Direct company ingress](../../../deploy/hostinger/finance/company-ingress.md) serves HTTP over a dedicated Unix socket. Mixed deployments use the Edge adapter. |
| Sign-in | Entry worker normalizes the identifier and reserves the attempt budget | Supabase Auth receives the password and issues the session |
| LTI protocol | The private launch worker projects discovery and registration metadata, checks incoming RS256 assertions against the current deployment key and validates deep-link selection. It derives token lifetimes, scopes and pagination cursors | Edge supplies the configured audience over the authenticated local socket, signs outgoing launches and handles HTTP. Install the matching worker before enabling the gateway. The storage-only package excludes the WebCrypto verification fallback |
| LTI Advantage | Launch consumption derives resource and deep-link message claims, roster access and relative grade service paths. The roster worker checks the resource before allocating pseudonyms, then returns a bounded page, a cursor and a shared message template. The launch worker validates decoded list filters and pagination before reading grades | Edge supplies the configured HTTPS origin, signs the launch and returns protocol responses |
| Permanent deletion | Removal worker owns execution, upload fencing and confirmation | The native gateway checks the plan and verifies the operation ID, resource type and target ID on execution. A temporary outage after confirmation leaves the operation pending. Mixed installations retain the Edge adapter. |
| Role edits | Identity worker validates target, roles, expected state and company placement | Edge restricts the command name and target. The authenticated API enforces the actual permissions and concurrency check |
| Upload metadata | Files worker validates multipart fields, scoped targets, company contracts and chat flags, then selects reservation, scoped status and scan operations together. The same request checks the normalized filename and declared MIME against the Rust upload policy | Edge confirms the expected MIME from the actual bytes, checks for Office macros and reserves under the caller’s permissions. File contents stay out of the worker socket |
| Account and course participant invitations | Identity worker normalizes roles, organisation and class fields, email and retry ID without a database transaction | Edge forwards invitation fields only. Authorization and durable reservation precede Auth delivery |
| Website enquiries | Entry worker checks the form, consent, privacy version and submission ID | Edge checks the integration token, origin and request size |
| Attendance exports | API renders CSV from the authorized single-session roster and fingerprints the source facts | Edge rechecks access and records delivery |
| Assignment confirmations, earnings, attendance and completion PDFs | Rust formats authorized facts, applying locale and time zone where applicable | Edge embeds the text, rechecks access and audits delivery |
| Qualification passports | API produces localized lines from the same signed facts | Edge embeds the text and font into the PDF |
| Qualification and organisation contract downloads | Files worker matches the caller grant against the clean version, owner or organisation document, size and digest | Edge verifies streamed bytes and rechecks the grant before and after the audit receipt |
| Retired recovery alias | Storage-only Caddy returns 410 locally | Existing profiles keep the old ingress |
| Calendar subscriptions | Rust calendar reader handles the public feed through Caddy | Direct Edge calls in storage-only mode return 503 |

The native gateway embeds `backend/src/contracts/portal.json` directly.
The Rust loader rejects duplicate keys and unsupported methods and preserves
the ordered action methods for OPTIONS. The maintenance binary checks the
registered paths against the native RPC inventory before cutover. After
editing either contract, run `cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops -- --validate-portal-registry`
to validate the portal and accounts contracts.
GET route metadata can be reused for 30 seconds.
This cache excludes token routes, credentials, permissions and response data.

The storage-only archive excludes the legacy handlers for these branches.
Keep the source for installations that still use the legacy profile. The
[mail dispatcher](../../../deploy/hostinger/finance/native-notices.md),
[webhook relay](../../../deploy/hostinger/finance/webhook-delivery.md),
[Web Push worker](../../../deploy/hostinger/finance/native-push.md) and
[website listener](../../../deploy/hostinger/finance/website-enquiry.md)
ship as separately verified binaries. Each requires host configuration and
a deliberate handover before the corresponding process can be retired.

The optional website route uses `PORTAL_RUST_WEBSITE_INGRESS=1` in the storage-only profile. Keep the Edge sender disabled during native operation.

### Academy mail and webhook preflight

The [dedicated Academy override](../../../deploy/academy/compose.native-mail.yml) selects Rust for both SMTP relay and scheduled mail. It requires a separately provisioned per-installation mail worker, UID pin, private credentials and socket. It leaves the CMS rollout and unprovisioned installations unchanged. The native webhook executable can validate its local configuration offline and probe a mapped receiver through TLS without leasing or delivering events. These capabilities do not establish which binaries are live.

### Rust-only notification delivery packages

The default archive supports older installations. Set the build variable
`PORTAL_RUST_DELIVERY_ONLY=1` only after all three consumers have switched.
This storage-only profile skips the Node push and company webhook bundles,
the Python mail worker, and their legacy unit templates. The SMTP relay and
Supabase authentication remain available.

1. Install a compatibility release containing the new updater. It records
   hashes of the legacy delivery files. Earlier native controllers reject
   schema 2 of the Rust build metadata.
2. Provision the approved [mail](../../../deploy/hostinger/finance/native-notices.md),
   [Web Push](../../../deploy/hostinger/finance/native-push.md) and
   [webhook](../../../deploy/hostinger/finance/webhook-delivery.md) units.
   Drain and disable the corresponding old consumers before activation.
3. Enable `PORTAL_RUST_NOTICE_DELIVERY`, `PORTAL_RUST_PUSH_DELIVERY` and
   `PORTAL_RUST_WEBHOOK_DELIVERY` on the storage-only host. Verify the two
   active timers and the active webhook service before selecting the new
   package profile. Check external webhook schedulers separately.
4. Only then enable the delivery-only build variable. The updater removes
   previously managed source files only when their recorded hashes match.
   The Rust retirement planner lists mail, push and webhook worker files
   separately from relay files. The updater verifies each group against its
   own allowed paths. Relay cleanup requires the native relay handoff.
   Locally modified workers remain in place. The updater keeps their
   original hashes and checks again on later eligible releases. Restoring
   the exact managed bytes schedules cleanup on the next such update.
   Untracked files, private settings and installed systemd units stay outside
   this cleanup. Older updates that already discarded a hash cannot supply
   ownership evidence retroactively.

## Historical baseline

Reference revision: `9823c5aab6588d2a4e63e4ae0161b5288ab27e52` (2026-12-11).

The Rust programme branch starts with a reviewed discovery handoff. The reference
retains the existing application stack and released migration history.

## SQLx commission reports

The opt-in `finance-db` build adds Jiff 1.1.1 with bundled jiff-tzdb 1.0.0
(MIT or Unlicense). The service uses the job's named zone without consulting
the host's local settings. For open daily offers Rust resolves each occupied
local date up to one microsecond before session end. The existing integer
split calculator uses elapsed time for hourly rates. Accepted ledger entries
and applicable amendments take precedence over the current offer. Legacy
net-only records retain unknown gross and platform values.

The earnings fixture below also checks the two commission endpoints,
including organization isolation, the gross permission, an offer ending at
local midnight and its accepted ledger. Production routing remains unchanged.

## SQLx earnings reader

The optional Rust reader uses a single authorized snapshot for the detailed
earnings and compact export contracts. It chooses the accepted amount, applies
series and exception precedence, counts scheduled and non-superseded sessions,
and determines the delivery interval, review reason and invoice stage.
Existing visibility policies still execute in PostgreSQL. The deployment
views and route prerequisites are documented in the
[finance service guide](../../../deploy/hostinger/finance/README.md).

For parity checks use the isolated database and HTTP binary settings below.
Run `node scripts/finance-earnings-export-db-tests.mjs` both normally and
with `--from-kvm-baseline`. The latter seeds the previous installation
before applying pending revisions. The optional HTTP comparison tests
fictional owner, manager and company accounts plus an amended assignment.

## SQLx invoice reader

The optional `finance-db` feature adds SQLx 0.9.1 (MIT or Apache-2.0,
Rust 1.94 minimum) with the PostgreSQL driver, Tokio and native TLS.
The default library and `finance-api` alone retain their original dependencies.
The comparison uses fixed parameterized queries with runtime decoding.
It does not provide compile-time SQLx metadata or enable a production pool.

The adapter opens a read-only repeatable-read transaction, switches locally
to `authenticated`, binds the identity, session and assurance, then runs the portal
access hook. It requires active row security on both tables, an active actor
and finance management permission for all-owner requests. SQL retrieves
invoice facts and non-voided payment rows. The same Rust ledger used by the
HTTP snapshot computes all monetary values. Over 10,000 invoices or 50,000
payments fails the entire read. No partial totals are returned.

The optional receipt routes share the verified session and transaction setup.
They read one invoice or a creation-ordered page with its documents, claims
and non-voided payments. The cursor breaks creation-time ties by ascending ID.
Rust sorts claim IDs and determines paid cents and the latest payment. Each
child query accepts up to 50,000 rows. Missing profile or document access
fails the receipt read. Rust also handles the optional filtered history route. The reader fetches
each distinct document version once in the same snapshot. Unfiltered exports
in creation order use a cursor and one lookahead row. For ranked or filtered
reads Rust evaluates literal search, status, currency, labels and due priority
within the snapshot limits, then orders just the selected page of up to 80.
Requests over those limits fail as a whole. Leave production routing unchanged
until the direct reader has passed checks against representative volumes.

Run only on the owned, isolated PostgreSQL 17 test cluster with its Unix
socket accessible to the test process and the normal fixture variables set.
The fixture creates a temporary random NOINHERIT login, grants only the
authenticated role and removes the login in cleanup. A single physical
connection alternates scopes and actors after successful and denied reads.

```sh
cargo build --manifest-path backend/Cargo.toml --locked --features finance-db --bin luminovia-api --example invoice_db_probe
export PORTAL_INVOICE_DB_PROBE="${CARGO_TARGET_DIR:-backend/target}/debug/examples/invoice_db_probe"
export PORTAL_INVOICE_HTTP_PROBE="${CARGO_TARGET_DIR:-backend/target}/debug/luminovia-api"
export PORTAL_INVOICE_DB_SOCKET=/path/to/isolated/test/socket-directory
node scripts/lecturer-invoice-history-db-tests.mjs
node scripts/lecturer-invoice-history-db-tests.mjs --from-kvm-baseline
```

The fixture binary accepts synthetic identities and must never serve traffic.
The HTTP test runs the real binary and a local Auth stub. A temporary
restrictive policy requires the expected session ID and assurance per actor.
Build other feature combinations in separate target directories or run them
after the comparison to avoid replacing its executable.

The optional [direct HTTP configuration](../../../deploy/hostinger/finance/README.md)
verifies the supplied bearer through the configured Supabase Auth endpoint
on every overview request. The deployment still requires a dedicated pool
identity, an accessible socket and verification against the actual Auth
issuer. The default gateway path and public routing are unchanged.

## Native financial forecast

The Rust handler accepts POST requests to `/rest/v1/rpc/finance_forecast`.
Use ISO dates `p_from` and `p_until` for a half-open range of up to 367 days.
The default projection is `full`. The default pipeline probability is zero.
The browser modes require zero probability. All modes read a single
authorized snapshot and group amounts in Rust in the account time zone.

| `p_projection` | Confirmed assignments | Payments | Open offers and requests |
| --- | --- | --- | --- |
| `full` | Yes | Yes | Yes |
| `confirmed` | Yes | No | No |
| `browser_confirmed` | Yes | No | No |
| `browser_payments` | Yes | Yes | No |

Browser modes return paired lecturer costs for the client to calculate the
known margin when authorized. Other modes calculate it in Rust. Costs with
an unknown price remain visible as expenses. The previous RPC response
translator is compiled only for historical comparison tests.

Analytics and forecasts share the same Rust vacancy calculation. Offers
must start in the future and their claim deadline must still be open.
Every confirmed claim occupies a position. A claim needs an active session
to place its earnings in a reporting month. Multiple positions on the same
job are valid. Duplicate offer rows reject the calculation. Only available
daily offers need a schedule lookup. The forecast streams the bounded
session rows directly into the schedules of those offers.

Control Center uses the same Rust occupancy calculation with its own
job-management views. Its historical window includes past starts and
expired deadlines. It ranks the remaining jobs by start and UUID and
keeps the first 200. Preparation and feedback share one window query
with independent source limits. Each response counts once regardless of
the number of sessions or preparation items. An average is shown only
when at least three responses are present.

The forecast, price editor and component preview use the same integer calculation for percentage shares.
The lecturer amount is rounded to cents first and the platform receives
the balance.

## Published calendar windows

The browser reads published, unarchived `global_events` under existing row
policies for standard visible ranges of up to 93 days. It requests up to
50 overlapping rows ordered by update time and UUID, then constructs
the continuation from the final row and the REST count. The timestamp
retains its original precision. The management window, literal search,
nonstandard ranges and missing count metadata still use
`global_calendar_events`. A permission denial never starts a second read.
No database upgrade or production proxy change is required.

## Invoice links and CSV

Personal receipt links apply both owner and invoice ID filters with a one-row
limit. The unique key replaces an exact count on these single-record reads.
They share the payment and document checks used for the personal list.
Staff receipt links keep the explicit management RPC. CSV downloads reuse
the bounded raw payment reader with a fresh session check at each end.
They request the name and due date without document or claim details and
load notes for text matching only. Missing profile fields, incomplete data
and ambiguous management scope restart the export using the scoped cursor
reader. A denied request propagates without a second read.

## Payment history

The browser reads one visible invoice with up to 128 payments, including
reversals, ordered by creation time and ID. It compares the final ID with
a reverse-order embed in the same response. A visible parent with no children
means an empty history. A hidden parent, an unavailable recorder name or a
truncated embed requires the existing scoped `invoice_payments` RPC. This
can cost a second request for owners without access to the recorder profile.
Permission errors terminate the read. The response contract is shared with
the developer API. Both reads support cancellation.

## Invoice history

For unfiltered personal and staff histories, the browser reads up to 160 invoices
with active payments, profile, document version and claim keys. It checks the
full invoice count and final embedded keys before calculating payment sums,
latest receipt timestamps and due order. Each card retains the actual invoice
owner. Display batches of 40 share the same validated snapshot. The staff
reader requires at least two visible owners to distinguish a complete result
from silent restriction to personal records. Missing profile or document
relations, ambiguous scope and incomplete results restart at the
first ranked page. This costs an extra request on a cold large history.
Known paged histories go directly to the ranked RPC. Remotely filtered
lists still use server ordering on the first request. For wider
overviews the browser now reads the same raw invoice and payment fields
as the Rust reader, capped at 1,000 invoices and 32 entries per invoice.
It uses the signed-in account ID for the personal filter and the existing
table policies for access. The default PostgREST history route retains SQL payment sums until the
direct Rust reader above is activated. No SQL routine has been dropped.

The opt-in `finance-api` router serves
`POST /rest/v1/rpc/invoice_history_overview` with optional boolean `p_all`.
Configure the direct Supabase origin serving **both** Auth and PostgREST.
Never point it at the Rust proxy. Personal reads resolve the authenticated
user at `/auth/v1/user` before applying a fixed owner filter. The caller's
session and existing row policies apply to every invoice and payment read.
The adapter never uses a privileged key.

A single invoice read includes non-voided payment rows in ascending UUID
order and a separate last payment key in descending order. Rust checks
the exact invoice range and the last embedded key to detect both REST
limits. It sums decimal amounts as integer cents before calculating monthly
and lifetime results. Only `finance.manage` can see multiple owners under
the installed invoice policies. Management results with fewer than two
owners and empty personal results require the explicit upstream permission
check. Keep this policy invariant under review when changing table grants.
Incomplete or unsupported snapshots use the existing authorised overview.
Upstream denials propagate. No new migration or production routing change.

To compare personal and staff totals on disposable PostgreSQL data:

```sh
cargo build --manifest-path backend/Cargo.toml --locked --features finance-api --example invoice_snapshot_probe
PORTAL_INVOICE_SNAPSHOT_PROBE="$PWD/backend/target/debug/examples/invoice_snapshot_probe" node scripts/lecturer-invoice-history-db-tests.mjs
```

## Phase gates

| Gate                              | State          | Evidence still needed                                                                                                     |
| --------------------------------- | -------------- | ------------------------------------------------------------------------------------------------------------------------- |
| G0 — Reference and governance     | Open           | Full Linux launcher baselines, representative cross-domain fixtures and performance evidence.                             |
| G1 — Inventory and classification | Open           | Supported installer replay, complete inventories and classifications, and a reconciled responsibility and dependency map. |
| G2 — Behavioural contracts        | Waiting for G1 | Begin characterization against the accepted inventory and security boundaries.                                            |

## Verified preparation

Both technical leads reviewed their ten read-only work packages. The coordinator
checked the model assignments, parent relationships, package coverage, and the
existence of the source anchors across 46 files at the reference revision.
The label `reviewed` in [tasks.json](tasks.json) applies to the preparation brief.
The proposed tests and open questions travel with each package.

[The migration source manifest](migration-sources.tsv) records the version, path,
Git blob ID and SHA-256 of every tracked SQL migration at the reference revision.
It covers 766 files with unique migration versions. Hashes were calculated from
raw Git blobs so Windows line-ending conversion cannot change the baseline.

## Outstanding Phase 1 acceptance

| Evidence                                                     | Status                                                                                                                      | Work packages              |
| ------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------- | -------------------------- |
| Application surface, consumers and business responsibilities | Initial source anchors reviewed. Complete the operation and consumer inventory.                                             | P1-01–10                   |
| Released migration chronology and integrity                  | Source bytes and version identifiers recorded. Verify installer order, ledger, data changes, dependencies and supersession. | P1-11, P1-20               |
| Supported installer replay on disposable infrastructure      | Pending. Record exact PostgreSQL and Supabase versions, image digests, extension versions and resulting ledger.             | P1-11, P1-19, P1-20        |
| Active schema, RPCs, triggers, reference data and indexes    | Linux fixture catalogue extracted. Verify supported deployments, reference data and scheduler boundaries.                   | P1-12, P1-13, P1-15, P1-16 |
| Effective roles, grants, RLS, authorization and identity     | Fixture privilege and fictional actor checks passed. Complete abuse cases, installed API and pool behavior.                 | P1-14, P1-17               |
| Function classifications and responsibility matrix           | Pending reconciliation of active signatures, callers, effects and reviewed classifications.                                 | P1-01–18                   |
| Tests, editions, recovery and performance                    | Ten PostgreSQL suites passed. Complete full installer, restoration and performance acceptance.                              | P1-18–20                   |

The available Windows host ran the local launcher entry point with Node
26.13.1. Both `check` and `test` exited with code 1 at the Linux prerequisite,
before any stage started. The supported isolated replay and baseline suites
require a Linux environment with Docker and Compose. Use the repository-owned
isolated runner with fictional data. Keep unresolved classifications visible
and block any dependent migration until they are resolved.

## Phase 1 inventory at `01a7b2f`

The discovery baseline for this pass is Rust branch commit
`01a7b2f512d329649772b5e13e0a2bd8f2a9e8e6`, which includes main at
`26ee25ffc225bed3f53742fd3c2fdaaa3d90bea9`. The application, database and
operational workstreams were reviewed independently before integration.

- [Application inventory](application-inventory.md) records application
  entry points, known consumers and business responsibilities for P1-01–10.
- [SQL inventory](sql-inventory.md) records migration chronology, catalogue
  scope, authorization boundaries and open classifications for P1-11–17.
- [Operational evidence](operational-evidence.md) maps test, installation,
  recovery and performance evidence to P1-18–20.
- [Linux replay evidence](replay-evidence.md) records all 772 successful fixture
  migrations, exact export hashes, source-to-catalogue reconciliation and ten
  executed PostgreSQL suites.
- [Native Supabase evidence](installer-acceptance.md#native-supabase-replay)
  records a second replay on the PostgreSQL 17.12 Compose pin, the exact
  migration ledger and four isolated service probes. The API surface suite
  passed on a restored copy of the native fixture.
- [RPC consumer evidence](rpc-consumer-evidence.md) traces accounts, files
  and internal pricing operations to their known callers.
- The [machine-readable runtime cohort](reviewed-runtime-cohort.json) binds
  reviewed routines to the earlier PostgreSQL 17.6 fixture. It records
  23 `SQL_KEEP`, 2 `SPLIT` and 2,707 `UNKNOWN`. Of the unresolved
  signatures, 2,695 lack an individual review.

The three source manifests reconcile exactly with all 772 migration paths in
this Git tree. Each version is unique, and each Git blob ID and SHA-256 matches
the file's bytes. This establishes source integrity. The supported installer
ledger and each migration's effects require their own verification. A fresh
source inventory reports 748 syntactic call sites and 12 Deno entry points.

G1 remains open. See the linked inventories for the unverified consumers,
effective authorization paths and unclassified SQL routines. Do not start a
cutover based on discovery or successful tooling checks alone.

## Cross-team review

- Reconcile API aliases, wire formats and finance role filters with the active
  PostgreSQL RPC signatures before fixing compatibility contracts.
- Analyze course claims, capacity and immutable price snapshots together with
  transactional locking, idempotency and concurrent retry behavior.
- Verify current actor, MFA, pooled database identity, and Realtime visibility
  against the same authorization matrix.
- Use matching CMS, LMS and Academy fixtures for edition, entitlement, restore
  and retained-data upgrade checks.

See the [revamp roadmap](../../REVAMP_ROADMAP.md) for all acceptance gates.

## Verified Windows development increment

The [source inventory tool](../../../backend/src/bin/ops/source_inventory.rs) scans
a pinned Git tree and reports candidate RPC, Edge and Realtime call sites. It
keeps dynamic arguments visible. Static matches still require reconciliation
with the actual database catalogue and consumers.

The [catalogue exporter](../../../backend/examples/catalogue_inventory.rs) emits ordered
PostgreSQL metadata with a read-only transaction. Use it with the disposable
replay database. A synthetic PostgreSQL fixture verified stable output, two
function overloads, ACLs, RLS policy, trigger, sequence, and constraint metadata.
A complete installer replay and effective actor authorization checks are separate
acceptance requirements.

The Rust invoice matrix covers 23,835 amount and date cases. The framework
matrix covers 15,847 payment schedules. The final differential run against
the browser worksheet matched both matrices. The native integration test
now checks Gregorian calendar dates against Jiff, decimal values against
integer cents and malformed input against explicit expectations. The
browser and Rust suites consume the same independent invoice fixtures.

Run the backend checks without a JavaScript runtime.

```sh
cargo +1.100.1 test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --test framework_dates
```

These checks cover calculations. Deployment and authorization evidence
remain separate.

## Typed UUIDs and RPC catalogue reconciliation

The Rust crate includes separate types for user and organisation UUIDs. The
parser accepts the hyphenated wire representation with either hexadecimal case
and formats the same bytes in lowercase. The Windows build passed twenty Rust
unit tests, rustfmt, and Clippy with warnings denied.

The offline [reconciliation tool](../../../backend/examples/reconcile_inventory.rs)
joins static RPC call candidates to exact public routine names. It preserves
unresolved names, dynamic calls, separate overloads, and other source records.
Windows fixture checks covered deterministic output, duplicate routine identity
rejection, and UTF-16LE input with a byte order mark. The two inputs must come
from the same reference tree and intended fixture replay. Runtime argument
resolution, actor visibility, and external consumers require separate evidence.

```sh
cargo run --locked --manifest-path backend/Cargo.toml --features revamp-tools --example reconcile_inventory -- --source source.json --catalogue catalogue.json
```

## Opt-in Rust HTTP service

Build the loopback-only Axum binary with the pinned Rust toolchain. The default
library build has no normal dependencies. Existing portal routes continue to
use the legacy backend. The Rust service answers its own liveness route and
provides structured errors and server-generated request IDs.

```powershell
$env:LUMINOVIA_API_BIND = "127.0.0.1:8809"
cargo run --locked --manifest-path backend/Cargo.toml --features http-server --bin luminovia-api
```

From another terminal, request `http://127.0.0.1:8809/health/live`. The process
requires an explicit numeric loopback address and nonzero port. Requests that
reach the router have a 16 KiB body limit and a five-second deadline for body
collection and handler execution. The server allows up to eight seconds to
drain after a shutdown signal.

Initial Windows verification passed twenty library tests, two HTTP unit and loopback
tests, rustfmt, Clippy, opt-in feature enforcement, and executable-level checks
for GET, HEAD, 404, 405, 408, 413, and request IDs. An OSV query for the 46 crate
versions in that earlier lockfile returned no matching advisories at test time. Database
readiness, credentials, proxy integration, and container acceptance remain
work for the foundation gate.

### Private calendar adapter

Build with `cargo build --locked --manifest-path backend/Cargo.toml --features calendar-api --bin luminovia-api`.
This optional feature includes the loopback HTTP server. The default library
and the `http-server` build alone do not enable any Supabase connection.
For a dedicated test instance supply both settings through the process
environment before startup.

- `LUMINOVIA_CALENDAR_SUPABASE_URL` is the trusted Supabase API origin.
  Use HTTPS. Plain HTTP is limited to loopback IPs for local tests.
- `LUMINOVIA_CALENDAR_SERVICE_ROLE_KEY` is the server-only legacy service
  role JWT required by the existing snapshot RPC. Inject it through the
  operator's secret store. Never ship it in the browser or a client bundle.

With neither setting the route stays absent. Partial configuration fails
startup. The public path is `GET /functions/v1/calendar-feed`. The client
supplies a single private token in the query. Keep request targets and query
strings out of logs, traces and diagnostics. Only its SHA-256 digest is
sent in the parameter `p_token_hash` to the fixed Supabase PostgREST RPC
`calendar_subscription_snapshot`. The adapter fetches the ordered facts
again after rendering. Revocation, changed facts and upstream failures
suppress the feed. A shared client reuses connections and rejects redirects.
The ten-second lookup budget covers both calls. The transport budget for
this path is eleven seconds. The 16 KiB inbound body limit still applies.

The loopback tests use a fictional service and synthetic calendar facts.
No gateway route has moved. Before any switch, verify native permissions,
token revocation, actual proxy behavior, load and redaction against an
isolated Supabase stack. Stop the test instance or remove both settings
and restart to disable the route. No database or gateway rollback is needed.

## Upstream sync and routine classification

[PR #144](https://github.com/Luminovia-Training-Consulting/Luminovia-Management-Tool/pull/144)
brought `main` revision `c83799efc079730e3b26e59c594eee818c5085b9` into the
Rust branch. The current source tree has 770 SQL migrations. The original 766
migration blobs are unchanged. The [four additions](main-c83799ef-migration-additions.tsv)
record their Git blob IDs and SHA-256 separately from the historical reference.
The refreshed source scan found 746 syntactic call candidates and 12 Edge entry
points. The two financial parity probes still match all 39,669 cases.

The [routine classification validator](../../../backend/examples/routine_classification.rs)
checks complete, unique classification coverage for the supplied `public` and
`private` routine catalogue, including overloads and extension members. It
binds the classifications to the exact catalogue SHA-256 and lists all
`UNKNOWN` entries with an owner and question. It checks evidence references for
presence. Classification and evidence accuracy still require review.

```sh
cargo run --locked --manifest-path backend/Cargo.toml --features revamp-tools --example routine_classification -- --catalogue catalogue.json --classifications classifications.json
```

## Isolated PostgreSQL replay

The repository SQL fixture runner replayed the 766-migration reference on
Supabase PostgreSQL 17.6 in an isolated Linux guest on Windows. The reference
catalogue contains 9,400 objects and 3,128 grant entries. A disposable clone
then accepted the four additions at `main` revision `c83799ef`, producing
9,407 objects and 3,134 grant entries. These are SQL fixture results. The
full installer, retained-data upgrade cases, and API acceptance still need
separate verification.

The original SQL dependency exporter
recorded 12,796 scoped `pg_depend` edges on the 770-migration fixture. Its
PGlite check compared equivalent fixture schemata created
with different OID allocations. PostgreSQL does not track all dependencies
inside routine bodies supplied as strings, so those remain part of source
and runtime review. [PostgreSQL dependency tracking](https://www.postgresql.org/docs/17/ddl-depend.html)

The original SQL routine access exporter
recorded 8,184 routine checks and six schema usage checks for the three
Supabase API roles on the same fixture. Routine `EXECUTE`, schema `USAGE`,
PostgREST exposure, and row-level access each require their own evidence.
The two exports repeated byte-for-byte on the disposable PostgreSQL fixture.
These historical SQL results predate the Rust implementations of
[routine access](../../../backend/examples/catalogue_access.rs) and
[`catalogue_dependencies.rs`](../../../backend/examples/catalogue_dependencies.rs). Run the latter on the disposable fixture with

```sh
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db --example catalogue_dependencies -- "$PGHOST" "$PGDATABASE" > catalogue-dependencies.json
```

[PR #145](https://github.com/Luminovia-Training-Consulting/Luminovia-Management-Tool/pull/145)
synced `main` at `26ee25ffc225bed3f53742fd3c2fdaaa3d90bea9`. The current
branch includes 772 SQL migrations. A second disposable clone accepted both additions and produced 9,420 catalogue objects and 3,139 grant entries. Its [two additional source hashes](main-26ee25ff-migration-additions.tsv)
are recorded separately. The source scan now finds 748 syntactic call candidates
and 12 Edge entry points.

## Independent invoice contract fixtures

Thirteen [language-neutral invoice cases](../../../backend/tests/fixtures/invoice-contract.json)
assert independently specified values for both the TypeScript implementation
and the native Rust integration test.
Windows verification passed 23,835 invoice amount and date cases. Intentional
mismatches in temporary fixture copies proved that either implementation can
fail its independent check.

The 772-migration catalogue has 2,732 application routines. The
[reviewed cohort](reviewed-routine-cohort.json) covers ten invoice and access
routines with identical active definitions on the 770- and 772-migration
fixtures. Eight retain their authority in SQL and two have a proposed split
between Rust request preparation and PostgreSQL transaction guarantees. The
cohort is partial classification evidence. A complete classification still
requires the rest of the catalogue and its consumer and authorization evidence.

The Linux notification worker suite passed all 45 tests with the SMTP deadline
fixtures giving message construction time before the deliberate DATA stall.
Both alarm tests still interrupt real operations and the completion test retains
its separately bounded RPC expectation. The tests use fictional mail and
loopback or mocked transports.

## Internal course pricing cohort

Cross-team review added four exact internal course pricing signatures to the
[reviewed PostgreSQL 17.6 cohort](reviewed-routine-cohort.json). The two
public compatibility wrappers and the private authorized read stay in SQL.
The write is a split candidate for optional early input preparation in Rust.
PostgreSQL remains authoritative for validation, authorization, ordered
locking, conflict detection and atomic price and audit writes.

The catalogue-bound checker passed with 14 reviewed records and 2,718
unreviewed routines in this fixture. Equivalent textual UUID forms, claim
cancellation during saving, and effective permissions in the supported
Compose installation remain characterization work. The classification
does not change any routine, grant or route.

## Upstream verification on 2026-12-13

[PR #157](https://github.com/Luminovia-Training-Consulting/Luminovia-Management-Tool/pull/157)
integrated `main` at `567eaaf4fafcb7d7199be692a3fd058bc6a743a4`. Its
Rust-branch archive includes 774 migration sources and passed 418 targeted
tests in nine suites. The two migrations update finance projections and
the SQL takeover requirement check.

[PR #158](https://github.com/Luminovia-Training-Consulting/Luminovia-Management-Tool/pull/158)
then integrated `main` at `d6a3422a7ef2df5f9bfc9454d090be7863957470`.
The resulting Rust revision `6d0f32f49efe848c738da397d267bec717a895b1`
has 776 migration sources. The added changes affect account authorization,
company entitlements and assignment email delivery. The locked archive
passed 11 documentation and classification checks. Windows TypeScript
typecheck and 273 targeted application tests in eight suites passed.
The isolated Linux run passed all 47 notification mail-worker tests.

Both archives match every preceding migration byte. The four new Git blob IDs
and raw-source SHA-256 values are recorded in the [continuation manifest](main-d6a3422-migration-additions.tsv),
along with their versions and paths. Together with the three prior manifests,
it reconciles all 776 SQL migration paths at `d6a3422a7ef2df5f9bfc9454d090be7863957470`;
the migration tree at pinned Rust revision `959bbd90d7d949ee71d9b8d5d5a5306a98cbec6f`
is identical to that upstream revision. Versions are unique, and the blob IDs
and raw-source SHA-256 values match at the pinned Rust revision. This records
source integrity only.

A new static scan of the 776-source revision found 748 call candidates
and 12 Edge entry points. The dynamic source list retains 44 positions,
with two browser expressions moving to new line numbers. Earlier
catalogue and reviewed classification data remain tied to their exact
historical replay digests.

The first full Compose attempt at the 774-source revision stopped at
the mail-relay health check. An isolated read check reproduced a
permission error for the restrictive candidate archive mode. The QA
runner now preserves the tracked source modes and both relay files
passed direct reads as the container UID. The signed 776-source candidate ran with these source modes preserved
against the published 770-source baseline. Compose stopped at the
Realtime health gate. The running relay also exceeded its five-second
health probe timeout in that run. It had passed the direct source read.
Neither attempt reached the retained-data upgrade. The native upgrade
receipt, current catalogue and effective permissions are pending.

## 778-source fixture and Rust staging (2026-12-13)

The migration tree at `ce68ed5ad06682528bde5ce1b2c1366d59c7d4f9`
matches all five source manifests. The [latest additions](main-9e8c8a2-migration-additions.tsv)
cover the two changes since the 776-source inventory. Two fresh replays
used the pinned Supabase PostgreSQL 17.12 image and emulated Auth in an
isolated Linux VM. The second opened a fresh connection per source.
The course JSON offer suite passed. The permanent
deletion suite initially stopped after 24 groups when a permit expired
during repeated Docker exec calls. Running the unchanged test and its
dependencies inside the network-isolated database container, with local
psql transport for that container alone, passed all 44 groups. Neither
permit lifetime nor assertions changed. Storage metadata was emulated.
This does not exercise native Auth deletion or actual Storage objects.

The three exports from [the catalogue queries](../../../scripts/revamp/)
gave 9,429 objects including 2,737 routines, 3,233 triggers, 897 indexes
and 125 policies. The 12,824 dependency records and 8,211 role checks
matched byte for byte. The object comparison ignored only assigned OID
suffixes in internal foreign-key trigger names. Original SHA-256 digests
are listed below for identifying this run.

| Export | SHA-256 |
| --- | --- |
| Catalogue | `b2321d00ea4449ef52db77f97d58a7c27acd8adf4cb80ca394fcc6f92c07ad9c` |
| Dependencies | `0efc12c56bb34fe7a3239ad9f9d3b6d4d85787ec2dfef113abb0772bf48ef67b` |
| Routine access | `86b048fd6922c35fbfe657d67d09a8c5766160989708aee4e478b9802ab24676` |

Of 749 source candidates, 675 matched a unique routine name, 21 matched
overloaded names, 44 were dynamic and nine needed other handling. Name
matches do not establish signatures, effective authorization or external
usage. All five changed definitions still need semantic review. The
private review-cleanup trigger function had no execute rights among the
three measured roles. Only `service_role` could execute the course work
helper. Only `authenticated` could execute the batch preview and the two
internal pricing routines among these roles.

The Rust library now stages calendar rendering, portal route decisions,
website enquiry validation, company integration rules, attendance CSV
upload policy, confirmed deletion orchestration, lease handling, private
download receipts, scanner settings, bilingual qualification passport
lines and LTI AGS query and claim rules. Windows Rust 1.100.1 passed
89 library tests, two HTTP tests, formatting and strict all-target,
all-feature Clippy. The new rules have no live service adapters. At that revision the sole Rust route was `/health/live`.
Retain the existing application handlers and all migration history until
the full installer, retained-data upgrade, restore and compatibility gates
pass. The later upstream teaching-time migration is outside this snapshot.

## Platform split comparison

The read-only Rust calculation covers fixed platform totals and daily shares
for valid non-internal schedules. Its inputs are integer cents, distinct local
teaching days and elapsed microseconds. The authenticated reader must derive
these from a consistent authorised snapshot. Training supplements, actor
eligibility, accepted-claim snapshots and persistence stay outside this calculation.
No production route or writer changed.

For the fixed-total comparison, run the following query in an isolated migrated
database using psql with unaligned, tuples-only output and a single space as
the separator. Pipe its output into
`cargo run --locked --manifest-path backend/Cargo.toml --example platform_split_probe`.
The probe compares all four returned values. The reference on main at d9d0bed
matched all 25,000 synthetic rows. For daily rates see the separate comparison below.

```sql
with budgets as (
 select 1 + (n*7919::bigint)%1000000 rate, 1 + (n*1523::bigint)%5000000 total
 from generate_series(1,5000) n
), fixtures as (
 select rate,total,p,private.fixed_total_platform_split(rate/100.0,total/100.0,p/100.0) s
 from budgets cross join lateral unnest(array[0,total/3,total/2,total-1,total]) p
)
select rate,total,p,((s->>'amount')::numeric*100)::bigint,((s->>'total_amount')::numeric*100)::bigint,
((s->>'platform_total_amount')::numeric*100)::bigint,((s->>'platform_percent')::numeric*100)::integer from fixtures;
```

## Rust integration and pending reference through main #192

The signed Rust checkpoint `c8134fb545ab050a5b04e65be97b65236d621818`
adds exact decimal course-price decisions and opt-in staff contract review.
On Windows, `cargo test --locked --offline --all-features --all-targets`
passed 165 tests. Formatting and strict all-target Clippy passed. Rust checks
the returned bytes with SHA-256 and rechecks the grant around an audit
receipt. Authenticated route wiring, actual Storage and audit adapters,
transaction behavior and concurrent revocation still need integration tests.
The existing endpoints remain authoritative.

For a reproducible source check, run the following from the repository root
with the pending reference commit available locally.

```sh
cargo run --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-ops -- --source-inventory --revision 6dd22a5e8b3f2316c44099a0699915491d938b68
cargo run --locked --manifest-path backend/Cargo.toml --example runtime_inventory -- 6dd22a5e8b3f2316c44099a0699915491d938b68
cargo run --locked --manifest-path backend/Cargo.toml --features revamp-tools --example revamp_check -- docs/architecture/revamp/control
```

The syntax scan includes tests. It found 651 browser RPC, 91 Edge RPC,
seven Edge invocation and two channel candidates, plus 12 Edge entry points.
Compared with the 778-source inventory the additional literal call name was
`review_organisation_contract`. The company contracts screen calls the public
wrapper, which delegates to the private routine in migration 20261213161000.
Preserve the permission and transaction boundary. Dynamic dispatch, external
consumers and live grants remain open. The Rust inventory classified 65
content signals and 4,309 candidates. Neither scan authorizes removal.

Pending reference `01d211b360a8669d28a4d560835d4b5c42368a3b` includes
main #192. Its own manifest checker verified 784 Git blobs in eight manifests.
A fresh archive matched each Git blob. Type checking, 352 tests in the 13
changed UI suites and three inventory checker tests passed on Windows.
Five of six POSIX transport cases failed on Windows. The separate 780-source
emulated Linux replay stopped at the 120-second limit for migration
20261125150000. The cause remains unresolved. Full Compose, populated
upgrade, restore, rollback and independent gate approval remain outstanding.
Do not treat this reference or the portable ZIP as a verified fresh baseline.

The follow-up Rust reader requests at most 64 KiB at a time and requires
EOF at the recorded size. It cancels on overrun, premature EOF, read errors,
allocation failure or eight consecutive empty chunks. The combined Windows
suite passed 166 tests plus formatting and strict Clippy. The Storage adapter
must still enforce request limits and propagate cancellation.

### Read-only finance and daily platform splits

Build with `--features finance-api`. To enable the dashboard route, configure
both `LUMINOVIA_FINANCE_SUPABASE_URL` (direct upstream or the exact self-hosted
`/backend` gateway prefix, never a route back to the Rust service)
and `LUMINOVIA_FINANCE_PUBLISHABLE_KEY` (sb_publishable_ key). Leave both
unset to disable it. See the [KVM 1 comparison runbook](../../../deploy/hostinger/finance/README.md). Install the dashboard inputs migration on main first.
The repository forwards the individual caller's token to PostgREST for
each read. The loopback API can serve the grouped result at
`POST /rest/v1/rpc/dashboard_financial_summary`. Company summaries and
large datasets retain their database totals. No production routing or
write ownership changes are implied.

Run the native daily matrix without a database or historical routines.

```sh
cargo test --locked --manifest-path backend/Cargo.toml --features finance-db --test platform_daily
```

The test reconstructs all ten sessions across seven schedules using IANA
zones, 206 budgets and four rate units. A SHA-256 digest covers each
reference line in byte-sorted scenario, unit and ascending budget order.
The reference uses PostgreSQL 17 decimal division of the remaining fee
by the course quantity, rounded to two decimals. Each line contains
lecturer rate, lecturer total, platform total and platform basis points
as space-separated integers or the word `invalid`, followed by LF.
The original comparison remains reproducible from the archived Git
revision `9154851`. The current test has no PostgreSQL runtime dependency.

All 5,768 daily cases matched PostgreSQL 17, including 16 invalid budgets.
Intermediate decimal rounding for hourly and teaching-unit divisors matters
even when final amounts are rounded to cents. The caller must supply local
session dates resolved in the course timezone.

### Training add-ons

`platform_split::components` computes quote lines and totals for a trusted
snapshot in integer cents. The adapter must validate labels, reasons, source
IDs, currency and the 366-day local end-date limit before resolving exclusive
end dates and mapping any physical-session overrides. Once covers assignment
and fixed-total items. Thousandths covers kilometres and agreed quantities.
Five unit tests cover arithmetic and invalid inputs. A database comparison
for these add-ons and a transactional write adapter are still outstanding.
The existing financial records and trigger remain authoritative.

## Consolidated reference through main #200

The combined preview at tree `8117d410f40434a8c88380337bacb2159e51cf9b`
includes Rust #199 and #201. The `src` and `supabase` trees match
`0ce87acd3958da39eebc524470b520b77db4e858`. The 786 migration paths,
versions and Git blobs agree with the ten SHA-256 manifests. The static
caller scan, including tests, found 651 browser RPCs, 91 Edge RPCs, seven
Edge invocation sites and two channel candidates. It cannot resolve external
callers or rule out dynamic dispatch.

Run these from the repository root with a full commit ID and two trusted,
immutable export directories. Each directory must contain `catalogue.json`,
`catalogue-routine-access.json` and `catalogue-dependencies.json` from the
same disposable replay. Verify provenance and content hashes independently.

```sh
cargo run --locked --manifest-path backend/Cargo.toml --example migration_history -- "$REVISION"
cargo run --locked --manifest-path backend/Cargo.toml --features revamp-tools --example routine_access -- "$BEFORE" "$AFTER"
```

The migration report identifies 426 dynamic SQL candidates, 307 notification
sites at file granularity and six files containing unparsed statements.
All rows require review. The routine comparison reproduced three additions,
two definition changes and seven additional direct dependency edges between
the earlier 776 and 778 fixtures. Those observations cannot establish current
privileges or authorize retirement of any routine.

The Rust workbench calculation consumes validated, authorized cents.
Decimal wire conversion still needs parity tests at the JavaScript precision
boundary. Dashboard inputs require explicit nullable keys, string scopes and
object rows. The new tests reproduced unsafe cancellation and missing-field
acceptance before the correction. They now verify each input and running
total. No production routing, migration retirement or release approval
follows from these checks.

### SQL calculation retirement on main

The Rust workspace is on main. The deployment still calls PostgREST for
authoritative operations. For an isolated migrated test database, run
`node scripts/sql-calculation-db-tests.mjs --inventory` to identify active
routines, views and generated columns in public and private. Metadata
includes trigger bindings and access information. No customer rows are
included. Run without options to verify the recorded fingerprints.

The replay through 20261213180000 covers 2,752 active objects. The fingerprint
check tracks 553 arithmetic or numeric candidates plus 130 additional definitions
with aggregates. The latter include the payment sums in private.invoice_records.
Run `node scripts/sql-calculation-db-tests.mjs --review` in the disposable
database test environment to list each candidate once.

| Signal | Immutable | Stable | Needs context | Total |
| --- | ---: | ---: | ---: | ---: |
| Arithmetic or numeric | 19 | 199 | 335 | 553 |
| Additional aggregate | 3 | 91 | 36 | 130 |

Only functions without detected writes, locks or dynamic execution enter the
first two columns. These are PostgreSQL volatility declarations. They cannot
establish that a function is safe to run on the client. The immutable set
includes fee splits and period validation alongside document validators.
Check write dependencies, delegated calls and access rules individually.
Counters, date differences and row counts can all produce technical matches.

The Control Center default CSV now consumes the same browser payment inputs
as its table. It calculates margins from priced fees after a fresh scoped read.
The full forecast remains available for legacy spreadsheets. Both first-stage
monthly grouping and the optional full scenario still use SQL.

An empty
candidate set alone cannot demonstrate removal of all business calculations.
Compare outputs and permissions against the running implementation before
switching callers. After a reviewed retirement, inspect the diff produced by
`node scripts/sql-calculation-db-tests.mjs --baseline` before updating
`scripts/sql-calculation-baseline.json`.

The KVM updater verifies the complete ordered migration inventory and file
hashes. Removing historical files leaves installed functions in place and
breaks replay. Replacing that inventory requires both a verified bootstrap
for new installations and an upgrade from the installed schema that preserves
existing records and rollback capability.

### Invoice calculation and the KVM upgrade rehearsal

`backend/src/invoice_ledger.rs` accepts a complete actor-scoped invoice
and payment snapshot. It excludes voided payments, retains cash on cancelled
and rejected invoices, and keeps the twelve most recent populated months per
currency. Its label order is bytewise. The live invoice RPC and permissions
remain in place until the transactional reader and routing are verified.

The standalone Rust tool under `scripts/revamp/migration-history` stages a
pinned archive and later SQL files in a new directory. It preserves source
bytes, version order and digest validation. It does not replace the live
updater or bypass operator review. To reproduce the check from the repository
root with Rust 1.100.1, the installed release commit available in Git and a
disposable Portal test container configured as for the SQL suite, run

```bash
set -euo pipefail
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
git archive d9d0bed61cd7f353cf1437b9d63b106dcf0330d2 supabase/migrations | tar -xf - -C "$stage"
cargo build --locked --release --manifest-path scripts/revamp/migration-history/Cargo.toml --target-dir "$stage/target"
tool="$stage/target/release/migration-history"
"$tool" pack "$stage/supabase/migrations" "$stage/base.gz"
node scripts/revamp/check-staged-upgrade.mjs "$tool" "$stage/base.gz"
```

The check compares each restored file with its checkout counterpart before
execution. It performs a clean replay and a second replay with fictional
invoices, payments and document metadata inserted at the 784-file boundary.
It verifies the records, actor access, existing reports and new financial
inputs after upgrade. The fixture emulates Auth. It does not validate live
Storage objects, SMTP or the VPS recovery procedure.

## Compact source compatibility

The Node reader checks the decompressed Rust archive against the reviewed
d9d0bed6 digest and all 784 individual paths and checksums. The CMS packager,
maintenance inventory, native upgrade candidate staging, Academy installer,
startup digest and Git preview comparison accept this prefix and later SQL.
The preview compares Git blob identities in bulk. It rejects changed history
even if its physical representation changes.

The portable ZIP and generated API inventory use the same ordered sources.
The Git manifest check supports a fresh repository without individual old
blobs. The local supervisor stages a private CLI directory for packed sources
and checks its digest before start and database push. The staged upgrade test
compares that directory and the Rust output byte for byte with the inventory.
Both the staged Rust tree and the compact source now run the SQL inventory
on fresh databases. The populated d9d0bed6 upgrade reads directly from the
compact source. Historical fixtures use the same ordered names and support
a version ceiling, individual source reads and upgrading to the latest version.
The bb322746 retention fixture expands the SQL into a temporary directory
to exercise the installed updater's transaction envelope.

The restore witness and the M3 and M4 review commands can read the pinned
archive plus newer sources. On KVM the installer, backup and reset commands
still require the **expanded release** at the installed source path. Never
substitute a compact Git checkout there. Backup verification still needs to
match applied versions and the original source bytes.

Git stores the historical prefix in `supabase/migration-history.gz`.
Consumers requiring individual SQL files use expanded release inputs.
Packing source does not retire any PostgreSQL functions.

### Native Edge boundaries and update inventory

The identity worker accepts `mail_test_input` for SMTP and IMAP requests.
The caller cannot provide a recipient. Auth supplies the confirmed address and
the queue operation checks administrator access. The native LTI score writer
validates subject and timestamp before persistence.

Storage-only packages omit the legacy invitation parsers and file evidence
queries. For mixed storage-only packages the Rust `release-runtime`
planner reads `RETIRED_EDGE_MODULES` from the exact standalone updater bytes
staged in the release. It checks paths and required entrypoints before
returning the exclusions. All storage-only profiles now build the runtime
inventory in Rust. The transitional Edge profile uses the unchanged Compose
file. Profiles 4 and 5 use the rendered one. All three require pinned images,
the verified installed baseline and matching PostgreSQL 17 compatibility
evidence. The packager checks that the original inputs staged unchanged
match the bytes used for those decisions. Only releases that allow SQL
replay still use the JavaScript inventory path.

The installed controller remains self-contained. A successful update records the verified Edge hashes
in local update state. A subsequent full storage-only update removes an absent
listed module only when its path and digest match the previous installation.
Untracked or locally edited files and files from a pre-inventory installation
remain in place. The compatibility profile still ships the legacy adapters.

For approved storage-only handoffs, the native `--edge-retirement` planner
returns sorted groups of Edge modules eligible for omission. The standalone
update controller pins the reviewed digest for each group and verifies that
digest before using a group's exclusions. The controller records the original
hash of each locally edited adapter in `deferredEdgeHashes`. A later update
can retire it only while the corresponding handoff is still approved and
the local bytes match that original hash. Partial handoffs keep shared
adapters until all dependent routes have moved.

Rust uses one upload mode definition for request admission, archive type
and reservation fields. Unknown queries cannot reserve general documents.
The files worker now selects the authorization operation and parameters for
course documents in storage-only mode. The Edge handler still authenticates,
reads storage, invokes the private renderer and rechecks access before release. LTI AGS
line item URLs come from the configured platform endpoint and matched route.
Rust verifies item identity and parses time values. The identity worker
classifies explicit Auth invitation refusals using status and code only.
Inconclusive delivery remains reserved when the worker is unavailable.

Private Rust workers validate direct account creation metadata, academy logo
and icon version parameters, and LTI membership query parameters. These
operations run before a database connection is acquired. The account gateway
passes only allowlisted scalar metadata to the identity worker and keeps the
password in the Auth flow. The launch worker receives ordered query pairs to
detect duplicate role, limit, resource and cursor parameters.

Contract reviewers can request a specific pending PDF through the native
`contract_registration_candidates` route by passing `p_user_id` and
`p_version_id`. The filtered response includes the owner, document, version,
SHA-256 and filename for the file worker to verify. Omitting the version
preserves the original list response. The download checks this grant again
on either side of the audit write.

The launch worker validates LTI registration grants before the Edge adapter
imports the public verification key. The public Academy manifest and image
query are projected by the files worker from public branding metadata.

In the storage-only profile, the Academy manifest, Apple icon and public
versioned icon requests now go directly from Caddy to the Rust API. The
native image reader returns the stored PNG bytes without converting
the image to a base64 JSON value. The private file gateway remains
responsible for authenticated writes and downloads. Compatibility profiles
continue using the Edge adapter for public PWA reads.

In storage-only mode, file and document adapters obtain the admitted actor
from Rust via `portal_access` with `p_include_actor`. Existing callers still
receive a boolean by default. Lecturer invitations use `reserve_invitation`
with `p_invitation` for normalization, reservation and delivery decisions.
Supabase Auth handles delivery after the transaction commits.

The files worker validates PNG chunks, checksums and bounded zlib scanlines
for avatars, logos and app icons. The publisher checks the bytes again before
writing. The storage-only package omits the JavaScript PNG parser. The file
adapter streams course source PDFs with the grant's byte limit and verifies
the digest before audit and final authorization.

### File policy and document output

The files worker classifies the twelve scoped upload modes and three LMS
download modes. It checks multipart requirements and returns the byte limit
before the adapter reads a file. The scanner target comes from deployment
settings. Rust validates the scanner policy and the UTC definition timestamp.
A failed policy lookup or stale scanner receipt blocks promotion.

In storage-only mode, the private `render_pdf` operation produces assignment
confirmations, earnings statements, attendance reports, completion records
and qualification passports. It accepts authorized text lines and presentation
metadata only. Krilla and Rustybuzz use the embedded DejaVu Sans font.
The worker permits two concurrent renders, with a 500-page and 5 MiB output
limit per PDF. The private request envelope remains limited to 4 MiB.
A missing glyph returns the existing HTTP 422 error. Files are released only
after the handler rechecks the caller and the original document facts.

The mixed deployment retains the Deno PDF implementation and its packaged
functions tree. Schema 4 and 5 storage-only releases do not package the
`supabase/functions` source tree; the Rust renderer embeds the reviewed
DejaVu font. They ship its license and provenance at
`deploy/hostinger/licenses/DejaVu/LICENSE-DejaVu.txt` and
`deploy/hostinger/licenses/DejaVu/README.md`. This preserves the font license
with the native PDF implementation. On older installations, unrecorded
JavaScript files may remain on disk without being loaded. This packaging
description does not imply a live rollout.

### Recovery, private objects and lecturer invitations

The old recovery URL returns HTTP 410 at the Rust API and the self-hosted
compatibility router. There is no separate recovery worker to deploy with
the Supabase CLI. Password recovery uses Supabase email Auth.

The native worker limits both declared and streamed response sizes. Auth
and invitation responses use temporary buffers cleared on drop. Object
verification can stream directly into SHA-256 without a second file buffer.
The storage tests exercise local HTTP transfers including truncated and
unterminated bodies, wrong checksums, and different kinds of HTTP 404.

For lecturer invitations the native reservation binds the normalized email,
display name and idempotency key before sending. A retry of an existing
reservation does not send again. A successful Auth response still requires
a recorded completion. Worker tests cover the HTTP boundary, callback URL,
reservation replay, ambiguous delivery, and failed completion. Mixed releases
still use their own invitation handler and tests until the gateway switches.

### Native release boundaries and mail administration

The release workflow checks the cumulative package, storage, delivery,
no-Edge and native Compose switches before building. Profile 5 renders
Supabase services with the Rust relay, a readiness-only database probe and
no Edge service. The real Compose input is exercised in the Rust planner
tests. The native package takes only the entrypoint and Envoy bootstrap
from upstream. The listener and cluster definitions come from selfhost.
The installed monitoring service invokes luminovia-maintenance directly.
Older systemd units can still use the fixed launcher at the original path.
Host administration tools remain separate from application workers.

Native mail status checks the same authorized transport view as settings
without fetching addresses or test history. HTTP and worker IPC share one
typed mail command parser. The SMTP recipient comes solely from confirmed
Auth data. Unknown relay diagnostics and ambiguous signatures are rejected
or redacted. The transitional Edge tests remain until mixed installations
have switched. Building this profile does not switch the live host.

### Native account delivery and push verification

A new account reservation authorizes one delivery. Corrected invitations
keep the reviewed role, display name and organisation. For company invitations
the gateway compares the claimed dispatch, address, name, organisation and
idempotency key before contacting Auth. A correction also binds the new
invitation ID. Unknown reservation states fail closed.

The Rust push tests decrypt an encrypted record as the subscriber, verify
the VAPID signature and audience, and check mixed DNS answers, retry dates,
lease identity and completion errors. They run offline. The browser service
worker still handles the current device binding and notification clicks.
These tests do not establish that a production provider accepted a message.

### Retiring the hosted schema reset

The reset service rebuilds the legacy database by replaying migrations.
Storage-only packages omit its Python executable, socket and service unit.
Profiles 4 and 5 also select the fixed HTTP 404 handler in the web service
configuration. The Rust installer checks new input inventories separately
from evidence of an older installation that shipped the disabled service.
This packaging change does not operate on a running database or remove
systemd units from an existing machine.

The storage-only browser build omits the reset form and hides its navigation
entry. Scoped deletion remains available to eligible administrators. Mixed
builds retain the original form and explicit confirmation. The route tests
load roles and profiles through the session directory contract in both
profiles.

### Account reservations

The account gateway uses the identity worker's local projection to select the
account or company participant reservation. Only Supabase Auth receives the
password. The gateway returns a limited receipt on replay. A pending creation
requires an existing Auth user matching the approved reservation and email.
An Academy correction also checks the replacement address before sending.
