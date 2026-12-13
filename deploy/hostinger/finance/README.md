# Optional KVM 1 finance comparison

This unit runs a loopback-only process on the host. It is intentionally outside
the CMS updater and has no boot target. Starting it does not redirect web
traffic. Keep the existing Supabase gateway and SQL contracts available.

## Build and rehearse

From the reviewed checkout on a compatible Linux builder with the repository
toolchain, run the following commands. The test starts the real binary with a
clean environment, a local fixture gateway and a fictional session. It verifies
all three finance routes, missing authentication, cache headers and SIGTERM.
It needs no database credentials.

```sh
cd backend
cargo test --locked --features finance-api --test finance_process
cargo build --release --locked --features finance-api --bin luminovia-api
```

Record the exact commit, binary digest and linked OpenSSL runtime. Verify the
digest on the host before staging the root-owned executable at
`/opt/luminovia-portal/finance/luminovia-api`. Use a separate root-owned
`/etc/luminovia/finance.env` with mode 0600 containing only the two settings
below. Substitute the current publishable key from the existing public client
configuration. Never supply the self-host environment file, a user session,
an anonymous JWT or a service key.

```dotenv
LUMINOVIA_FINANCE_SUPABASE_URL=https://cms.luminovia.org/backend
LUMINOVIA_FINANCE_PUBLISHABLE_KEY=sb_publishable_REPLACE
```

The existing gateway must strip the exact `/backend` prefix and forward to
Supabase. Never point it back at this adapter. Confirm both the dashboard
and browser finance input revisions are installed before authenticated
comparisons. The executable also supports a direct Supabase origin.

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

## Optional direct invoice reads

Build with `--features finance-db` to include the SQLx reader. The normal
`finance-api` build and existing unit require no changes. The direct path
serves POST requests under `/rest/v1/rpc/` for `invoice_history_overview`,
`invoice_history`, `invoice_record`, `invoice_records`, `invoice_payments`,
`finance_earnings_snapshot`, `finance_earnings_export`,
`commission_report_snapshot` and `job_commission_report`.
Only the overview has an API-only implementation in this binary. Without it, leave these endpoints routed to PostgREST. Rust calculates
due priorities, filtered pages, the report, receipt payment totals, last payment dates and claim lists.
Payment history includes reversed entries with the original correction reason.
Only the owner or a caller with finance management access can read it.
With the direct connection configured, all four forecast projections use
SQLx. The API-only comparison build still forwards requests to the gateway.
The dashboard can also use SQLx.

### Direct forecast prerequisite

Install [forecast-reader.sql](forecast-reader.sql) as the schema owner after
dashboard-reader.sql and before starting the updated direct reader. The
private views are restricted to the dedicated session login with an active
finance manager. Gross access is checked separately. Keep this schema out of
the exposed PostgREST schema list. No write permission is required.

Rust groups confirmed assignments and payments by the profile time zone.
A course price on an internal job belongs to its earliest active assignment.
Counts distinguish course runs from individual assignments. The full scenario
weights open positions and submitted requests separately before combining
their rounded amounts. Confirmed and browser projections skip those reads.
Each input set is bounded at 50,000 rows. Requests over the limit fail without
returning partial totals. Confirm the direct path with the earnings HTTP
fixture on a disposable database before enabling routing.

### Internal staff finance

After dashboard-reader.sql and forecast-reader.sql, the schema owner must
apply [staff-reader.sql](staff-reader.sql) before enabling the three
`staff_lecturer_finance_*` routes. The reader requires the internal edition,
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

Run `node scripts/staff-lecturer-finance-db-tests.mjs` with the same disposable
database and HTTP probe environment used for earnings. It checks both roles,
revoked access, monthly totals, amendments, cash, repayments and pagination.

### Commission report prerequisite

Have the schema owner install [`commission-reader.sql`](commission-reader.sql)
once before routing these two gross reports. Keep the private schema outside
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

Before routing either earnings endpoint, have the schema owner install
[`earnings-reader.sql`](earnings-reader.sql) once. Keep the private schema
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

Before routing `invoice_payments`, have the schema owner provision
[`payment-recorders.sql`](payment-recorders.sql) once on the same database.
It adds a private read-only projection of payment IDs and recorder names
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

Use the locked `finance-db` binary for the direct path. Install the three
projections described above and run `psql -X -v ON_ERROR_STOP=1 -v finance_reader=LOGIN -f dashboard-reader.sql`
as the schema owner against that same database. Replace LOGIN with the
dedicated connection login. Reapply the script before upgrading an existing
SQLx dashboard. It replaces the projections in one transaction and adds
`private.dashboard_memberships`. The reader checks the session login for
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
Check all fourteen routes with approved test accounts before switching traffic.

Only after these checks, set `PORTAL_RUST_FINANCE=1` in the web Compose
environment and recreate the web service. Caddy sends the fourteen exact POST
paths in its finance matcher to the socket after the maintenance check.
Other requests including authentication and writes retain the gateway.
The match has no automatic SQL fallback. An unavailable reader returns an
error. To reverse routing, set the flag to 0 and recreate web before stopping
the socket or reader. The default is 0. No automatic release installs the
host units or changes these flags.

Run `node scripts/testing/finance-ingress-check.mjs /path/to/caddy` to test
both modes on loopback. The SQLx earnings fixture compares the three role
responses after dropping both dashboard RPCs and the public commission
settings RPC in the disposable database. It also checks dual-role accounts
before and after membership removal.
