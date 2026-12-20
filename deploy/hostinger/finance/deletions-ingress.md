# Direct deletion ingress

The dedicated `deletions-http` worker exposes the storage-only removal
flow through Caddy's private `.deletions.sock`. It uses a separate worker
credential and can reach only the removal worker's private IPC group/socket.
The HTTP adapter needs only Unix sockets. The removal coordinator verifies
the caller with Supabase Auth and uses the same authenticated Rust reader
as the portal for account access, deletion permissions, resources and
operation history. The account check returns only an authentication flag.
Upgrade the coordinator and HTTP adapter together before restricting the
unit to AF_UNIX. The configured origin remains necessary for browser CORS.

## Provisioning and rollout

1. Install `luminovia-deletions-http.service`, `luminovia-deletions-proxy.service`,
   and `luminovia-deletions-proxy.socket` under `/etc/systemd/system`, owned by
   root with mode 0644. Provision the `luminovia-deletions-http` user and group;
   add it only to `luminovia-removal` for the removal IPC socket.
2. Configure `/etc/luminovia/workers/deletions-http.env` with
   `LUMINOVIA_DELETIONS_ORIGIN=https://<canonical-site-domain>` and the approved
   scope below.
   Install the dedicated IPC key as `/etc/luminovia/workers/removal.key`,
   root-owned mode 0600. The service passes it using
   `LUMINOVIA_DELETIONS_KEY_FILE` through systemd `LoadCredential`.
3. Create `/etc/luminovia/deletions-http/ingress.approved` as a root-owned
   regular file without group or world write access after the units, worker
   environment, and credentials are installed. Enable and start
   `luminovia-deletions-http.service` and `luminovia-deletions-proxy.socket`.
4. Confirm `/opt/luminovia-portal/www/.deletions.sock` is mounted into Caddy
   and forwards only to `/run/luminovia-deletions-http/http.sock`. Configure
   Caddy for the exact deletion ingress route.
5. Enable the storage-only removal worker for the approved scope, then set
   `PORTAL_RUST_DELETIONS_INGRESS=1` in both `web.env` and `selfhost.env` and
   recreate the web gateway. Recreate the functions container too if installed.
   Confirm the Edge route is disabled while direct ingress is active.

## Template-only scope on native Compose (schema 5)

Set LUMINOVIA_REMOVAL_SCOPE=course_template in both
/etc/luminovia/workers/deletions-http.env and /etc/luminovia/workers/removal.env.
Use PORTAL_RUST_REMOVAL_WORKER=1 and PORTAL_RUST_REMOVAL_ACCOUNT=0 in the
self-host configuration. Keep LUMINOVIA_REMOVAL_ACCOUNT_ENABLED=0 on the
coordinator. Omit the account bridge, its credentials and the Storage token.
Follow [the database and Storage checks](native-removal-storage.md) before
enabling ingress. Review outstanding operations before changing scope.

Restart the HTTP adapter and private coordinator together. A scope mismatch
rejects the request, including confirmation or retry by opaque ID. Verify
that a permitted operator sees only course templates and that a request
for an account preview is denied. Leaving the scope unset on both services
selects the original account-capable protocol, which requires separate
account-removal approval and provisioning.

The endpoint must retain the removal worker's caller authentication, review,
approval, and cleanup safeguards. The HTTP worker's supplementary group grants
access only to removal IPC; it must not join identity, finance, or other worker
groups. Remove the approval marker and stop the socket before reverting the
route or rotating its credential.
