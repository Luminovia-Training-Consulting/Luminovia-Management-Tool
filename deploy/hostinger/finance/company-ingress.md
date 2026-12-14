# Direct company API ingress

With this profile Caddy sends requests to a dedicated HTTP socket in the Rust
integration worker. Routes below are relative to `/backend/functions/v1`.

| Method | Path | Purpose |
| --- | --- | --- |
| GET | `/company-integration` | List courses |
| GET | `/company-integration/participation` | Read a course participation report |
| POST | `/company-integration/enrolments` | Enrol a participant |

Requests still require a scoped company key. Browser origins are rejected.
Do not log bearer headers or retry enrolments automatically. The direct
listener and the mixed Edge adapter share the same validation, metering
and authorization code.

## Enable on an existing storage-only host

1. Deploy the compatible worker, updater, Caddyfile and Edge runtime with
   the new switch absent first. Keep `PORTAL_RUST_STORAGE_ONLY=1`. Schedule
   the handover while traffic and updates are paused.
2. Install the two supplied `luminovia-integration-proxy` units verbatim in
   `/etc/systemd/system`, owned by root, mode 0644. Reload systemd. The
   administrator provisions the root-owned, non-writable approval marker
   `/etc/luminovia/integration/ingress.approved` after reviewing both units.
3. Set `LUMINOVIA_INTEGRATION_HTTP=1` only in
   `/etc/luminovia/workers/integration.env`. Restart
   `luminovia-worker@integration.service` and enable and start
   `luminovia-integration-proxy.socket`. Its service starts on demand.
   The worker HTTP socket is `/run/luminovia-edge/integration/http.sock`
   (0660). Never point the proxy at the private IPC channel `integration.sock`.
4. Set `PORTAL_RUST_INTEGRATION_INGRESS=1` in both `web.env` and
   `selfhost.env`. Recreate the web and functions containers together.
   Caddy connects via the root-only proxy socket
   `/opt/luminovia-portal/www/.company-integration.sock` (0600).
   Confirm the worker, socket, and both effective switches before resuming
   traffic. A missing listener must fail closed.

The updater checks installed unit hashes, socket ownership, worker settings
and both container profiles. It omits the Edge entry point on this profile
and removes previously managed copies only when their recorded hashes match.
Mixed installations continue to use the packaged Edge adapter.
