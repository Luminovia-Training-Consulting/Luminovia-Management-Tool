# Native KVM 1 finance and calendar service

## Direct portal API ingress

Direct Rust portal routing is a strict storage-only opt-in for KVM 1. Set
`PORTAL_RUST_PORTAL_INGRESS=1` in both `web.env` and `selfhost.env`, and keep
`PORTAL_RUST_STORAGE_ONLY=1` enabled. The Caddy ingress and the platform worker must use the
same portal origin and installation identity. In `/etc/luminovia/finance.env`,
set `LUMINOVIA_PORTAL_ORIGIN` to the exact value of `PORTAL_APP_ORIGIN`, and set
`LUMINOVIA_PORTAL_INSTALLATION_ID` to the same value configured as
`LUMINOVIA_INSTALLATION_ID` for the platform worker. Do not enable this ingress
on the Academy API profile or a non-storage-only deployment.

The direct Rust router handles both token endpoints,
`token_planning_targets` and `token_planning_plan`, along with the registered
portal operations. Keep their requests on the Rust ingress when the opt-in is
enabled. Do not route token endpoints through the legacy Edge handler. Verify
the origin and installation ID match before enabling the flag.

The same switch sends the following account operations straight to Rust.
The user bearer is verified through Supabase Auth and each operation applies
its own installation, role and membership checks.

| Method | Path under `/backend/functions/v1/accounts/v1` |
| --- | --- |
| GET, PATCH | `/me` |
| GET | `/roles`, `/users` |
| PUT | `/users/{id}/roles` |
| PATCH | `/users/{id}/status` |
| PUT, DELETE | `/users/{id}/organisations/{organisationId}` |

The user list accepts one each of `q`, `limit` and `offset`. The limit is
1–100 and the offset is 0–100000. Account creation, Academy, invitation and
deletion flows still need the accounts Edge function. Keep it installed.

The managed deployment uses the [native-only preflight](../../../docs/architecture/revamp/native-only-preflight.md).
This section also covers an isolated loopback rehearsal. Starting the standalone
unit leaves gateway routing unchanged. Use a compatible Linux builder and
the repository toolchain.

```sh
cd backend
cargo build --release --locked --features finance-db,calendar-api --bins
```

In storage-only mode, Caddy returns the retired human recovery alias's 410
response locally for the exact `/functions/v1/human-recovery` path, regardless
of method or supplied credentials. The response does not forward credentials,
cookies, query values or body data to Rust. Outside storage-only mode, the
existing `PORTAL_RUST_RECOVERY_INGRESS=1` opt-in behavior remains available for
credential-free POST and OPTIONS requests while the API upstream is `api:8000`;
credentialed requests and the Academy `api-ingress:8001` profile retain their
existing ingress.

The `finance-api` feature is a compatibility alias for `finance-db`.
The calendar feature also pulls in the scoped database transport. The
former HTTP comparison settings alone are insufficient for either service.
Remove calendar service keys and provision separate private database logins
before switching builds. Keep the existing gateway routing in place until
the new reader, writer and process are configured and verified together.

Record the exact commit, binary digest and linked OpenSSL runtime. Verify the
digest on the host before staging the root-owned executable at
`/opt/luminovia-portal/finance/luminovia-api`. Use a separate root-owned
`/etc/luminovia/finance.env` with mode 0600 containing the authentication settings
below and the direct database settings described under the reader setup. Substitute the current publishable key from the existing public client
configuration. Never supply the self-host environment file, a user session,
an anonymous JWT or a service key.

```dotenv
LUMINOVIA_FINANCE_SUPABASE_URL=https://cms.luminovia.org/backend
LUMINOVIA_FINANCE_PUBLISHABLE_KEY=sb_publishable_REPLACE
```

The existing gateway must strip the exact `/backend` prefix and forward to
Supabase. Never point it back at this adapter. Use the installed d9d0bed6 RPC signatures for authenticated comparisons. The executable also supports a direct Supabase origin.

## Operator check and rollback

After staging the unit in `/etc/systemd/system`, run
`systemd-analyze verify /etc/systemd/system/luminovia-finance.service`,
`systemctl daemon-reload` and `systemctl start luminovia-finance.service`.
Verify that only 127.0.0.1 port 18765 is listening for this process.
A GET to `http://127.0.0.1:18765/health/live` must return 200 and a POST with
an empty JSON object and no credentials to each of
`/rest/v1/rpc/dashboard_financial_summary`, `/rest/v1/rpc/finance_forecast`
and `/rest/v1/rpc/invoice_history_overview` must return 401. Liveness alone
cannot establish that the routes are configured. Compare authorized results
with the same user's existing reports before any routing decision. Never log
tokens or financial responses. Stop the comparison with
`systemctl stop luminovia-finance.service` and confirm the socket closes.
No database rollback is needed.

## Direct invoice reads

Build with `--features finance-db` to include the SQLx reader. The direct path
serves POST requests under `/rest/v1/rpc/` for `invoice_history_overview`,
`invoice_history`, `invoice_record`, `invoice_records`, `invoice_payments`,
`finance_earnings_snapshot`, `finance_earnings_export`,
`commission_report_snapshot` and `job_commission_report`.
Rust calculates
due priorities, filtered pages, the report, receipt payment totals, last payment dates and claim lists.
Payment history includes reversed entries with the original correction reason.
Only the owner or a caller with finance management access can read it.
All four forecast projections and the dashboard use SQLx. Supabase Auth
validates the session. No failed request can fall through to an HTTP RPC.

### Install the direct reader

Build the service and its projection installer from the same commit.

```sh
cd backend
cargo build --release --locked --features finance-db --bin luminovia-reader --bin luminovia-api
set -o pipefail
./target/release/luminovia-reader "$LUMINOVIA_INVOICE_DB_LOGIN" | psql -X -v ON_ERROR_STOP=1
```

Run the pipeline as schema owner against the selected database after creating the
restricted login described below. Keep owner credentials outside the API process.
The installer emits one transaction with all projections in dependency order.
Reapply before upgrading the service. No application data is rewritten.

### Assignment reconciliation

`assignment_finance_reconciliation` requires internal finance management access.
The direct reader calculates time, expenses, amended compensation and paid
shares of lecturer invoices. It omits gross figures without gross access and
does not attribute a grouped customer invoice total to a single assignment.
`assignment_finance_export` shares the same calculation with a batched reader.
It selects at most 1,000 assignments overlapping up to 93 inclusive local days.
Released sessions still count for historical selection. Only assignments with no
recorded sessions use the acceptance date.

### Customer receivables

`accounting_company_settlement` requires active membership. The service
returns totals without management events even to a dual-role user in this scope.
`accounting_customer_settlement` includes the detailed payment, credit and
refund ledgers only for users with gross finance access. Both calculate the
balance in signed integer cents from the same transaction snapshot.

### Operational tasks and planning

The direct service reads `work_tasks`, `training_escalation_assignees`,
`training_escalation_detail`, `course_closeout_followup`,
`training_venue_directory`, `training_operational_presets` and
`training_offer_creator_drafts`. Task access includes the source message
and room visibility check. Lists omit the draft payload. Only the owner
can load the editable payload for one selected draft. POST uses the Rust
adapter when enabled. Existing public GET contracts remain on the gateway.

### Course delivery

`training_offer_delivery` exposes mode and public location only. A teacher's
accepted delivery snapshot takes precedence over current planning data.
`training_delivery_view` is the only direct route that accepts a participant-only
account. It requires enrollment and current organization access. Managers can
see the full configuration. Teacher access to meeting details is per session.

### Course readiness

The same checklist powers `course_card_readiness`, `course_readiness_overview`
and `dashboard_next_course_preparation`. Cards preserve the requested order of
up to 24 unique visible runs. The overview includes at most 250 runs. The
personal dashboard requires a confirmed assignment and an unreleased future
session on the selected job. No checklist response includes private receipts.

### Training control center

`training_control_center` requires an internal user with job management access.
Course operations, shared availability and customer balances each have separate
permission checks. Only the first 100 imminent runs receive detailed readiness
checks. Existing acknowledgements retain the original fingerprint format.
The installer uses psql conditional commands for the optional website registry.

### Operational queues

The direct service accepts `control_center` for staff with job management access.
Contract, qualification and preparation lists each require their own permission.
The date range is half-open and spans at most 93 days. The internal-only
`finance_pending_invoice_exceptions` route requires finance management access.

### Analytics

The direct service also accepts `analytics_access`, `analytics_report`,
`learning_analytics_access` and `learning_analytics_report`. Rust groups the
authorized records by local calendar month. LMS totals cover the complete filter.
Assessment metrics are restricted to staff and teaching scopes and suppress
each population with fewer than three learners. Company responses omit assessments.

