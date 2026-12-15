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
