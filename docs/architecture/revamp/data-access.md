# Rust data access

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
| Changes | `jobs/changes/dao.rs` | Validate cursor inputs and build the next page |
| Notifications | `notification_create/dao.rs` | Establish transaction-local insert context before fan-out |
| Webhooks | `webhook_worker/dao.rs` | Recheck revocation and licence facts before signing |
| Preparation | `training/overview/dao.rs` and `training/readiness/dao.rs` | Rank the bounded page and evaluate checks |
| Scheduling | `training/operations/dao.rs` and `training/receipts/dao.rs` | Match slots and claims, aggregate coverage, compare acknowledgements |
| Delivery | `training/delivery_plan/dao.rs`, `training/delivery_view/dao.rs` and `training/venues_dao.rs` | Validate overrides, enforce version checks and resolve per-session details |
| Messaging | `messaging/changes/dao.rs` | Validate reactions and update history generation |
| Deletion | `deletion_review/roots_dao.rs` and `deletion_review/removal/dao.rs` | Keep review visibility separate from physical existence and fail closed on missing grants |

The training module now sends its queries through nine DAO files. Its
readiness inputs and some delivery projections still return database rows.
The inventory test checks for direct SQLx execution calls in the training
module and the eight jobs areas listed above. It caps dynamic SQL assertions by file. It runs in the standard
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

## Review a checkout without Node

From the repository root run

```sh
cargo run --locked --manifest-path backend/Cargo.toml --example data_access_inventory > /tmp/luminovia-access.tsv
cargo test --locked --manifest-path backend/Cargo.toml --example data_access_inventory
cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api
```

The tab-separated inventory lists occurrences in Rust sources under
`backend/src`. It counts explicit SQLx query prefixes, raw batch calls and
SQL safety assertions. These are textual review hints. They can include
comments and tests, miss aliases and generated code, and do not count
queries executed in production. Review the reader's view definitions
separately. A count of zero raw batch calls does not mean zero embedded SQL.

After the marketplace pass there are 4,579 explicit SQLx query
prefixes in 570 source files. Of these, 121 occur in 26 files named
`dao.rs` or ending in `_dao.rs`. The last column tracks the SQLx
`query*_with` family. These markers alone cannot prove use of a builder.
The eight jobs DAOs account for 68 calls. Forty use SeaQuery. All statements in
`views`, `dispatch/history`, `picker` and `handoffs` use the builder.
Shared waitlist detail loading and actor-scoped removal replace two
pairs of nearly identical statements. The 28 remaining calls comprise
16 in discovery, nine in matching, two in personal history and one in
briefing. The briefing mutation writes a linked activity record and is
fingerprinted by the installer. Preserve both properties when replacing
it. Some adapters still return SQLx rows to existing shared decoders.
The inventory test caps this remainder and rejects direct custom
expressions in these adapters. It is a regression check, not a SQL parser.

There are zero explicit SQLx raw batch calls and 20 SQL safety assertions.
One handles SeaQuery output, 18 concern deletion scope, identifiers and
locking, and one imports a validated mail snapshot. PostgreSQL
does not accept a bound value in every identifier or utility statement
position. Review the origin of each fragment before changing those paths.
Never put request strings in an assertion.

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