Analytics books the full confirmed amount once, in the period containing the
first unreleased session. Later sessions contribute their elapsed time within
the selected period. A session crossing midnight or a reporting boundary
does not create another assignment. Internal course revenue follows the
earliest confirmed claim across teachers, with the claim ID breaking ties.

### Forecast

The forecast private views are restricted to the dedicated session login with an active
finance manager. Gross access is checked separately. Keep this schema out of
the exposed PostgREST schema list. No write permission is required.

Forecast and analytics share the Rust vacancy calculation. An offer stops
counting at the first session start or claim deadline, whichever comes first.
A missing deadline or positive infinity leaves the session start as the
cutoff. Confirmed positions reduce capacity even while a job is still
published. Each report uses its own authorized views. Expired offers are
discarded while streaming, before the position and daily schedule lookups.

Rust groups confirmed assignments and payments by the profile time zone.
A course price on an internal job belongs to its earliest active assignment.
Counts distinguish course runs from individual assignments. The full scenario
weights open positions and submitted requests separately before combining
their rounded amounts. Confirmed and browser projections skip those reads.
Each input set is bounded at 50,000 rows. Requests over the limit fail without
returning partial totals. Confirm the direct path with the earnings HTTP
fixture on a disposable database before enabling routing.

### Internal staff finance

The three `staff_lecturer_finance_*` routes use the same installation. The reader requires the internal edition,
an active admin or management account with finance management permission
and the existing MFA policy. Gross figures and job links are checked separately.
Keep all reader views private.

The staff report uses inclusive local dates. Teaching duration is clipped at
the selected dates and month boundaries. The fee belongs to the first active
session. Assignment pages include every overlapping commitment and show the
full fee, even for an earlier start. Only the first page carries the summary.
Further pages load financial details for up to 60 claims. The account picker
returns up to 50 literal name matches. Inputs above 50,000 rows per query fail
without a partial report.

Run `cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --test db staff_lecturer_finance` with the same disposable
database and HTTP probe environment used for earnings. It checks both roles,
revoked access, monthly totals, amendments, cash, repayments and pagination.

### Commission report prerequisite

Keep the private schema outside
the exposed API. Both input views and the Rust service independently check
`finance.gross.read`. Test with a real gross reader and a denied role.
The organization filter is optional on the snapshot. The single-job route
requires a job ID. A missing or internal job returns an empty list.

The reader accepts up to 10,000 rows and 50,000 sessions for open daily
offers. Check the largest reports, empty offers and timezone coverage before
activation. The binary bundles IANA zone data. Compare this with the database
after timezone rule changes and update the locked zone data when necessary.
A zone the reader cannot resolve fails the request. Restore PostgREST routes
before dropping `private.commission_claim_inputs` and
`private.commission_slot_inputs` on rollback.

### Earnings prerequisite

Keep the private schema
outside the exposed API schemas. The three read-only views expose scoped
claim, assignment and planned session fields. Existing account, finance
and customer visibility checks still apply. The snapshot takes an optional
claim ID. The export accepts only the scope flag and returns all seven CSV
fields in the original order and currency.

Verify personal and finance-manager reads, hidden customers, amendments,
revoked access and the time on the API host. The Rust service uses its
UTC clock to determine completion. A read above 10,000 claims, 50,000
assignment sessions or 50,000 planned sessions fails in full. Keep larger
accounts on the existing routes until capacity is verified. For rollback
restore both PostgREST routes first. Once all readers are stopped the
schema owner can drop the three private views `earning_claim_inputs`,
`earning_session_inputs` and `earning_plan_inputs` without deleting data.

### Payment history prerequisite

The installer adds a private read-only projection of payment IDs and recorder names
using the existing invoice access check. The Rust query also requires visible
invoice and payment rows under the caller’s own row policies. Keep the private
schema outside the exposed API schemas. Never open profile access to compensate
for a missing recorder name. Leave this endpoint on PostgREST until the
projection exists. After reverting traffic and stopping all readers, the
schema owner can remove it with `drop view private.invoice_payment_recorders`.

### Connection and rollback

Before enabling it, verify that Auth and the database belong to the same
installation. The token issuer must equal the configured Supabase URL plus
`/auth/v1`. Every request passes the exact caller token to GoTrue's user
endpoint. Only an authenticated, non-anonymous account with matching subject,
audience and role can proceed. The transaction receives that subject, the
session ID and the AAL1 or AAL2 value. The database enforces current access.
The direct route has no automatic fallback for a denied, unavailable or
oversized report.

Leave all four settings absent for the normal gateway path. Enabling only a
subset, using a binary without SQLx or supplying an inaccessible socket will
prevent startup.

| Setting | Required operator value |
| --- | --- |
| `LUMINOVIA_INVOICE_DB_SOCKET` | Absolute directory containing the PostgreSQL 17 Unix socket for port 5432, accessible to the service |
| `LUMINOVIA_INVOICE_DB_DATABASE` | Database name for the same installation |
| `LUMINOVIA_INVOICE_DB_LOGIN` | Dedicated NOINHERIT login with permission to set only the authenticated role, no administration, ownership or RLS bypass |
| `LUMINOVIA_INVOICE_DB_PASSWORD_FILE` | Absolute path to a private password file readable by the service, e.g. a systemd LoadCredential file with mode 0400 |

The existing container deployment does not expose a database socket to the
host service by default. Keep the adapter off until a restricted socket
directory and login are provisioned. Never mount the database data directory
or use the gateway's privileged credentials. The pool uses at most two
connections. Check personal and management results and a revoked session
using real Auth before considering traffic. Roll back by removing all four
settings and restarting the comparison service. The history, receipt and overview reads need no additional schema objects.

## KVM 1 dashboard and routing

Use the locked `finance-db` binary for the direct path. Install the projections as described above. The reader checks the session login for
every role even after switching locally to authenticated. Rust chooses gross
access first, then an active client membership, then personal lecturer earnings.
This also covers users whose last company has been archived or removed. The HTTP response contains
only per-organization currency totals. Keep all private views outside PostgREST.

Set `LUMINOVIA_DASHBOARD_SQLX=1` in the protected service environment together
with the four direct settings. Install the forecast and staff views described above. Verify
the dashboard for each role and all four forecast projections on loopback.
While routing is off, install both proxy units alongside the finance unit.
Run systemd-analyze verify and daemon-reload. Start the reader and enable
`luminovia-finance-proxy.socket` with --now. Its root-only socket uses the
existing read-only /srv mount. Verify that the socket is reachable from Caddy.
Check all forty-one routes with approved test accounts before switching traffic.

Only after these checks, set `PORTAL_RUST_FINANCE=1` in the web Compose
environment and recreate the web service. Caddy sends the exact POST
paths in its finance matcher to the socket after the maintenance check.
Authentication and all commands retain the gateway unless the separate pricing switch below is enabled.
The match has no automatic SQL fallback. An unavailable reader returns an
error. To reverse routing, set the flag to 0 and recreate web before stopping
the socket or reader. The default is 0. No automatic release installs the
host units or changes these flags.

Run `cargo run --locked --manifest-path backend/Cargo.toml --features finance-db --bin luminovia-ops -- --caddy-check` and
`cargo run --locked --manifest-path backend/Cargo.toml --features finance-db --example selfhost_check -- --gateway-routing` to test
both modes on loopback. The SQLx earnings fixture compares the three role
responses after dropping both dashboard RPCs and the public commission
settings RPC in the disposable database. It also checks dual-role accounts
before and after membership removal.

### Optional strict browser gateway

`PORTAL_RUST_NATIVE_ONLY` defaults to 0 on the Compose web service. Setting it to 1
removes the public gateway fallback for browser RPCs and the calendar feed.
It enables no routes by itself. Before recreating web, confirm the direct
`finance-db,calendar-api` build, SQLx settings, Auth, public probe key, projections,
writer permissions and socket above. Keep the API upstream private.

Enable `PORTAL_RUST_FINANCE` for reads and also `PORTAL_RUST_PRICING` for writes.
Chat requires `PORTAL_RUST_CHAT` in addition, including for reads. Plans,
deletion review and mail commands each require both finance and pricing plus
their respective `PORTAL_RUST_PLANS`, `PORTAL_RUST_DELETION` or `PORTAL_RUST_MAIL`
switch. Use the calendar SQLx login, remove both HTTP adapter variables and set
`PORTAL_RUST_CALENDAR` for calendar GET requests. Verify required clients
before cutover, including import and editor clients with their version headers.

