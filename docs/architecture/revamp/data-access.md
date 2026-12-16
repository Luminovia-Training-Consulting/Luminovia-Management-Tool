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

These boundaries cover individual operations. Other operations in the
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

The first DAO pass started from commit `d3afca3` with 4,577 query prefixes
in 562 files. It leaves 4,575 in 569 files, zero explicit SQLx raw batch
calls and 21 SQL safety assertions. Twenty assertions concern deletion
scope, identifiers and locking. The remaining one imports a validated
mail snapshot. PostgreSQL does not accept a bound value in every identifier
or utility statement position. Review the origin of each fragment before
changing those paths. Never put request strings in an assertion.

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
