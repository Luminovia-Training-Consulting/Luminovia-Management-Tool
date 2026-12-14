# Native webhook delivery relay (dormant)

`luminovia-webhook.service` is a prepared, opt-in systemd definition for the
native Rust delivery relay. It has no `[Install]` section and this change does
not register, enable, start, or route traffic to it. Starting it requires the
root-managed `/etc/luminovia/webhook/delivery.approved` gate and an explicit
`PORTAL_RUST_WEBHOOK_WORKER=1` in its environment file; the unit default is
`0`. The approval file is an operator procedure gate, not an application input.

## Runtime contract

Install the verified executable at
`/opt/luminovia-portal/finance/luminovia-webhook`. It accepts `--run` for one
pass or `--watch` for repeated delivery; the unit uses `--watch`, polling every
60 seconds by default. `PORTAL_WEBHOOK_POLL_SECONDS` may set an integer from 15
to 3600. The relay requires a nonempty destination map. Stop the old Node
relay before enabling the native dispatcher.

The relay runs as a dedicated non-root `luminovia-webhook-relay` account with
group `luminovia-webhook`. Provision the account and group explicitly. The
service needs outbound HTTPS, so its address-family restriction permits Unix
sockets and IPv4/IPv6. It connects to the webhook worker at
`/run/luminovia-webhook/webhook.sock`; the worker service must provide that
socket and be running. `After=` and `Requisite=` order the relay after the
worker and refuse relay startup when the worker is inactive. This unit does not
start or activate the worker.

The worker owns `/run/luminovia-webhook` for the lifetime of its socket.
The delivery relay never creates or removes this directory. The worker socket must be accessible to the relay account through its
provisioned group and socket permissions. Do not grant unrelated worker-family
memberships. Follow the established native finance deployment procedure: keep
the executable and parent directories root-owned and non-writable by the
service account; record and verify the source commit, binary digest, and linked
runtime before staging.

## Configuration and credential

For a later approved activation, create a root-owned, non-service-writable
`/etc/luminovia/webhook/delivery.env` with mode `0600`. The optional environment
file is absent by default. Set only reviewed non-secret values:

```dotenv
PORTAL_RUST_WEBHOOK_WORKER=1
LUMINOVIA_WEBHOOK_WORKER_UID=REVIEWED_WEBHOOK_WORKER_UID
PORTAL_WEBHOOK_DESTINATIONS={"TENANT_UUID/course-slug":"https://hooks.example/path"}
PORTAL_WEBHOOK_POLL_SECONDS=60
```

The worker UID must be the canonical nonzero decimal UID of the webhook worker.
Destinations are a JSON object mapping lowercase tenant UUID/course-slug
aliases to HTTPS URLs. URLs must use a DNS host, omit explicit ports, user
information, query strings, and fragments. The relay accepts at most 100
entries and 65,536 bytes of destination JSON. Keep the key-file path out of the
environment file: systemd sets it to
`/etc/luminovia/webhook/worker.key`.

Provision that key file for the relay process owner, as a regular single-link
file with mode `0600`, under directories owned by root or the service UID that
are not group/world writable or set-ID. It contains the webhook worker's
64-character hexadecimal IPC key and must match the key configured for the
webhook worker. Do not reuse website enquiry, finance, admin, database, session,
or user login credentials. The key is read from the protected file; do not put
its value in an environment variable or command line.

The relay uses the native worker IPC protocol to claim and prepare bounded
webhook deliveries, then sends HTTPS requests only to the configured
allowlisted destinations. Its network sender requires TLS and the resolver
rejects IP literals and unsafe URL forms. The relay handles termination by
stopping dispatch rounds and exits after the current bounded work completes.

## Remaining integration work

The package builder/updater does not yet install this executable, unit,
account, groups, approval file, or configuration. Worker socket permissions,
exact production destinations, and end-to-end readiness must be reviewed as
separate integration work. The presence of these dormant files does not
indicate that delivery is enabled or ready.