Only listed paths and methods reach Rust. Public branding accepts GET and HEAD,
other bootstrap routes also accept POST, and the delivery failure list accepts
GET and POST. Other RPCs require POST. Rust still checks arguments and sessions.
Missing switches, unknown RPCs, unsupported methods including OPTIONS and
missing required headers return 404. Socket errors are terminal. Older clients
and cross-origin preflights may fail.

Use canonical `/backend/rest/v1/table_name` paths with filters in the query.
Table requests keep the Supabase key and authorization and drop cookies and
referrers. Public bootstrap probes still need their API key. The REST index
and bucket administration are unavailable. Storage objects retain their access
policies. Auth, Realtime and other Edge routes retain their gateway. Keep the
separate internal Edge gateway for residual legacy deletion calls. This switch
does not restrict internal calls. To restore browser fallback, set
`PORTAL_RUST_NATIVE_ONLY=0` and recreate web, keeping route switches unchanged.

## Optional pricing commands

The personal compensation route only reads the signed-in lecturer's own
settlement. Offer previews, edits, internal prices, commission policies, lecturer compensation and commercial presets require a second
opt-in because these APIs also accept writes. Keep both flags off until the
corresponding database and ingress checks pass. Provision a second dedicated
login with the same NOINHERIT restrictions as the reader and a different
private password file. Set `LUMINOVIA_COMMAND_DB_LOGIN` and
`LUMINOVIA_COMMAND_DB_PASSWORD_FILE` in the protected service environment.
Install the views as schema owner using both logins.

```sh
./target/release/luminovia-reader "$LUMINOVIA_INVOICE_DB_LOGIN" "$LUMINOVIA_COMMAND_DB_LOGIN" | psql -X -v ON_ERROR_STOP=1
```

The service opens a separate pool for serializable commands. Each view checks
the database login and the authenticated actor's permissions. The command
connection cannot change a claim or edit a locked offer through these views.
A stale revision returns HTTP 409. Refresh before resubmitting. Only enable
`PORTAL_RUST_PRICING=1` together with `PORTAL_RUST_FINANCE=1` and a configured
command pool. Recreating web with pricing disabled leaves read routing intact.
Installing the views again with just the reader disables the command guard.

### Confirmed internal course imports

With both switches enabled the gateway routes marked POSTs to
`import_course_json` and `import_course_json_batch_item` to the same service.
The browser sets `X-Luminovia-Exchange: internal-eur-v1` for direct, priced
company assignments. The service authenticates every request independently.
Only internal administrators or managers with course and job management,
finance management and gross finance access can import these prices.

A single transaction covers the template, run, sessions, exam setting,
confirmed assignment, platform revenue, audit events and actor-bound receipt.
A retry with an identical request returns its receipt. A conflicting saved
price requires explicit correction in the price editor. Partial targets and
deleted targets have distinct error codes. A parallel group requires the
existing job ID or explicit copy confirmation. Copy consent does not override
a scheduling conflict.

Course planning, internal imports and company requests encode the receipt
identity in Rust with the original JSONB key ordering and decimal rules.
The 196,608-byte payload limit applies after normalization. Retries also
recognize the earlier Rust numeric spelling of that same request. The
company request namespace, publishing decision, destination and explicit
copy decision for priced assignments remain distinct. A changed payload
cannot replace an existing receipt.

The Rust service verifies reviewed file versions, audience and upload identity
before associating any document with a job. Structured delivery uses destination
venue names and exact session times. A missing required link blocks publication.
The same writer configuration routes `save_training_delivery` and
`save_training_venue`. These two commands require course management access
and the current revision. Editing a directory entry leaves existing course
snapshots intact.

In the storage-only profile the gateway also routes unmarked course imports
and editor requests to the same service. Template-only packages, course
drafts, marketplace offers and unpriced company assignments share the
native planning commands. The service selects the internal pricing path
from the payload and applies the finance checks even without a header.
The version headers still select the existing routes during staged rollout.
Refresh the command projections and gateway together. Keep the earlier
RPCs while any installation still relies on those callers.

### Course editor and company agreements

