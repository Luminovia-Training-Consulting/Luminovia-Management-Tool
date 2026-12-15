# Direct lecturer invitations on KVM 1

The dedicated `invite-http` worker accepts invitations through the
socket-activated Caddy route at `/backend/functions/v1/invite-lecturer`.
It uses the caller's authenticated bearer token for authorization RPCs, the
service-role credential only for Auth invitation delivery, and the identity
worker for completion. Never forward the service credential to the browser.

## Provisioning and rollout

1. Install the `luminovia-invite-http.service`, proxy service and socket under
   `/etc/systemd/system` with root ownership and mode 0644. Provision the
   `luminovia-invite-http` account/group and root-owned 0750 directory
   `/etc/luminovia/invite-http`.
2. Install the Supabase service-role key as
   `/etc/luminovia/invite-http/service-role.key`, root-owned mode 0600. The
   unit supplies it through systemd `LoadCredential` at
   `LUMINOVIA_INVITE_SERVICE_ROLE_KEY_FILE`; do not put the key in an
   environment file or container.
3. Keep the existing identity IPC key at `/etc/luminovia/workers/identity.key`.
   The unit loads it as `LUMINOVIA_INVITE_IDENTITY_KEY_FILE` and joins the
   `luminovia-identity` group to call the identity worker for completion.
4. Configure `/etc/luminovia/workers/invite-http.env` with
   `LUMINOVIA_INVITE_ORIGIN` equal to the canonical HTTPS site origin and
   `PORTAL_INVITES_ENABLED=true` matching the installation.
   Keep bearer tokens and invitation payloads out of logs.
5. Create `/etc/luminovia/invite-http/ingress.approved` as a root-owned regular
   file with no group or world write access after the units and worker
   configuration are installed. Enable and start `luminovia-invite-http.service`
   and `luminovia-invite-proxy.socket`.
6. Confirm `/opt/luminovia-portal/www/.invite-lecturer.sock` on the host
   (mounted as `/srv/.invite-lecturer.sock` by Caddy) forwards only to
   `/run/luminovia-invite-http/http.sock`; keep the worker's other private IPC
   sockets separate. Configure Caddy for the exact invitation route.
7. Set `PORTAL_RUST_INVITE_INGRESS=1` in both `web.env` and `selfhost.env`, then
   recreate the web and functions containers together. Confirm the direct
   route is active and that the Edge handler is disabled before reopening traffic.

The worker's direct route does not bypass caller authorization, installation
scope, invitation reservation, or identity completion checks. Remove the
approval marker and stop the socket before rotating the credential or
reverting the route.

## Account and Academy invitations

The existing invite HTTP service can also take over the following POST
requests and their preflights under /backend/functions/v1/accounts/v1.

- invitations and invitations/{id}/retry
- company-participant-invitations
- academy/users, academy/company-invitations and academy/invitations/{id}/retry

Keep the lecturer ingress and storage-only profile active. Configure
LUMINOVIA_INVITE_ACCOUNTS_HTTP=1 and set LUMINOVIA_INVITE_PUBLISHABLE_KEY
to the installation's SUPABASE_PUBLISHABLE_KEY in the root-only invite-http.env
file. Keep the existing identity IPC credential and Auth service credential.
Restart the worker and confirm its fixed local TLS connection can reach
Supabase Auth and the portal RPC routes. Browser requests must originate from
the configured portal. API clients may omit Origin and still need a user token.

After provisioning, install /etc/luminovia/invite-http/accounts.approved
as a root-owned regular file without group or world write access. Set
PORTAL_RUST_ACCOUNT_INVITES_INGRESS=1 in web.env and selfhost.env and recreate
both services together. The Edge runtime refuses these routes while the flag
is set. Other accounts endpoints still require the accounts function.

The caller's session authorizes the reservation. Retry uses the stored role
and organisation. A company request returns a generic acknowledgement to
avoid disclosing account existence. Academy password creation keeps the
password in the Auth adapter. Only a confirmed cleanup decision can remove a
newly provisioned identity. Mail failure after successful creation leaves the
account intact.

## Direct password-based account creation

POST /backend/functions/v1/accounts/v1/users uses the same service when the
account invitation profile and the entry worker are enabled. GET remains
with the account read handler. Install luminovia-invite-http.service.d/creation.conf
under /etc/systemd/system as root (0644). The drop-in grants access to the
entry socket and loads the entry credential to record delivery outcomes.
Set LUMINOVIA_INVITE_CREATE_HTTP=1 in invite-http.env. Reload systemd and
restart the invitation service. Place a root-owned creation.approved marker
without group or world write access in /etc/luminovia/invite-http. Set
PORTAL_RUST_ACCOUNT_CREATE_INGRESS=1 in web.env and selfhost.env together.

The pinned GoTrue version accepts an explicit UUID in its admin create
request. The service derives it from the server-issued reservation. Only the
Auth adapter receives the temporary password. If the reply is lost, the
service checks that exact UUID, email and protected app metadata. A repeat
with the same request key can resume a matching pending creation without
another Auth POST. Unverifiable cases stay pending for operator review.
Never remove a user based on an email match or a timeout. An access-mail
failure after account creation leaves the account in place.
