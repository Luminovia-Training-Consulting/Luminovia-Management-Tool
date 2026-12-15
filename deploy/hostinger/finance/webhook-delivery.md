# Native webhook delivery relay (dormant)

`luminovia-webhook.service` is a prepared, opt-in systemd definition for the
native Rust delivery relay. It has no `[Install]` section and this change does
not register, enable, start, or route traffic to it. Starting it requires the
root-managed `/etc/luminovia/webhook/delivery.approved` gate and an explicit
`PORTAL_RUST_WEBHOOK_WORKER=1` in its environment file; the unit default is
`0`. The approval file is an operator procedure gate, not an application input.

## Preflight

With the service configuration loaded, `luminovia-webhook --check` validates the worker settings, key file and destination map offline. It cannot establish that the queue is reachable. Duplicate destination keys are invalid.

For a separate TLS probe supply only `PORTAL_WEBHOOK_DESTINATIONS` and invoke `luminovia-webhook --check-destination '<organisation-uuid>/course-sync'`. The argument selects an existing map entry. The probe checks the resolved addresses, pins the connection to a reviewed address and verifies the certificate against the original hostname. It sends no HTTP request and claims no queue entry. Only `tls_verified` succeeds. Check the alias and map for `unknown_destination` or `invalid_configuration`, DNS for `dns_unavailable`, the complete address set for `address_denied` and the receiver's TLS setup for `tls_failed`.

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
PORTAL_WEBHOOK_DESTINATIONS='{"TENANT_UUID/course-slug":"https://hooks.example/path"}'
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

## Managed delivery cutover

Managed delivery requires the storage-only profile. Install the exact reviewed
unit files under `/etc/systemd/system`, including the dedicated managed runtime
drop-in, and reload systemd. The updater verifies these files against the
candidate release and will reject unreviewed overrides. Apply
`PORTAL_RUST_WEBHOOK_DELIVERY=1` to the old worker's own environment as well
as the protected selfhost configuration. Stop the old scheduler and wait for
in-flight deliveries to finish before activating the new consumer.

The dormant unit alone does not install or activate managed delivery. Native
delivery is selected by `PORTAL_RUST_WEBHOOK_DELIVERY=1` in the protected
`selfhost.env`. Before setting it, provision and verify the dedicated service
account, binary, credentials, approval marker, worker socket access, active
worker service, and approved destination map. Install
`luminovia-webhook.service.d/managed-runtime.conf` from the reviewed finance
tree so the managed runtime receives the required protected configuration.
Provision and start the dedicated webhook service through the approved host
procedure; the presence of the source unit does not start it.

Drain queued webhook work before switching ownership. Disable and stop the
legacy webhook timer and service, and set the matching legacy-worker
environment flag to disable its webhook consumption. Confirm the legacy units
remain stopped and the legacy consumer is disabled before enabling the native
relay. Avoid simultaneous consumers while draining or switching. This
document does not claim live work or perform the cutover.
