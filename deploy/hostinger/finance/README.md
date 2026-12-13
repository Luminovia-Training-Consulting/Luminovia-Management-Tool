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