The direct internal reader supports the company directory (including the
browser's ID filter), contract pages and the access and revision snapshot of
an uncommitted company draft. A private company contract can qualify a company
for planning without exposing its file name in the company dossier. A staff
review requires both contract and organisation management permissions.
The last valid day uses the organisation's local calendar.

With the write switch enabled, the editor marks template and course
schedule saves with `X-Luminovia-Editor: course-v1`. The command derives
permissions from the authenticated account, checks the time zone, keeps
unchanged session IDs, validates the requested organisation and checks the
current framework agreement for company users. A stale revision cannot
overwrite another edit. Changes of company and amendments to linked offers
use the same Rust transaction and job lifecycle as the normal editor.

### Commercial records and company spending

Install the matching projections before enabling the Rust gateway. The reader
serves commercial access, people, contract records, client requests and spending.
Company monthly reports require current membership even for accounts with
platform finance rights. The service applies local calendar boundaries, groups
currencies separately and counts assigned jobs once across multiple positions.
The optional command login handles receipt acknowledgements and contract
status changes behind the write switch. Keep it separate from the read login.

### Publication and staffing

The draft preview uses the same contract coverage rule as the priced import.
It evaluates availability against the actual sessions and computes a quote
from the stored terms. A zero fee is valid. The response exposes readiness
flags only. Roster changes and versioned restrictions use the command login.
Company acceptance and rejection lists require one unambiguous owner and
current company membership. The 72-hour decision window uses elapsed hours.

### Course evaluations

The reader exposes company feedback, moderated profile reviews, eligible courses,
evaluation summaries and permitted comment pages. The command service saves
reviews and evaluation revisions. A repeated submission with the same score,
comment and expected version returns the saved evaluation. A different payload
on a stale revision produces a conflict. An expired academy licence in its
grace period permits evaluation reads only. The standard LMS licence excludes
advanced evaluation features.

### Personal preferences and availability

Notification categories and email/push settings have separate version counters.
The calendar palette also has an independent revision. Availability windows
are half-open intervals. Own reads include notes while the management route
only returns explicitly shared intervals without notes. Reuse the original
availability ID when retrying a create after a lost response.

### Invitations and invoice review

Invitation responses require a current published event and a non-withdrawn
receipt in the same event version. Recipient lookup and roster changes require
course management. An invitation and its notification commit together.

The invoicing review queue is restricted to finance management. The lecturer
view reads the caller's own claims. Both request and list use the same reason
for cancelled work, missing or mismatched dates, and partial delivery.
Superseded sessions are excluded when comparing assignment and course dates.

### Invoice decisions and corrections

With the command login configured, the installer restricts five known
invoice review, approval and correction notification triggers to legacy
sessions. Rust emits receipts in the same transaction as the decision.
The installer ignores missing, disabled and locally modified triggers.
Check any customized notification hooks for overlapping recipients before
enabling command traffic. Reapply the installer when rotating the login.
Series eligibility uses the assignment, contract, latest amendment,
session history and settled credits from one transaction. Internal
assignments are excluded from new invoice approvals.

### Notifications and quiet hours

The reader handles notification_inbox (individual pages and grouped
refreshes) and attention_preferences. The command service handles
mark_notifications and save_attention_preferences. Deploy the matching
projection installer first. A page and its quiet-hour counts share one
snapshot. The server rechecks current access on every read and change.
A request containing even one inaccessible ID rolls back the entire change.
Marking by time skips inaccessible records and preserves earlier read times.
Academy grace permits viewing only. Recipient identity and deep links are
resolved server-side. The inbox never returns chat bodies or exam scores.

### Delivery settings, devices and reminders

The Rust delivery routes use the same self-service API and DB logins.
Registering a device validates the push host and encryption material.
Renewal keeps the subscription ID. Changes in consent or keys invalidate
queued messages for the earlier registration. Device responses never expose
the subscription endpoint, encryption key or secret.

The API and delivery workers share the internal email preference rule.
Only version 1 may inherit an enabled default from an owner, administrator,
manager, lecturer, senior lecturer or client role. Explicit category and
channel opt-outs still apply. Academy requires explicit email consent.
The internal relay classifies participant-only recipients in Rust. It
keeps role names out of notification payloads and account responses.

Refresh the reader, command and `--mail-worker` views together before
starting these binaries. The service-only recipient and reminder views
append `recipient_roles`. The retry view appends `preference_version`
and continues to expose only a restricted flag for role eligibility.
Keep senders stopped during refresh. Older binaries can read the original
columns. The new binaries require the appended fields.

The installer scopes legacy device consent and optional reminder hooks to
avoid running them alongside the command writer. The Rust refresh handles
session, contract, qualification and work reminders. It saves the notices
and channel outbox entries atomically. Other notification kinds and gateway
sessions continue to use their existing hooks. Delivery workers still
recheck preferences and authorization before external delivery.

The scheduled mail and push scans share the Rust reminder window with
self-service refresh. Keep the same dedicated relay login. Both mail and push
now recheck the effective date and expiry against the same Rust clock.
A contract qualifies from its effective instant up to its expiry, with
at most 30 days remaining. The previous `contract_end` column stays null
so an old sender cannot notify before a contract starts.
The command installer binds the three exact worker statements to the
relay view marker. An older worker statement still uses the original hooks.

Each batch selects delivery preferences for the IDs returned by its insert.
The worker chooses channels in Rust and records the current device consent
generation for push. An incomplete or duplicate receipt set aborts the
transaction, including the scan timestamps. A conflict with an existing
reminder produces no receipt and no new delivery. The worker handles only
internal installations. Academy delivery and other notice producers retain
their separate authorization checks.

### Personal calendar

The reader handles my_calendar_subscriptions and export_my_calendar. Private
events require explicit export consent. The command service saves, rotates
and revokes subscriptions, creates and cancels series, and imports personal
appointments. Existing SHA-256 token, series receipt and UID formats remain
valid. Tokens never appear in list or save results. The iCalendar import
accepts up to 500 input events and the series endpoint accepts 52 occurrences.
Appointment writes keep the actor lock shared with the assignment writer.

### Calendar pages and JSON editing

The direct reader accepts POST for calendar_course_runs (250 courses per
page), assignment_calendar_metadata (up to 1,000 job IDs), global_calendar_events
and json_calendar_snapshot. Preserve row policies on the native course
tables. Hidden templates, topics and organisations must retain null embeds.
The writer processes manage_global_event and apply_json_calendar_commands.
The personal editor now reads edit_version and sends one versioned command
through the same API as the JSON editor. A stale revision rolls back the
entire package. Reuse the same request ID only for the same package.

### Read-only calendar subscriptions

Build the API with `--features finance-db,calendar-api`. Provision a separate
LOGIN NOINHERIT role with no memberships, table grants or administrative flags.
As schema owner, pipe `luminovia-reader --calendar feed_login` into
`psql -X -v ON_ERROR_STOP=1` for the application database. The login can read
three projections bound to one hashed subscription per transaction. Keep the
password in an owner-only file. Configure the API process with
`LUMINOVIA_CALENDAR_DB_SOCKET` (absolute Unix socket directory),
`LUMINOVIA_CALENDAR_DB_DATABASE`, `LUMINOVIA_CALENDAR_DB_LOGIN` and
`LUMINOVIA_CALENDAR_DB_PASSWORD_FILE`. Remove both calendar HTTP adapter
variables before enabling this mode. Partial or mixed configurations fail startup.

After verifying the private socket, enable `PORTAL_RUST_CALENDAR=1` for web.
The switch covers only the subscription feed. Never log query strings.
Rust selects a 30-day history and 365-day horizon, rejects more than 2,000
entries and compares two independent authorized snapshots around rendering.
Errors never cause a retry through another identity or the gateway.

### Job board settings

The direct reader supports saved search views, the signed-in lecturer's
matching preferences and manager-only draft requirements. Install the latest
reader projections for both logins together. Mutation routing requires the
existing command switch. Rust validates and normalizes filters, languages,
days, topics and time windows. Changes use the reviewed version, a scoped
transaction and, for draft requirements, an audit entry and new lifecycle
revision. Saving an existing view with its original creation request returns
the original view if its name and filters still match.

### Staffing and reviewed publication

The manager-only candidate lists share the publication preview's contract-chain,
interval, company restriction and fee calculations. Search filters do not
override booking conflicts. Teaching preferences affect ordering only.
A selected or priority invitation is revalidated by identity when scheduling.
The plan and command endpoints support immediate publication, future opening,
plan cancellation, individual revocation and idempotent command receipts.
Keep the existing scheduled worker enabled until its replacement is provisioned.
A personal calendar, document identifier or commercial setting never appears
in the invitation list. The manual list returns a quote only for authorized
gross readers on billable work.

### Claim and allocation writes

Reinstall the reader with the separate command login before enabling
`claim_job`, `manual_assign_job` or `manual_assign_job_with_exception`.
The claim writer binds one job and one lecturer, recomputes the accepted fee
and records the customer, lecturer and platform amounts in the same transaction.
The installer checks the two legacy price triggers and scopes them out only
during Rust's claim insert. Other sessions and writers retain both triggers.
A stale reviewed price or schedule requires refreshing the offer. Only a
confirmed receipt with a claim ID represents a successful booking.

### Assignment release

The Rust workflow lists withdrawal requests, supports a lecturer's direct
withdrawal at least 168 hours before the first session and requires an
independent manager decision at shorter notice. Started work, invoices and
emergency substitutions retain their separate review path. The ledger stays
bound to the original claim. Only a previously public or filled assignment
can reopen automatically. Unpublished drafts remain private.

### Lecturer replacement

Both the replacement list and the write path check the source claim, teaching
block permissions, session equality, qualifications and invoice state. The
writer locks both lecturers in UUID order and reuses the release and acceptance
commands in a single transaction. An unsuccessful handover discards the
cancellation, room changes, notifications and provisional assignment together.

### Dispatch, briefing and assignment history

The direct job lifecycle reader returns class, contact, capacity, budget,
reviewed edit capabilities, sessions and claim history under separate
organization, lecturer and manager permissions. Customer release timing
applies to the lecturer view. Dispatch changes use the current job revision.
Briefing changes have a separate version and an actor-scoped request key.
Retrying an earlier save returns the current authorized data without
overwriting a newer edit. General audit records do not include contact text
or web references.

### Marketplace reads

The Rust reader also serves job_board, job_discovery (card or full) and
job_detail. Install the updated projections before routing traffic. Customer
fields are obtained separately from public offer data. Assignment disclosures
use the same transaction timestamp and release policy as the calendar.
The sort cursor is bound to the filters, account, compensation and policy
versions. Prices are resolved by the allocation quote engine. Delivery
agreements and locations load together for just the selected page.

job_dashboard resolves future assignments from accepted terms and the
latest agreed amendment. Subject matching shares the inbox profile rules
and ranks suggestions independently of acceptance. job_related_navigation
only exposes authorized course and room references. job_picker checks the
permission for its purpose and resolves the selected ID outside pagination.

manage_job_offer and duplicate_course_run use the command connection.
The installer scopes the existing terms and lifecycle revision triggers to
other writers while a Rust lifecycle revision is being applied. This keeps
old clients compatible during cutover. The Rust command locks the offer,
retains unchanged session IDs, saves the new revision once and records
the response for retries. Copying a commissioned job requires gross access.

After adding handlers, regenerate the Caddyfile, native API reference and
native Envoy clusters together. Run the [Rust gateway generation command](../../../docs/architecture/revamp/native-only-preflight.md#gateway-coverage)
from the repository root.
Reads stay in the finance matcher and mutations in the pricing matcher.
This also covers the full offer list, recommended jobs, confirmed assignment
titles and building block references.

For self-hosted assignment PDFs set PORTAL_RUST_FINANCE=1 in the functions
environment after enabling the web matcher. The worker sends both fact
requests to the configured HTTPS site under /backend using only the user
token. The site origin must equal PORTAL_APP_ORIGIN. The worker rejects
redirects and mismatched claims. The SHA-256 reference identifies the
viewer-specific representation. Older PDF references are unchanged,
though numeric formatting can yield a new hash when regenerating a PDF.

For retained waitlist history the reader resolves titles only for visible or
matching offers. Withdrawal deletes the actor's entry and notification,
including after a role change. Joining remains disabled. Substitution
history hides the recipient's quote and hash from other lecturers.

Directed handovers use substitution_candidates, propose_job_substitution
and respond_job_substitution. A recipient must acknowledge the exact
personal quote. The command locks source and target in the same order,
checks current terms and coverage, then transfers teaching dates, accepted
pay and assignment-based chat rights in one transaction. Competing offers
and pending withdrawals close in that transaction. The installer scopes
three previous status triggers to the remaining legacy writers. A calendar
conflict rolls back the transfer before returning the conflict receipt.

### Publication windows and schedule corrections

The Rust API uses the same invitation window for candidate search, allocation,
an existing job matched by a course import, notice targeting and the final
claim check. For active or expired plans, a selected-only invitation closes
at the cutoff. Priority offers become available to the wider eligible audience
at that instant. An absent cutoff closes selected-only access and ends priority.
A positive infinite cutoff keeps an invitation window open. The final claim
still carries a finite selected-only deadline into its transaction guard.
Existing assignees keep their course access. Scoped database views continue
to enforce visibility independently of recommendation and booking rules.

Calendar corrections read role and submission facts together. Rust rejects
changes to a course schedule after enrolment, readiness confirmation or
teaching activity. It checks calendar conflicts against the requested sessions
individually, so gaps and adjoining intervals remain available. No projection
refresh is needed for these API changes.

The replacement marketplace and assignment picker use scoped schedule, contract and offer facts. The command login processes open, cancel and claim requests with compatible request receipts. Both handover flows transfer room ownership within the same transaction. Reinstall the reader and command projections before enabling these routes.

Course offer defaults now derive source_revision in Rust, preserving UUID order, microsecond precision and the existing editor payload. The status-only command requires jobs.manage and rejects any job with assignment history. Install projections for both service logins together.

The Rust command service accepts create_job, create_capacity_job, create_commission_job, create_course_run_job, create_training_offer_from_preset and training_offer_creator_draft_action. Draft ownership, source revisions, request replay and pricing are resolved inside the same transaction. The draft editor retains its 40001 conflict response. Creating a paid request still records submission before publication. Refresh projections before switching traffic.

Customer receipts and submitted and published request snapshots now originate in Rust for the new writers. The installer checks the existing three hook definitions before installing writer-specific guards. The deferred claim hook remains deferred for other callers. Only the command login can look up verified customer contacts within the selected event and company. Order messages still go through the ordinary transactional outbox.

The job_direct_edit_snapshot route reads the latest amendment and makes the gross, net and daily-share decisions in Rust. Management receives an assignment-specific correction cap only for eligible future work. The response never carries an unrestricted customer price for a scoped editor.

The staff editor now applies metadata, price, deadline, schedule and status corrections through apply_job_direct_edit. Confirmed work retains immutable amendments, the gross order amount and unchanged session IDs. Invoice, delivery, linked schedule and calendar guards remain in force. Reinstall both logins together to scope the legacy financial amendment hook to other writers.

The catalogue routes reuse the authenticated direct command transaction for company details, customer visibility, premium entitlement, delegated LMS activation, managed profiles and expertise. Entitlement changes lock the company and persist an actor-bound receipt even for unchanged or conflicting requests. Delegated users have a separate activation path and cannot change entitlement or delegation.

The catalogue JSON endpoints issue revisions over editable fields, current values and dependencies for companies, licences, lecturers, templates and runs. An actor-bound request digest protects retries. Re-read records after enabling the new path. Linked edits acquire the offer locks before the course and use the job lifecycle revision. Moving a standalone course checks the existing teaching and LMS records. The exam setting requires an active LMS entitlement and the current version.

Assignment change lists, candidate selection, exact assignment links and staff or customer detail use Rust projections. Fetch the case page before batched dependencies. The cursor orders by descending creation time then ascending UUID. Customer responses omit internal remuneration, staff responses respect price and customer disclosure. Schedule quantities use elapsed time or the union of occupied dates in the course time zone.

Saving an assignment change now uses the authenticated command connection with a versioned before-image, actor-scoped request receipt and audit snapshot. The Rust validator handles individual corrections, customer schedule proposals and coordinated changes. Preserve original precision in claim source fingerprints. Shared customer drafts do not look up private instructor commitments before management coordination.

The Rust assignment_change_action transaction locks all affected lecturers, jobs, runs and allocations in stable order. Shared changes require the reviewed offer set, the current confirmed cohort and independent approvals for the same dates. Changed compensation creates immutable financial amendments with a preserved customer charge. Superseded allocations keep evidence links. Decisions, enrolment notifications and the request receipt commit with the changes.

A client can submit a reviewed assignment change for its current company. Staff decisions compare the company, version and claim fingerprint before reusing the staff edit transaction. Accepted gross repricing requires a separate financial decision. The linked course and catalogue editors now have the required job lifecycle command scope for actors with jobs.manage.

The direct finance statement endpoint accepts an exclusive civil-date range of up to 93 days. Management scope requires finance.manage. The document worker requests the statement from the configured HTTPS site before rendering and again before release when PORTAL_RUST_FINANCE is enabled. Reinstall the reader projections first. The same integer largest-remainder allocator handles reconciliation and PDF output.

The reader installer uses a shared private course deletion boundary for feedback, evaluations and notifications. It checks the course ID and the typed organisation and template references. An unrelated pending deletion no longer hides all feedback.

Company request reads scope the selected organisation and exact clean versions. Only the authenticated writer can replace a pending brief or cancel a submitted request. Both operations lock the parent and write a dated revision in the same transaction. The brief revision trigger stays active outside the Rust writer session.

Company request creation accepts explicit session offsets, validates the roster, topics, durations and currency in Rust, and serializes on the actor before resolving the client key. Delivery repeats require membership and a completed schedule. They omit previously shared attachments and validate current teaching content before committing.

Publishing locks the selected company request and verifies gross finance or the matching owned pricing receipt. The Rust course builder now serves direct and requested courses, with one transaction for template, sessions, topic links, price, publication and revision. Replays compare terms, contract flag, commission and deadline against the original publication.

Install the accounting projections before switching the direct reader on. The register uses source-restricted ledger views and timestamp/UUID cursors, escapes literal search punctuation and loads evidence only for the visible invoices. References to assignments in the company source omit internal claim IDs and private price data. The invoice register and the credit note page are separate from settlement balances.

Accounting exports serialize by actor, lock source rows in UUID order and deduplicate by source and content digest. Reopening a snapshot revalidates the current source, membership and gross permissions and verifies its checksum. Replaying a request key returns the original export even after payment changes.

The direct settlement journals allocate reversals by their own UTC date, sum integer cents per kind and currency, and fail closed above 5,000 events. The customer claim picker scans keyset pages until the visible page is full and checks released amounts and overlapping billable replacements in Rust.

The application calls lecturer expense reads by POST for the direct reader and keeps the existing report and export contracts. Personal submissions require the authenticated lecturer and their scanned reservation. Reviewer commands exclude the reviewer’s own expenses. Revision checks, reimbursement dates, invoice membership, audit and deduplication are enforced in the same writer transaction.

The billing command paths separate personal labels from staff-only review and payment commands. Payments are checked using integer cents, stable client keys and normalized references. Reversal checks include outstanding corrections and credits in final invoices. Only the Rust billing writer suppresses the three old notification hooks while creating the corresponding inbox entries.

Company decisions require a single matching company owner and a current membership. Existing invoice items defer a rejection to finance. Finance locks linked invoices and checks inactive lines, cancelled or rejected states and absence of active payments before releasing the assignment. Reopening retains the original publication scope and clears an expired deadline for a new assignment.

Withdrawal history and job detail share a reviewability check. Removal appeals require an external cancellation event on the caller’s own assignment. A different manager can record a decision, which does not automatically reinstate the assignment. Changes to the global customer release policy use optimistic revision checks.

Delivery records use scoped Rust reads and commands. The service validates actual intervals with explicit offsets, checks independent review and customer access, serialises adjustments with assignment changes and stores the original response for retries. Event, recipient notices and audit writes commit with the new version. Run the reader installer with the command login before enabling the routes.

Account controls use separate scopes for guest and participant display names, staff topic visibility, clean profile pictures and privileged authenticator availability. The avatar selector pins an owned, clean PNG revision under a profile lock. A company can only read another lecturer’s profile picture with consistent assignment ownership and active premium membership.

Qualification history, review, attestation, certificate selection and withdrawal run through Rust. The private file picker never becomes the reviewer’s library. Replays compare existing request fingerprints, changes lock the actor and target profiles and shared topic state. The original verify_lecturer_topic surface uses the same decision handler as attest_qualification.

Company dispatch uses role and membership scoped contact and class records. Explicitly clearing a contact persists the disabled selection. Class creation serializes on the organisation key and notes replay by author and request. The series picker uses POST with the same argument as the existing RPC.

Class feedback uses the course evaluation revision protocol. Rust checks the confirmed claim and the last assignment end time before accepting a score. Visible comments from company notes and instructors share one cursor. Course rating and dispatch rating calculations use integer hundredths.

Class selection reuses course access and customer release facts. Academy grace allows viewing only. Rust checks the prior version, validated company membership and the shared organisation class limit. Setting the current class is idempotent and a real change writes one audit record.

The Rust visibility command locks affected offers and course runs in stable order. Bulk archive and restore compare the whole reviewed set before one update and one audit insert. A stale selection or active offer aborts the transaction. Single course edits reuse the archive policy and milestone logic.

The emergency day command groups future assignment sessions by local teaching date. Daily rates use the day count and the remaining duration within that date. Other amounts use the elapsed share of the original assignment. Exact integer calculations respect prior releases and invoice reservations. All writes, including pending handover retirement, are transactional. The installer separates legacy emergency and rate triggers only during the scoped Rust command.

The installer uses one definition registry for 14 migrated row hooks. Resolved commissions, default rate changes, copies, component updates and sick-day replacements no longer run the legacy normalizer when written by the designated command login. Other logins and transaction paths retain their existing hook behaviour.

The creator list returns at most 120 owned summaries with editing drafts first. Only the exact selection returns an editing payload. The planning budget response shares catalogue amount and rate formatting. Template duplication preserves topic links, exam requirement, owner and building block provenance.

Operational presets validate paired local times, time zone, organisation contacts and delivery configuration before saving. Rust serializes changes on the organisation and compares the requested revision. Archived settings cannot be overwritten by a stale tab.

Website enquiry inbox, history, contact editing and available managers use the catalogue adapter. Website projections are installed only when the intake schema exists. Course links require course management access.

The manage_enquiry route now shares the organisation, contact, template and run writers. A receipt belongs to one actor and input. Unlinking a run rechecks the linked jobs, enrolment and dates while holding the job and run locks.

Course drafts support save, copy, discard, enquiry intake and single-transaction creation. Course managers and company authors use the same editor. Company authors remain restricted to owned templates and a valid framework for creation. A retry of a closed revision returns its receipt. Programme defaults are revision checked on application.

Personal language, colour mode and navigation updates merge per account. Dashboard layout and contact sharing have independent expected versions. Guest and participant settings do not grant contact access.

The Rust portal registry supplies an indexed POST dispatcher and the route generator. Each module declares its request, method and constant paths once. All other paths retain their dedicated route checks and request limits.

Messaging uses room-scoped access for read state, pins, archives and mention candidates. The participants adapter binds company context before listing employees, learners and history or updating references. Participant invitation reads are bound to the current identity.

Rust now handles forum authoring and moderation, support cases and bulletins, programme reports and rules, participant assignments, direct chat room settings, activation and takeover waivers. General messaging excludes learner-only sessions. The Rust access layer checks platform LMS availability and Academy module entitlements before dispatch; an LMS standard licence excludes advanced assessment operations.

Academy administration, organisation, delegation, scheduled classes, archive, instructor candidates and publication details use Academy-scoped projections. Draft mutations and delegation require an active licence; reporting follows its individual access window.

Role changes use the reviewed role set, last-admin protection, company membership and learner placement in one transaction. Group chat invitations and ownership now use room-specific commands. The register, attendance import, lesson signatures and session confirmation use scoped Rust handlers.

The account API grant, issue, list and revoke methods enforce administrator, target eligibility, expiry, token count and permission subsets in Rust. Random credentials come from the OS. Only a SHA-256 digest is persisted, and neither metadata nor audit responses include the digest or secret.

Readiness coordination, reusable course materials, learning portfolios and competency frameworks, Academy teacher assignment, publication and schedules use the portal dispatcher. Application requests for compatible Rust reads now use POST, including reconciliation, export and company roster requests. Existing POST-compatible Supabase deployment can still serve these application requests before feature activation.

Taxonomy searches fetch linked courses in one scoped operation. Editors canonicalise aliases and prevent parent cycles. Categories enforce separate wiki and forum grants. Completion of a module qualification checks that at least one confirmed assignment with retained sessions has ended.

Gradebooks and exports, coursework, examinations, completion policy, content studio, H5P, SCORM, block planning and Academy roles use the scoped Rust dispatcher. Block review and assignment share job commands and the surrounding transaction. Read-only course views and runtime changes have separate licence and membership rules. API payload limits are specific to the operation.

The assessment and enrolment APIs enforce visibility, exam state and delivery access within the caller transaction. Integration keys are returned only once. The command role never selects signing secrets or the intermediate credential projections. Course instruction acknowledgements and readiness receipts use the current course revision.

Workspace edits share the completion reader. Quiz solutions and unfiltered workspace facts are not granted to the caller. LTI deep links require the installation session table. Task retries verify the original payload, and training escalations pin the issue fingerprint, chosen deadline and course before generating history and an assignment notification.

Company import receipts retain the caller and target. A duplicate course and a changed receipt produce distinct PT409 messages. Table rows dispatch to the same guarded Rust handlers as form submissions. Mail delivery diagnostics also retain the existing no-argument GET endpoint.

The boot endpoints preserve GET and HEAD with no query or request body. Only installation capabilities accept the configured public key as anonymous access. A bad bearer cannot downgrade to a public request. Authenticated requests return the password and authenticator challenges when applicable. Series revisions and linked copies reuse the existing Rust editor, pricing and material handlers.

Exam preparation, H5P question imports, SCORM downloads and Academy course actions use the existing course locks and material scope. Whole collections and individual questions are validated by the question-bank implementation.

### Optional native xAPI statement export

Keep `PORTAL_RUST_XAPI=0` until the operator has provisioned the dedicated
login and verified export parity. In ordinary mode the original authenticated
Supabase RPC handles the route while this switch is off. Strict mode requires
the switch and dedicated credentials. There is no retry through another
backend after a native failure.

1. Reserve an independent PostgreSQL login with NOINHERIT, no memberships,
   no other grants, no administrative attributes and no access to Vault or
   chat keys. Add `PORTAL_RUST_XAPI_LOGIN` to the private self-host configuration
   and include this login in the approved Unix socket policy.
2. Review the output of `luminovia-reader --xapi-key LOGIN` and apply it on
   the intended database as the provisioning owner with ON_ERROR_STOP.
   This is a separate operator action, never part of automatic projection
   refresh. It binds a read-only security-barrier view to that login. The
   existing singleton key remains in place. No key export or reseeding is
   required. The release capability is `operator-xapi-key-v1`.
3. Set `LUMINOVIA_XAPI_DB_LOGIN` and `LUMINOVIA_XAPI_DB_PASSWORD_FILE` in
   the protected finance service configuration. Refresh the ordinary reader
   projections from the same release. Restart the API under the host's
   controlled rollout, then verify existing statement IDs, revocations and
   pseudonyms before enabling `PORTAL_RUST_XAPI=1` with
   `PORTAL_RUST_FINANCE=1` in web configuration.

Only the dedicated pool can read the key. The export request first checks
course management, premium access and the requested date range. The response
contains neither raw account identifiers nor key bytes. Keep the previous
RPC available until native export has been verified and approved separately.

Encrypted conversations are separately gated by PORTAL_RUST_CHAT=1. Use luminovia-reader --chat-keys dedicated_login with a separate NOINHERIT, non-privileged login without memberships. Configure LUMINOVIA_CHAT_DB_LOGIN and LUMINOVIA_CHAT_DB_PASSWORD_FILE on the backend only. Neither authenticated nor the ordinary reader or writer gets the key view. The Rust service verifies context-bound HMACs before parsing OpenPGP and caches key versions only for the current request. Chat writes require PORTAL_RUST_PRICING=1 as well. Keep the chat switch off pending cross-version ciphertext and receipt verification.

The invoice endpoints retain the distinct not-ready, review and duplicate conflict codes. Academy branding reads are restricted to GET and HEAD with no query or request body. Workflows, course closeout and template tasks reuse the scoped task writer. Wiki attachments return metadata only.

`PORTAL_RUST_PLANS=1` additionally requires both finance and writer routing. Keep it off pending deletion parity. Planning steps reuse the authenticated Rust handlers in a single transaction. Preview rolls back and apply stores the receipt with the mutations. Worker token operations are private and require a separately authenticated service.

Account administration, LTI launch and file authorization RPCs are authenticated POST operations. LTI service exchanges and private download streams remain isolated. Academy seat conflicts preserve the PT409 detail expected by Accounts.

Uploads reserve storage in a lock-protected read-committed transaction. A dedicated billing worker login can be provisioned separately via `luminovia-reader --billing-worker login`. This does not enable privileged scanner callbacks on the public router. Academy PWA manifest and icon reads preserve public key and query checks.

`PORTAL_RUST_DELETION=1` requires an isolated, membership-free dependency inspection login. Supply `LUMINOVIA_DELETION_DB_LOGIN` and `LUMINOVIA_DELETION_DB_PASSWORD_FILE` after provisioning via `luminovia-reader --deletion login` with psql and ON_ERROR_STOP. It cannot remove source rows. Storage and physical removal remain separate. Keep disabled until the worker has been authorized. `PORTAL_RUST_MAIL=1` requires provisioning `luminovia-reader --mail-writer command_login` against the dedicated command login. Only Vault secret creation is requested, never plaintext retrieval.

Provision `--entry-worker`, `--launch-worker`, `--files-worker` and `--identity-worker` only against separate logins. The files installer provisions learning and billing completion together. Identity uses no role memberships and performs participant placement itself. All other workers require exactly the service role membership with SET only. These methods are absent from public RPC dispatch.

By default GoTrue creates profiles synchronously. See the [closed internal profile handoff](../../../docs/architecture/revamp/profile-handoff.md) for installations using only reserved account creation. For installations that need the identity worker to initialize a missing profile during account finalization, provision the same dedicated login with `luminovia-reader --identity-worker-profiles login` and psql with `ON_ERROR_STOP`. This opt-in covers successful internal creation, invitation and Academy completion only. The worker requires a matching new Auth identity and a reserved request, and writes the public ID, inbox defaults and delivery settings in the same transaction as role assignment. Existing profile IDs and preferences are preserved. `--identity-worker login` preserves the installed profile mode. Use the separately approved `--identity-worker-no-profiles login` to close the provisioning gate. This leaves existing data intact and keeps GoTrue signup and ID immutability checks in place.

`luminovia-worker` (finance-db) accepts one authenticated frame per Unix connection. Run separately per `LUMINOVIA_WORKER` family with a pinned `LUMINOVIA_INSTALLATION_ID`, key file `LUMINOVIA_WORKER_KEY_FILE` containing 64 random hex characters, mode 0600, and a private runtime directory `/run/luminovia` mode 0750. Configure invoice socket and database plus `LUMINOVIA_WORKER_DB_LOGIN` and `LUMINOVIA_WORKER_DB_PASSWORD_FILE` for files, identity, integration, entry and launch. Platform requires the reader and command settings. The public server never mounts these handlers. Apply the updated reader and identity worker installers before use for seat facts. Legacy services remain selected unless opted in.

`PORTAL_RUST_EDGE_USERS=1` opts Edge callers into same-origin bearer POST. Set the exact CMS origin, `/backend` public URL and matching public key for public reads. `PORTAL_RUST_<FAMILY>_WORKER=1` opts in one trusted service family. Mount only its socket `/run/luminovia/<family>.sock` and a read-only key copy `<family>.key` for the Edge process. Do not mount mail credentials in Edge. Provision `--mail-worker` separately, use family mail with worker and reader logins and set `LUMINOVIA_MAIL_WORKER_KEY_FILE` for the trusted relay, mail and push processes only. Each enabled family fails closed on authentication or transport errors. Update the scoped projection installers alongside the binaries.

Storage accounting streams scoped size facts and applies owner and installation limits in Rust. The extra review grants for JSON deletion plans require an explicit `--deletion-platform` install instead of `--deletion`. This can enqueue approved work only. Keep the ingress off until physical worker compatibility is confirmed. `--retire-aggregates` is a separate post-cutover action for obsolete private views with RESTRICT, never automatic during upgrades.

Private worker and mail-key installation now uses declarative role checks in one transaction. File reservation and scanner adapters consume scoped registry and deletion facts. Exam timing, attendance, publication limits and material quotas derive from records in Rust. Re-run the affected installers before enabling the updated routes.

`--deletion-accounts` explicitly extends the platform review login with the guarded account and document projections. Sensitive credentials are excluded. Review stops on unknown references or protected records. The supported physical execution scope is unchanged. Read models for invitation limits, topic groups, grades, wiki and mail now consume bounded records or stream grouped identifiers.

`luminovia-academy` handles signed local deployments with an explicitly configured absolute `PORTAL_ACADEMY_OPERATOR_BIN` and Unix PGHOST. The operator checks signatures before making a change. The optional `--deletion-all` installer extends read-only reference inspection to every registered target class. It does not activate physical deletion. Service token and Academy brand writes verify the installation identifier inside the command transaction.

Native maintenance and private workers are opt-in. See luminovia-maintenance.md for the dedicated operator timer. Install luminovia-worker@.service and its mail isolation override only for configured families. The native-compose.yml overlay mounts the Edge sockets and per-family keys separately from the dedicated mail socket under /run/luminovia-mail. The Rust event writers own only explicitly guarded command paths. Other writers retain their existing effects.

The Rust command login now needs the updated reader installation before process restart. Accounting emits webhook facts for issued invoices, payments, credits and refunds only from newly written records. Native notification rows bind returned IDs, origin ACLs and transaction ownership, including savepoints. Update-only notices and unmatched writers retain their existing handling.

Set the GitHub variable PORTAL_RUST_PACKAGE=1 only for a host prepared to consume the native runtime. The existing immutable green-main package can then include pinned x86-64 release builds, their build inventory and service templates. Packaging alone neither starts services nor changes routing or DB roles.

### Managed native runtime on KVM 1

Review the [projection inventory and upgrade order](../../../docs/architecture/revamp/projection-releases.md) even when the release has no new migration files.

This is an opt-in upgrade path for **already provisioned** services. First install the updated controller through a normal approved release. Keep all runtime flags off until the initial reviewed native installation, dedicated database logins, scoped view grants and systemd configuration are complete. No database or routing privileges are provisioned by packaging.

* The first approved native package supplies executables under /opt/luminovia-portal/source/deploy/hostinger/rust. Verify the approved manifest and build.json, then set the directory and only the five executables to root-owned mode 0755. Keep configuration out of this directory. Use managed-runtime.conf as a systemd service drop-in for each managed Rust service. The host source tree can remain private. Keep proxy, socket, unit files and credentials operator-owned. Run the existing bootstrap and rehearse the cutover on an isolated database before enabling managed updates.
* The separate [account removal profile](../../../docs/architecture/revamp/edge-removal.md#account-profile) uses one additional Rust executable outside the shared systemd directory. Its `removalAuth` build record and manifest entry must agree. Keep it inactive on installations without this profile. An existing five-binary controller can receive the new package with the profile disabled. Upgrade the controller before provisioning the bridge.
* In private/selfhost.env set PORTAL_RUST_RUNTIME=1 and PORTAL_RUST_READER_LOGIN. Add PORTAL_RUST_COMMAND_LOGIN when writing. Optional dedicated login settings have the same prefix and suffix with CHAT, CALENDAR or DELETION. For mail configuration set PORTAL_RUST_MAIL_WRITER_LOGIN to the same command login. Specify login names only. Their passwords stay in separate service credentials. These settings are independent of the public Caddy flags in private/web.env.
* Match every enabled worker to PORTAL_RUST_<FAMILY>_WORKER=1 and a distinct PORTAL_RUST_<FAMILY>_LOGIN, except PLATFORM which uses the normal reader and command settings. Prepare the socket and key directories before enabling the native Edge overlay. Explicitly include an already approved retention timer with PORTAL_RUST_MAINTENANCE=1. The installer never approves or changes a retention schedule.
* Before enabling PORTAL_RUST_MAIL_WORKER=1 on this host, provision the mail worker service and its isolation override. Set PORTAL_RUST_MAIL_GID to the numeric host GID of luminovia-mail. Install a separate copy of the matching mail IPC key at /etc/luminovia/mail-relay/ipc.key with owner UID 10001, mode 0600, under a root-owned 0700 directory. Keep this key outside the Edge tree. The updater adds native-mail.yml to selfhost Compose and clears the relay's legacy gateway credentials. Include that overlay for manual Compose operations too. Recreate the relay after replacing the key file or recreating the worker runtime directory so its read-only mounts use the new inodes. The loopback health check authenticates to the worker and verifies the installation scope without fetching mail credentials. Configure independently run mail and push clients with the same worker flag and a private LUMINOVIA_MAIL_WORKER_KEY_FILE each.
* Active API, proxy socket and selected worker binaries must match the installed release. The controller checks the published manifest, stops native services under the existing maintenance lock, installs only the named projections from an isolated credential-free reader, then checks the exact process executables, loopback liveness and worker sockets before reopening writes. If installation fails, the existing fenced update handling remains in control. Do not mix independently managed binaries with this mode.

LMS event emitters cover the course workspace, grades, enrolments, attendance and first assignment publication. Chat mutations handle their revision, pin and archive effects. Recorded-plan claim receipts are deferred until the end of the Rust command transaction. Other unmarked writes continue to use their existing database hooks.

The writer handles activity attribution in the same mutation as covered commands and emits scoped course milestones. Enrolment changes preserve previously pinned content. Fresh enrolments use the current course policy and revision under the course lock. The guarded transfer and illness paths retire stale offers and do not send a closure notice for a partial emergency retirement. Provision the updated reader and writer before activating this build.

The native publication boundary collects job IDs in request-local Rust state for multi-step plans. Matching and one-time course notices are resolved only against final publication state and a scoped transaction-owned job. Unapplied plans and failed commands send nothing. Existing legacy writers retain their deferred publication triggers. Signed allocation, import and recorded assignment paths now evaluate additional claim rules in Rust without altering capacity constraints.

The managed finance-db binary always uses the direct dashboard, overview and forecast. Remove legacy calendar service-role and URL variables from its environment and configure the dedicated calendar socket credentials when serving feeds. A finance-enabled server cannot start without reader credentials. The isolated HTTP-only builds are separate. See luminovia-publication.md for the two reviewed timers for courses and jobs. After the publication schedule is approved and active, include the shared timer in the updater lock with PORTAL_RUST_PUBLICATION=1.

Native calendar windows accept explicit-offset ISO timestamps and use Rust for parsing and microsecond normalization. Device consent and company access epoch changes are checked on locked rows. Covered activity commands use typed Rust statements and scope-limited projections with exact statement digests. Deploy the corresponding writer projections first. Uncovered writes retain their existing audit hooks.

The private webhook family uses a NOINHERIT login without memberships, provisioned with luminovia-reader --webhook-worker login. Configure PORTAL_RUST_WEBHOOK_WORKER=1 and PORTAL_RUST_WEBHOOK_LOGIN in the managed updater plus the corresponding worker key and database settings. Install the webhook isolation override so that the dedicated egress client has /run/luminovia-webhook/webhook.sock and LUMINOVIA_WEBHOOK_WORKER_KEY_FILE, never exposed in Edge. The client uses its own PORTAL_RUST_WEBHOOK_WORKER toggle. Preparation rechecks the live lease and account, subscription and resource facts. See native-database.md before considering the optional database socket. A separate operator retirement planner is documented in docs/architecture/revamp/rpc-retirement.md. No retirement, host provisioning or feature switch is automatic.

Course start alerts require the explicit schedule in course-start-alerts.md. The optional mail overlay uses a dedicated relay identity. See docs/architecture/revamp/native-only-preflight.md before enabling strict transport. Reinstall writer projections with each change to guarded effects. Additional removal kinds are staged only, execution stays disabled.

### Existing finance API clients

In Schema 5 native mode there is no Edge HTTP facade; `commission_report`,
`finance_earnings` and `company_invoice_intake_candidates` remain exposed on
the `/rest/v1/rpc/` allowlist and are served natively without Edge
dispatchers. Gross report permissions and the personal or finance-wide
earnings scope are the same as for snapshot requests. The original earnings
method accepts only `p_all`. Use the snapshot method for a specific claim.

The company invoice picker returns at most 200 eligible agreements, newest
first, after the same reservation and staffing exclusions as the paged
picker. Decimal charges stay strings. The existing company membership
check applies even to staff. Refresh the receivable projections with the
gateway and binaries so both picker routes share those restrictions.

### Native package inventory and mail status

For schema 4 and 5, the offline Rust release tool validates the non-browser
input inventory before emitting the runtime ownership fields in build.json.
Unexpected JavaScript or TypeScript, old delivery workers, Deno inputs,
application migration files and all `supabase/functions/` paths stop
packaging. The DejaVu Sans PDF font and license/provenance are embedded and
sourced from `backend/src/assets/`; schema 4 and 5 packages retain the font
license and provenance at `deploy/hostinger/licenses/DejaVu/LICENSE-DejaVu.txt`
and `deploy/hostinger/licenses/DejaVu/README.md`. The gateway and
mail overlays for schema 5 use the same verified backend tree that supplies
the compiled maintenance verifier. The updater still checks the final package
against the installed profile before enabling it.

When native mail administration is enabled, an unreadable or invalid relay
credential at API startup disables connection checks. An authorized status
request reports relay_configured=false. A check returns HTTP 503 without
queuing a ticket. Repair the credential and restart the finance service to
reload it. The status field describes local configuration, not relay reachability.
The service manager must still be able to load any required unit credentials.

### Native gateway without the Edge container

The optional `PORTAL_RUST_NO_EDGE=1` setting must match in both
`web.env` and `selfhost.env`. Leave it unset for mixed hosts. First deploy
the updated controller, Compose files and route catalogue with the switch
off. Confirm storage-only mode and all native routes, including account
removal, LTI, documents, uploads and branding, before switching over.

During a managed maintenance window, apply the native Compose overlay
`selfhost/compose.native.yml` after the existing backend overlays. Schema 5
(`native-compose-v1`) defines only the seven base services in
`selfhost/compose.yml` (`db`, `auth`, `rest`, `realtime`, `storage`, `api-gw`,
`mailpit`) plus the native Rust workers and overlays (`finance/native-mail.yml`,
`finance/native-mail-admin.yml`, `finance/native-database.yml`,
`finance/native-removal-auth.yml`), with no `functions` service, no `deno`
profile, no `deno-cache` volume and no `supabase/functions/` tree. Remove any
former `functions` container from the project and recreate the gateway and web
service with the matching settings. The updater refuses even a stopped Edge
container, verifies the native cluster file against the Rust renderer and leaves
Auth, Storage, Realtime and REST enabled. Unmatched public function requests
return 404.

Schema 4 and 5 releases omit all Edge dispatcher and adapter sources. The
updater removes previously installed legacy copies only when their recorded
hashes are known and still match. Regenerate native gateway files with the
[Rust gateway generation command](../../../docs/architecture/revamp/native-only-preflight.md#gateway-coverage)
after changes.

After every recipient runs the updated controller and has completed both
native handoffs, the release workflow can set `PORTAL_RUST_NO_EDGE=1`
together with `PORTAL_RUST_PACKAGE=1`, `PORTAL_RUST_STORAGE_ONLY=1`
and `PORTAL_RUST_DELIVERY_ONLY=1`. This produces schema 4 without Deno
configuration, dispatchers or executable Supabase function sources. A
mixed host rejects this package. Keep the workflow flag unset while
any recipient still depends on those files.

The updater records `nativeFunctionOwner=native-functions-v1` on the
first successful schema 3, 4 or 5 publication. Subsequent updates require
the native profile and cannot move to an earlier schema. Enabling the profile alone still allows the
last mixed package during the handoff. The updater retires tracked
Deno configuration and lockfiles only when their installed hashes match.

For schema 5, install the schema-5-aware controller first on every recipient.
Keep all four schema 4 flags enabled and add `PORTAL_RUST_NATIVE_COMPOSE=1`
to the release environment. This omits the Edge image, service, mounts and
Deno cache declaration. The Rust maintenance binary checks the service
inventory, relay and both overlay digests. Only the recorded, unchanged
legacy overlay may be retired. Existing Docker volumes are left intact.
After a successful handoff the controller records
`nativeComposeOwner=native-compose-v1` and requires schema 5 on later releases.

Schema 5 packages remove the legacy SQL scheduler fallback from the database
health check. Keep `PORTAL_RUST_STORAGE_ONLY=1` in the private
`selfhost.env`; Compose passes it into the database container, where the
health check uses it to accept the storage-only runtime without running legacy
schedule bootstrap SQL. The Rust maintenance timers own retention after this
handoff; provision and enable the approved timer units as described in
[`luminovia-maintenance.md`](luminovia-maintenance.md). The handoff does not
waive the required native preflight or the isolated PostgreSQL image preflight
for database image changes.

Schema 4 also replaces the Python mail relay with the same pinned
`luminovia-worker` executable used by the host, mounted read-only into a
separate distroless container. Its `--mail-relay` mode uses the mail IPC
key and socket only. No database URL or Supabase service key is needed.
The relay shares the Auth network namespace. Auth submits over loopback
on 2525, notification delivery uses 2526, and the authenticated connection
check uses 8080. The local `--mail-relay-health` command checks the relay
and signed worker response. SMTP and IMAP use TLS with the configured
hostname and a pinned public address. A lost final DATA reply remains
an uncertain delivery.

The release builder inserts the service definition from
`backend/src/bin/maintenance/native-relay.yml` into the standalone Compose
file. Before stopping services, the controller runs the candidate's
`luminovia-maintenance --verify-native-relay` against that file in isolation.
It also checks the resolved executable, bind mount, and health check after
Compose applies overlays. Keep the controller and verifier in sync.

Install the schema 4 controller before publishing this profile. Older
controllers reject its build metadata. An installation still serving
mixed releases keeps the previous relay until the native handoff. A
successful schema 4 publication records `nativeRelayOwner=native-relay-v1`.
