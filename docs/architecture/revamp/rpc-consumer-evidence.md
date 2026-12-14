# RPC consumer evidence

## Scope and method

This addendum resolves the two Edge callsite families previously left open in
[`application-inventory.md`](application-inventory.md#rpc-name-and-overload-reconciliation-source-only):
`supabase/functions/accounts/handler.ts`, `accounts/index.ts`, and
`files/index.ts`. It is source evidence at base revision
`23beda59c296b121d1611eeb2002452375e59844`; it does not establish a deployed
route, active function, database catalogue object, effective grant, or
non-repository consumer.

The search used `rg -n 'call\\("|deletionCall\\("|deps\\.rpc\\('` for the
accounts handler, `rg -n 'rpc\\('` for the files entry, then followed each
dispatch variable to its assignments/branches. Consumer tracing searched
literal `functions.invoke`, `fetch`/endpoint construction and account/file
feature adapters across first-party `src/`, `tests/`, OpenAPI and developer API
contract sources. This is a bounded syntax/call-graph review; it cannot find
arbitrary downstream source, installed URL rewrites, computed names not
represented in these paths, generated clients outside the checkout, or runtime
traffic.

## Accounts Edge façade

`src/features/accounts/api.ts:89-111` is the identified browser adapter: it
passes a relative path to `db().functions.invoke("accounts/v1/${path}")`.
Its page/query/mutation callers live in `src/features/accounts/` (including
`accounts.test.tsx`, `account-api-access.tsx`, and API contract tests). The
separate company-participant and Academy account admin contracts are also
represented in `src/features/developer-api/academy-administration-contract.ts`.
`supabase/functions/accounts/openapi.ts:221` defines the account HTTP contract;
its declared paths are useful contract evidence, not proof of deployed ingress
or complete client population. The `/v1` handler routes are in
`supabase/functions/accounts/handler.ts:536-657,659-970`.

The route-to-RPC source dispatch is finite in this handler:

| Route / operation | RPC names selected in source | Evidence |
| --- | --- | --- |
| Account profile, roles, users, organisation and status administration | `account_me`, `save_account_profile`, `account_role_catalog`, `account_users`, `manage_client_organisation`, `set_account_roles_checked`, `set_roles_with_participant_company`, `set_account_roles`, `set_account_roles_with_organisation`, `set_user_active` | `handler.ts:659-672,770-788,835-881` |
| Deletion access, listing, preview and confirmation | `deletion_access`, `deletion_operations`, `deletion_resources`, `deletion_preview`, `deletion_confirm` | `handler.ts:509-617`; operation resume calls the separate `executeDeletion` dependency at `531-534,642-655` |
| Account creation reservation | `reserve_participant_account_creation` or `reserve_account_creation` | `handler.ts:700-711`; subsequent completion/cleanup uses dependencies bound in `accounts/index.ts:185-205` |
| Invitation reservation/retry | `academy_reserve_invitation_delivery_retry` or `reserve_academy_account` for Academy paths; `reserve_participant_account_creation` / `reserve_account_creation` for account creation; `reserve_class_participant_invitation` or `reserve_company_participant_invitation` for company participant invitation; `reserve_invitation_delivery_retry` or `reserve_account_invitation` for ordinary invitation paths | `handler.ts:385-391,700-711,895-906,945-958` |

Some names in the final row overlap creation flow by design; the table records
the exact branch-selected names rather than implying every route uses all
operations. The helper `call(name, args)` at `handler.ts:486-507` and
`deletionCall(name,args)` at `512-529` accept a string parameter, but every
production invocation in this file is supplied from the literal selections
above. This evidence does not establish the RPC's current signature,
implementation, or authority checks.

`accounts/index.ts:19-23,77-96` creates a request-scoped caller client and
forwards names through `caller(token).rpc(name,args)`. The caller-token path is
distinct from service-client helpers. Other explicit server-only RPCs at
`index.ts:57,98-150,189-218` include installation capability lookup, deletion
execution/permit/work/complete stages, account-creation completion, and
invitation completion. These are service integration steps and are not
browser-selected business RPC endpoints; `index.ts:98-150` still binds a
caller JWT for the `deletion_execution` step. A service key's presence does
not prove deployed configuration, and source comments are not database ACL
evidence.

Additional handler-selected privileged RPC names are `claim_company_participant_invitation`,
`finish_company_participant_invitation`, `_record_account_access_mail`,
`reserve_academy_company_invitation`, `finish_academy_account`,
`academy_reject_invitation_delivery`, and the account/invitation completion
helpers (see `handler.ts:197-218,277-285,374-459`). `accounts/index.ts:185-218`
binds those lifecycle callbacks to service RPCs including
`complete_account_creation`, `complete_invitation_delivery_failure`, and
`complete_account_invitation`. They are finite internal integration calls,
not operations exposed through the generic caller RPC path. The static source
establishes their intended client selection only; the database bodies, grants,
runtime secrets and deployments remain unverified.

## Files Edge gateway

The general repository browser adapter is `src/features/files/api.ts:58-69`;
its transfer helpers call `functions/v1/files` with the native access token and
publishable key. Upload variants and mode selection are in
`src/features/files/api.ts:70-215` and later transfer/download helpers. Academy
branding uses separate authenticated fetch adapters:
`src/features/branding/academy-logo.ts:65-85` and
`src/features/branding/academy-pwa-icon.ts:55-84`. File operation consumers
include the files feature modules and generated/developer API surface; the
latter is descriptive source, not a population census.

The gateway has finite branch-selected caller RPC families and several
service-key lifecycle calls. For uploads, the key dispatch is
`supabase/functions/files/index.ts:402-510`: archive reservation selects
`reserve_course_h5p_package` / `reserve_course_scorm_package`; portfolio or
receipt upload selects `reserve_learning_portfolio_evidence` /
`reserve_expense_receipt`; company contract selects
`reserve_organisation_contract`; assignment/exam/ordinary submission selects
`reserve_course_assignment_submission`, `reserve_course_exam_submission`, or
`reserve_course_submission`; other branches select
`reserve_academy_attendance_pdf`, `reserve_academy_course_chat_file`, a
variable `examReservation`, `reserve_academy_course_material`,
`reserve_course_chat_document`, `reserve_message_document`, or
`reserve_document`. The `examReservation` value is selected at
`files/index.ts:259-263` from the exact query constants
`academyStudentExamQuery` and `academyAnswerKeyQuery`; the resulting names are
`reserve_academy_student_exam_pdf` and `reserve_academy_answer_key_pdf`
(`academy-material.ts:7-10`). Static call text alone would not expose these
values.

Upload status dispatch at `files/index.ts:535-610` selects
`course_submission_status`, `academy_attendance_upload_status`,
`academy_course_material_status`, `course_chat_upload_status`,
`course_h5p_upload_status` / `course_scorm_upload_status`,
`expense_receipt_upload_status` / `learning_portfolio_evidence_upload_status`,
and `organisation_contract_upload_status`. Upload scan/status completion at
`681-729,782-819,839-845,897-914` invokes
`course_submission_scan`, `learning_upload_scan`, or
`academy_course_material_scan`; generic document upload lifecycle RPCs are
`deletion_upload_begin`, `deletion_upload_end`, `start_document_upload_scan`,
`record_document_upload_scan_failure`, `complete_invoice_upload`, and
`complete_document_upload`. The `action` passed to completion is bounded by
the invoice-kind conditional at `897-900`.

Download/access paths include `portal_access` (`288`),
`learning_file_storage_path` (`933-939`), `job_building_block_reference` and
`get_my_permissions` (`958-969`), `profile_avatar` (`1031`),
`qualification_evidence_access` (`1075`), `organisation_contract_download`
(`1122`), `course_peer_feedback_attachment` (`1165`),
`expense_receipt_download` (`1217`), and the action-bounded
`course_scorm_download` / `course_h5p_download` (`1272-1286`). Admin download
auditing uses `record_admin_file_download` (`1348`). Public Academy PWA asset
branches use service calls `academy_pwa_manifest`, `read_academy_pwa_icon`,
`publish_academy_scanned_pwa_icon`, and `publish_academy_scanned_logo`
(`115-125,193-231`). The pre-publication checks
`check_academy_pwa_icon_write` and `check_academy_logo_write` are explicitly
called through the request's `user` client (`193-195,214-230`), not the service
client. This is source-level client selection, not proof of effective
permissions or deployment. The handler also performs caller-scoped table
reads; the RPC inventory does not cover those SQL consumers.

Dynamic expressions are bounded by source conditions: `examReservation` at
`471-477`, `endpoint` at `544-555`, upload `action` at `897-906`, and SCORM/H5P
download action at `1272-1286`. They are not safe to treat as arbitrary RPC
names, but their possible values should remain explicitly enumerated during
future refactors.

## Evidence limits and security questions

The accounts and files source paths establish that code is written to call
these names. The Supabase SDK clients in `accounts/index.ts` and `files/index.ts`
show caller-JWT use for the listed authorization RPCs and service-client use
for selected storage/scanning/completion operations. This is only source-level
identity evidence. It does not show production secret configuration, deployed
function versions, database ownership/role mapping, `SECURITY DEFINER` status,
effective `EXECUTE` grants, RLS or function-body checks. Do not infer that a
service-client operation is safe from its name or that a user-scoped call is
authorized correctly without reviewing its SQL and effective privileges.

Repository searches identify browser code and API contracts as consumers; they
do not establish whether other first-party distributions, partner clients,
scripts, or customer integrations call the account or files endpoints. No
deployed gateway aliases, DNS/rewrite inventory, access logs, or external client
source was available in this checkout. Therefore external consumer coverage,
route availability, version compatibility and runtime operation frequency
remain unresolved. Keep those claims separate from this source trace.

## Internal course pricing and finance RPCs

This bounded addendum examines the internal course price RPCs and the finance
RPCs surfaced by the native catalogue and repository search. It records source
contracts and first-party references; it does not prove which migrations are
installed in a particular database, what HTTP methods its PostgREST instance
accepts, deployed edge aliases, or external client population.

### Route and contract evidence

`src/features/developer-api/contract.ts:445-475` defines the generic RPC
OpenAPI helper with a `post` operation and a JSON request body. The checked-in
contract has explicit paths for `/rest/v1/rpc/finance_earnings_export`
(`contract.ts:2997-3005`) and `/rest/v1/rpc/finance_forecast`
(`contract.ts:3516-3533`), both generated from that POST-only helper. The
literal `contract.ts` path table does not define paths for
`internal_course_price`, `save_internal_course_prices`, `finance_statement`,
`finance_earnings`, or `commission_report`. Native operation documentation is
also generated from the RPC catalogue: for example,
`src/features/developer-api/commercial-records-contract.test.ts:252-260`
checks the published `finance_earnings_snapshot` path and asserts it has no
GET operation. Thus the literal path table is not the whole docs surface.
These are documentation contracts, not an installed route manifest.

The shared application HTTP alias map in
`supabase/functions/_shared/portal-http-methods.ts:182-184` maps
`finance_earnings`, `finance_earnings_export`, and `finance_forecast` to GET.
It contains no corresponding entries for the internal course price RPCs,
`finance_statement`, or `finance_earnings_snapshot`; `commission_report` is
explicitly mapped to GET at line 83.
This demonstrates intended aliases in checked-in configuration source only;
it does not establish that the edge function version is deployed or active.

The OpenAPI helper's POST-only annotation describes that OpenAPI operation. It
does not restrict raw PostgREST HTTP methods: PostgREST can expose GET for
read-only RPCs according to its installed function volatility and server
configuration. The absent alias-map entries likewise say nothing about raw
`/rest/v1/rpc/...` ingress. No live HTTP endpoint or installed schema was
queried for this evidence.

### Repository-visible callers

| RPC | First-party consumer evidence | Notes |
| --- | --- | --- |
| `internal_course_price` | `src/features/commercial/internal-course-prices.tsx:150-160` calls `db().rpc` with `p_job_id` | Query for an individual internal course price. |
| `save_internal_course_prices` | `internal-course-prices.tsx:63-72,95-105,166-173` calls with `p_prices` | Mutation used for one-price edits and period imports; source limits import changes to 120 in UI. |
| `finance_forecast` | `src/features/workbench/finance-api.ts:28-53` | Forecast read; supports an optional confirmed projection. |
| `finance_earnings_export` | `src/features/commercial/api.ts:128-136` | Explicit CSV/export projection. |
| `finance_earnings_snapshot` | `commercial/api.ts:110-125` | Complete earnings query without the table row cap. |
| `finance_statement` | `supabase/functions/course-documents/handler.ts:205-219` selects it for an `earnings_statement` document and invokes `dependencies.rpc(token, name, args)` at line 221 | Request-scoped token is forwarded by source; this is an Edge function consumer, not a browser `src/` adapter. |
| `finance_earnings` | No direct browser call found in the bounded `src/` search | The commercial browser uses snapshot/export variants; SQL calls and native API catalog entries are distinct evidence. |
| `commission_report` | No browser call found in the bounded `src/` search | Listed in native API catalogue and explicitly mapped to GET at `portal-http-methods.ts:83`; absence of a local UI caller does not show external absence. |

`src/features/commercial/internal-course-prices.tsx` is an application caller,
not a generic external integration. `src/features/developer-api/contract.ts`
and the native RPC catalogue are API documentation/metadata, not clients. `finance_statement` also has the Edge consumer described in the table.
Searches cover checked-in first-party source and do not enumerate generated
clients, scripts outside the searched paths, customer integrations or runtime
traffic. Consequently external consumer coverage remains unknown.

### Accepted cohort boundary

The latest comparison worktree inspected for this addendum is
`/dev/shm/luminovia-phase1-integration` at `9ad2685d29103f6f63d607445eb26ef034760b26`.
Its reviewed runtime cohort is explicitly partial (`reviewed-runtime-cohort.json`);
its reviewed claim cohort centers on `claim_job` and associated routines. The
course price and finance RPC signatures above are not classified as accepted
members by those cohort artifacts. The comparison worktree also deletes this
preexisting evidence file relative to this branch, so it is not evidence that
these findings were integrated or accepted there. Do not treat the findings
here as database replay acceptance, production installation, or a complete
routine classification.

## Cross-repository Website enquiry relay

The Website repository contains an implemented caller at revision
[`0ea02bf`](https://github.com/Luminovia-Training-Consulting/Website/tree/0ea02bfef3ec8966f2922d3c28a6c510606d93ef/integrations/portal-enquiry).
The Cloudflare Worker accepts the Website form at `/website-enquiry` and sends
`POST` to the Portal's `/backend/functions/v1/website-enquiries` or
`/functions/v1/website-enquiries`, depending on the target configuration.
The worker uses a public project key plus a separate server-only integration
credential and forwards the configured origin. It checks the HTTP 202 receipt
against the original submission UUID. Its checked-in configuration does not
enable a public Worker route.

The Website's four locked-dependency relay tests passed. A separate local
in-process check paired that exact Worker with the Portal handler at
`be43b652f54918612b02619a493e2a58178fc2be`. Both URL forms passed the
success receipt, retry conflict, quota rejection and mismatched integration
credential cases (eight checks). The last case never called the handler's
persistence adapter. The pair used fictional requests, a stub challenge
verification response and a stub persistence adapter. The test establishes
caller and handler compatibility; deployment routing, live challenge service
and persistence need separate evidence.

Public sibling repository discovery covered the Website, CBW-Zusatzunterricht
and the organization profile repository as listed on 2026-12-13. A scoped
source search surfaced the Website Worker. Record deployed Worker routes and
versions, supported Academy package versions, integration ownership and
available redacted request evidence with the applicable installation owners
before retiring any affected route. Public source discovery cannot establish
the set of private clients or their traffic.

## Dynamic RPC source audit

At `ff660bd99bb28a178447d828756da26bc610b72e`, all 44 dynamic callsites
from the inventory matched their exact Git blob IDs and source lines.
The browser and Edge source trees match the original inventory revision.
The audit traced finite name and argument sets for 35 callsites. Nine
remaining dynamic names are test-only mock forwarders with unresolved
exhaustive name sets.

| Scope | Sites | Verified source observations |
| --- | ---: | --- |
| Browser application | 10 | The accounting and chat helpers forward checked-in names and argument objects. Invoice intake has five traced operations. Finance, manual assignment, course actions, closeout and H5P use explicit branches. The generic `src/lib/rpc.ts:8` wrapper has 13 traced literal-name calls in the comments and people modules. |
| Browser tests | 14 | Five mock sites have finite name sets within the traced fixtures. Nine remain test forwarders. |
| Accounts Edge | 5 | The caller adapter at `supabase/functions/accounts/index.ts:88` has 23 traced names. Its service adapter at line 92 has six. The invitation branch adds `p_class_id` only for the class reservation path. |
| Course documents Edge | 4 | Validated kinds select 11 names for preparation and journaling. The final download recheck can call six names with the original arguments. |
| Files Edge | 11 | Nine positions use a caller client and two use a service client. Upload and archive actions are bounded by the validated input. The download path rechecks authorization after reading storage. |

The verified call shapes inform the compatibility matrix. Installed
dispatch, exact overload resolution, effective grants and active external
clients need separate evidence.

## Caller reconciliation at `758ac23a53b094347ab55492a2e0a5e6c7189b66`

The source scan includes tests under `src` and `supabase/functions`.
It returned 752 sites and 12 Edge entry points. The 652 browser RPC sites
include 24 dynamic names (10 application sites and 14 tests). The 91 Edge
RPC sites include 20 dynamic names. Seven Edge invocations and two Realtime
channels make up the remainder. The additional literal browser call since
the 786-source preview is `invoice_records`. A named site does not establish
the selected overload or the actor's effective access.

| Boundary | Caller and evidence | Compatibility obligation |
| --- | --- | --- |
| Invoice history | `src/features/commercial/finance.tsx` and `api.ts` | Bind the viewer, effective all-user scope and local day. Local filters require a complete, unfiltered history response. Never combine pages to infer full totals. |
| Wider invoice summary | `invoiceOverviewQuery` in the same API module | After the recorded scan, this caller moved to `invoices` with embedded active `payment_records`. Verify the last payment key against a separate descending embed and apply a transport limit of 1,000 invoices. The received row count must equal the exact authorised total, including when exactly 1,000 rows arrive. Incomplete results fall back to `invoice_history_overview`. Propagate RPC errors and cancellation. |
| Dashboard | `backend/src/bin/finance/repository.rs`, `src/features/commercial/dashboard-totals.ts`, migration 20261213180000 | Preserve the caller bearer and the literal inputs projection. Platform, company and lecturer scopes are distinct. Preserve the no-argument aggregate and the server fallback above 512 input rows. |
| Workbench | `src/features/workbench/finance-api.ts`, migration 20261213170000 | Preserve browser confirmed and payment variants, the separate gross permission, and the original full forecast and export path. |
| Staff contract review | `src/features/commercial/contracts.tsx`, `src/features/files/api.ts`, `supabase/functions/files/index.ts`, migration 20261213160000 | Bind owner and version to the caller's current staff grant. Recheck registration candidates around the download audit. Organisation contract downloads use a separate action. |
| Company contract decision | `src/features/operations/company-contracts.tsx`, migration 20261213161000 | Keep the organisation, document, approval and expiry arguments, the organisation and contract permissions, and the locked framework checks for course authors. |

The SDK scan excludes the Rust calendar and finance repositories, including
`calendar_subscription_snapshot`. It also misses raw HTTP dispatch in
`supabase/functions/portal-api/handler.ts`. Preserve the distinction between
account-token dispatch and native bearer requests. The portal GET aliases in
`supabase/functions/_shared/portal-http-methods.ts` are separate from the
native POST contracts in `src/features/developer-api/contract.ts`.
`scripts/commercial-api-check.mjs`, `scripts/organisation-contracts-api-check.mjs`
and `deploy/hostinger/maintenance/candidate-upgrade-probe.mjs` are test
clients. Neither their presence nor the absence of an SDK call settles usage
by installed partner integrations. External deployment and traffic evidence
remain outstanding.

For a matching source scan and trusted catalogue export, run the offline
Rust comparison from the repository root.

```sh
cargo run --locked --manifest-path backend/Cargo.toml --features revamp-tools --example reconcile_inventory -- --source "$SOURCE" --catalogue "$CATALOGUE"
```

The decoded output matched the complete JavaScript reference for the older
778-source fixture. Reconciliation is by exact public name. Overloaded names
remain ambiguous and routines without visible callers remain protected.

## Calendar subscription callers

At pinned base `e2f64de626b935e0f4988bee63f8a5ae33defbeb`,
`src/features/calendar/subscriptions-api.ts:14-23` lists actor-scoped
metadata with `my_calendar_subscriptions`. Lines 35-48 build the feed URL `GET {VITE_SUPABASE_URL}/functions/v1/calendar-feed?token=…`;
Lines 51-76 save and revoke through `save_calendar_subscription` and
`revoke_calendar_subscription`. `subscriptions.tsx:65-82,145-171` shows
versioned create/rotation and revoke UI, while lines 220-232 keep the returned
feed address only in component memory. The intended feed consumers are external
calendar clients able to fetch a tokenized calendar URL. Source establishes
intent only: deployed subscription population, actual client identities,
request volume, installation routing and traffic are unknown.

The legacy Deno entry `supabase/functions/calendar-feed/index.ts:1-27`
creates the feed handler and requests `calendar_subscription_snapshot` through
its database client. In this Rust source the outbound `CalendarRpc` adapter is
`backend/src/bin/calendar/rpc.rs:115-130`, and
`backend/src/bin/calendar/mod.rs:8-9,30-33` plus
`backend/src/bin/luminovia-api.rs:278-292` gate its gateway route setup with
`cfg(test)`: this is test/comparison evidence, not production route
registration. The application configures `calendar::direct::configured` at
`backend/src/bin/luminovia-api.rs:369-375`; the reader at
`backend/src/bin/calendar/direct.rs:7-20,21-25` checks its dedicated login's
read scope and rejects the service-role/HTTP configuration. `mod.rs:1-3`
declares the direct reader in application builds and the RPC adapter only for
tests. Rust also dispatches the three management RPCs in
`backend/src/invoice_repository/preferences.rs:51-53`.

Both `supabase/functions/calendar-feed/handler.ts:119-152` and
`backend/src/bin/calendar/mod.rs:40-82,112-128` check GET and one
lowercase hex capability, pass its SHA-256 digest to storage, and read
the calendar facts twice before returning the feed.

Grant evidence: `docs/API_REFERENCE.md:358` records the snapshot function as
`service_role` / `INVOKER`. For browser management RPCs,
`docs/architecture/revamp/native-api.md:491,623,635` records Rust provider
dispatch (`rustFinance` for list; `rustPricing` for save/revoke) and the
`FINANCE` / `PRICING` session grant categories. These are source/catalogue and
provider metadata, not proof of effective grants in an installed database.
The direct reader's `SAFE_LOGIN` predicate in
`backend/src/bin/calendar/direct.rs:12-17` requires SELECT on the three
`private.feed_*` projections and denies SELECT on subscription authorization
tables and `public.personal_events`; `direct.rs:34-46` checks that predicate
as the pool opens each connection. Effective grants, active provider dispatch,
service mode and deployed parity remain unknown; no retirement is inferred.

Ingress evidence is conditional. In `deploy/hostinger/Caddyfile:213-216`,
native-only mode returns 404 for the feed unless it is GET under the accepted
`/backend/functions/v1/calendar-feed` original-URI form. At lines 251-258,
`PORTAL_RUST_CALENDAR` gates proxying the exact feed path to the private
finance socket; line 254 is that path matcher. Line 452 includes feed and RPC
paths in the strict-unavailable deny matcher. The systemd unit
`deploy/hostinger/finance/luminovia-finance.service:1-18` describes an optional
loopback comparison process with no public routing; the guide
`deploy/hostinger/finance/README.md:300-314,527-536` describes the conditional
calendar switch and separate direct database reader configuration. These files
do not establish the effective production Caddy config, unit installation,
flag value or route. OpenAPI contract evidence is at
`src/features/developer-api/contract.ts:4080-4092,7985-8016`: it describes the
management operations and feed URL contract as metadata. Browser tests in
`src/features/calendar/subscriptions.test.tsx`, Deno handler tests in
`supabase/functions/calendar-feed/handler_test.ts`, Rust adapter tests in
`backend/src/bin/calendar/rpc.rs`, and `tests/e2e/calendar-connected.spec.ts`
are present test evidence, not proof of deployed consumers or grants. The Rust
gateway route fixture is guarded by `cfg(test)` as noted above.

Repeatable bounded source search from the repository root:

```sh
rg -n 'calendarSubscriptionUrl|calendar-feed|my_calendar_subscriptions|save_calendar_subscription|revoke_calendar_subscription|calendar_subscription_snapshot|PORTAL_RUST_CALENDAR|LUMINOVIA_CALENDAR_DB|rustFinance|rustPricing' src/features/calendar backend/src/bin/calendar backend/src/invoice_repository/preferences.rs backend/src/bin/luminovia-api.rs backend/src/bin/maintenance/ingress.rs supabase/functions/calendar-feed deploy/hostinger/Caddyfile deploy/hostinger/compose.yml deploy/hostinger/finance/luminovia-finance.service deploy/hostinger/finance/README.md docs/architecture/revamp/native-api.md docs/API_REFERENCE.md src/features/developer-api/contract.ts tests/e2e/calendar-connected.spec.ts
```

This search does not enumerate arbitrary external clients, installed route
rewrites, deployment state, traffic, database catalogue overloads, or effective
grants. Do not infer that the legacy service or any RPC is unused or retired.
