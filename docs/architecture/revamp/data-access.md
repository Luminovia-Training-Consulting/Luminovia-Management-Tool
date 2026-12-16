# Rust data access

## Where a change belongs

Start at the scoped transaction in `backend/src/invoice_repository`.
Obtain the actor and permissions on that transaction. Pass its connection
to the domain DAO. Keep input validation, status precedence, pricing,
eligibility and response shaping in Rust. Keep database permissions, keys,
constraints, atomic updates, locks and transaction isolation at the storage
boundary. A browser preview never grants access or authorizes a payment.

Use SQLx with fixed statements and bound values. The crate already uses
SQLx for its Supabase PostgreSQL connections and transaction lifetimes.
The DAOs reuse that pool. Adding a second ORM and connection pool would
complicate sharing a session and its row-level policies. SQLx itself is
a database client. The current DAOs still contain SQL text.

| Area | Data boundary | Rust responsibility |
| --- | --- | --- |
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
module and caps dynamic SQL assertions by file. It runs in the standard
Cargo test suite. New operations must use DAO methods with bound values.
Keep business modules independent of SQL, including query strings.

Deletion checks reuse the validated primary-key columns in the current
catalogue snapshot. The access DAO checks all nonempty tables together
before external work and repeats the check before physical removal. It
rejects partial, unexpected and duplicate results. The execution allowlist
is separate from the preview registry. A payment remains ineligible for
physical deletion even when its preview is visible.

Outside training these boundaries cover individual operations. Other operations in the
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

After the training and deletion pass there are 4,580 explicit SQLx query
prefixes in 574 source files. Of these, 53 occur in 18 files named
`dao.rs` or ending in `_dao.rs`. Splitting a general statement into typed
operations can increase this count. File names alone do not prove that
the other calls are correctly isolated.

There are zero explicit SQLx raw batch calls and 19 SQL safety assertions,
down from 21 at `962205f`. Eighteen concern deletion scope, identifiers and
locking. The remaining one imports a validated mail snapshot. PostgreSQL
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
