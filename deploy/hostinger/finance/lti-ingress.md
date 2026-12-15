# Direct LTI token and AGS ingress

The launch worker handles only the LTI `/token`, `/memberships/*` and AGS
routes over its dedicated HTTP socket. Registration, discovery, deep-link and
other learning-lti routes continue through the existing Edge function. The
proxy socket `.learning-lti.sock` forwards to
`/run/luminovia-edge/launch/http.sock`; the worker's private IPC socket remains
separate.

## Rollout

1. Install `luminovia-lti-proxy.service` and `.socket` under
   `/etc/systemd/system`, with root ownership and mode 0644. Provision the
   `/etc/luminovia/lti` directory and worker environment.
2. Set `LUMINOVIA_LTI_HTTP=1` only in
   `/etc/luminovia/workers/launch.env`. Set `LUMINOVIA_LTI_SERVICE_URL` to the
   exact same URL as `LTI_PLATFORM_SERVICE_URL` in the functions environment:
   `https://<portal-domain>/backend/functions/v1/learning-lti`.
3. Create `/etc/luminovia/lti/ingress.approved` as a root-owned regular file
   with no group or world write access after the units and worker config are
   ready. Start the `luminovia-worker@launch.service` and
   `luminovia-lti-proxy.socket`.
4. Set `PORTAL_RUST_LTI_INGRESS=1` in web and selfhost environments and
   recreate web/functions together. Confirm the direct route uses
   `/opt/luminovia-portal/www/.learning-lti.sock` and that only token,
   memberships and AGS requests route to Rust. All other learning-lti paths
   must continue to the Edge function.

The switch remains off until the launch worker, exact service URL, proxy and
approval marker are in place. Remove the approval marker and stop the socket
before reverting the route.

## Full browser and service ingress

The partial rollout above keeps the signing key in the Edge runtime. For a
complete handover, use storage-only mode with the existing LTI ingress,
proxy and approval still enabled. Coordinate the worker and container change
in one maintenance window. Keep the public issuer, service URL and key ID
unchanged so registered tools continue to recognise the platform.

1. Make /etc/luminovia/lti root-only (0700). Install the existing private RSA
   JWK in /etc/luminovia/lti/signing.key as a root-owned regular file (0600).
   Preserve kid, n, e, d, p, q, dp, dq and qi. Do not copy key material into
   the web environment, logs or command arguments.
2. Install luminovia-worker@launch.service.d/lti.conf under /etc/systemd/system
   as root (0644). Reload systemd. In launch.env set LUMINOVIA_LTI_FULL_HTTP=1
   and LUMINOVIA_LTI_ISSUER to the existing LTI_PLATFORM_ISSUER. The issuer
   and service must share the HTTPS site origin. The worker needs loopback
   access to port 443 and a trusted certificate for that hostname.
3. Restart the launch worker. Set PORTAL_RUST_LTI_FULL_INGRESS=1 in both the
   web and selfhost environments, clear LTI_PLATFORM_RSA_PRIVATE_JWK in
   selfhost.env and recreate both containers. Keep LTI_PLATFORM_ISSUER and
   LTI_PLATFORM_SERVICE_URL configured. Only the launch worker receives the
   signing key through systemd credentials.
4. Confirm discovery, JWKS, registration, launch and deep-link returns use the
   worker socket. Place a root-owned full.approved file in /etc/luminovia/lti
   without group or world write access. The updater can now retire unchanged,
   managed Edge handlers. Partial installations continue to need those files.
