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
