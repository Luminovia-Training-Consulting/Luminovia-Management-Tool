# Native website enquiry ingress (dormant)

This systemd unit is a prepared, opt-in runtime definition for the merged Rust
`luminovia-website-enquiry` executable. It has no `[Install]` section, is not
enabled by this change, and has no production effect while inactive. Starting
it still requires both the root-owned
`/etc/luminovia/website-enquiry/ingress.approved` approval gate to exist and
the executable's `LUMINOVIA_WEBSITE_ENQUIRY_ENABLED=1` setting. The unit
defaults that setting to `0`; the approval file is an operator procedure gate,
not an application read by the process.

## Runtime contract

Install the exact binary built and verified from the intended merged commit at
`/opt/luminovia-portal/finance/luminovia-website-enquiry`. Follow the existing
native finance deployment convention: keep the executable and all parent
directories root-owned and non-writable by the service account, record the
commit, SHA-256 digest and linked runtime, verify the digest on the host, then
stage the binary and unit. This document does not authorize service
registration, activation, gateway routing changes or production deployment.

The service runs as dedicated non-root `luminovia-website-enquiry` with primary
group `luminovia-website-gateway`. Provision the account and group explicitly.
That group is intended for narrow traversal through the gateway runtime area.
The worker template runs the entry family as `luminovia-entry`, creates
`/run/luminovia-edge/entry` with mode `0750`, and the executable binds
`entry.sock` with mode `0660`; the supplementary `luminovia-entry` group grants
the required path traversal and socket connect access. No other worker-family
group is granted. `After=` plus `Requisite=` orders this unit after an already
active `luminovia-worker@entry.service` and refuses start if it is absent; it
leaves startup of the entry worker to its own service. The ingress has a
separate service identity. It uses the entry-family IPC key to authenticate to
the worker socket.

The executable binds its private HTTP socket at
`/run/luminovia-website-enquiry/http.sock` and connects to the entry worker at
`/run/luminovia-edge/entry/entry.sock`. systemd creates the runtime directory
with mode `0750` and removes it on stop; the executable accepts that mode.
Ingress serves only while explicitly enabled, and its shutdown drains admitted
connections with a bounded 30-second connection lifetime. `TimeoutStopSec=45`
allows that drain to complete.

## Private configuration and credentials

If used in a later approved activation, create a root-owned, non-service-
writable `/etc/luminovia/website-enquiry/ingress.env` with mode `0600`,
containing only these non-secret settings (the optional EnvironmentFile is
absent by default):

```dotenv
LUMINOVIA_WEBSITE_ENQUIRY_ENABLED=1
LUMINOVIA_WEBSITE_ENQUIRY_ORIGIN=https://luminovia.org
LUMINOVIA_WEBSITE_ENQUIRY_PRIVACY_VERSION=REVIEWED_NOTICE_VERSION
LUMINOVIA_WEBSITE_ENQUIRY_WORKER_UID=REVIEWED_ENTRY_WORKER_UID
```

Select the exact browser origin, privacy notice version and numeric worker UID
from reviewed production configuration. The app requires a canonical
serialized HTTPS origin (or loopback HTTP for local use), a valid privacy
version, and a nonzero canonical decimal worker UID. The unit sets the two
credential path variables to the fixed service-owned file locations. Because
systemd applies `EnvironmentFile` values after `Environment` values, keep those
two path names out of the environment file; include only the four documented
non-secret settings above.

Provision two distinct credential files owned by UID
`luminovia-website-enquiry`, each regular, single-link, mode `0600`, and under
directories owned by root or the service UID that are not group/world writable
or set-ID. The first is a newly generated website-only integration token,
distinct from every other website or CMS token. The second is the literal
64-character hexadecimal IPC key configured for the `entry` family; it must
match that worker's configured key. Do not copy or reuse finance, admin,
database, session, or entry-account login secrets. Do not assume systemd
`LoadCredential` is supported: the executable validates the protected files
and their ancestor directories itself. Keep credential values in their dedicated files and use the four non-secret settings above in the environment file.

The process receives no network address families beyond Unix sockets, no
privileges or ambient capabilities, a private temporary directory and devices,
protected system and home paths, bounded memory and tasks, and disabled core
dumps. Entry-family authorization and replay handling remain in the entry
worker; the ingress forwards one bounded website enquiry over its private
socket.

## Storage-only Caddy gateway cutover

`PORTAL_RUST_WEBSITE_INGRESS` is an opt-in storage-only Caddy route and
defaults to `0` when unset. Keep it `0` in both the Caddy `web.env` and
`selfhost.env` unless an operator has separately approved and activated the
complete service and proxy chain described here. Set it consistently to `1`
in both files only for the storage-only profile after review. Do not enable it
in a normal Edge-backed profile or treat this flag as approval to install or
start any service.

Before enabling the route, require each of these conditions:

1. The reviewed binary is installed and the approved
   `/etc/luminovia/website-enquiry/ingress.approved` gate is explicitly
   provisioned. `luminovia-website-enquiry.service` is active and healthy with
   the dedicated `luminovia-website-enquiry.service.d/managed-runtime.conf` systemd drop-in. Verify its effective
   executable, identity, sandbox and environment using `systemctl cat` and
   `systemctl show`.
2. The operator-provisioned `luminovia-website-proxy.socket` is active. It
   exposes only the intended website endpoint at
   `/opt/luminovia-portal/www/.website-enquiry.sock`; its
   `luminovia-website-proxy.service` forwards to
   `/run/luminovia-website-enquiry/http.sock`. Verify ownership, modes, path
   traversal, ordering and both socket endpoints before routing traffic. The
   proxy must not forward to the old Edge sender.
3. Set `PORTAL_RUST_WEBSITE_INGRESS=1` in both protected `web.env` and
   `selfhost.env`, and keep the values in sync. Validate and reload Caddy only
   after the socket and service are ready. Keep the setting absent or `0` in
   every other profile.
4. Disable the old Edge website enquiry sender for the same public route by
   clearing `PORTAL_WEBSITE_INTEGRATION_TOKEN` and setting `PORTAL_WEBSITE_ENQUIRIES_ENABLED=false` in its Edge runtime
   configuration. Confirm it no longer accepts new submissions before
   directing website traffic through the native gateway; do not run both
   senders for the same route during cutover.

Rollback by removing the website route or setting
`PORTAL_RUST_WEBSITE_INGRESS=0` in both files and reloading Caddy. Re-enable the
old Edge sender only after the native route has been withdrawn. The Caddy flag
does not authorize service registration, approval-gate creation or activation.

## Managed updates

The dedicated bind mount uses the binary in the release's `deploy/hostinger/finance`
directory. The generic Rust runtime mount points at a different directory.
Provision the units and drop-in separately before enabling managed updates.
The updater does not create accounts, settings, approval files or credentials.
