# Direct login on KVM 1

The entry worker accepts POST and OPTIONS at `/backend/functions/v1/human-login`
through Caddy. It reserves the normalized identifier's attempt budget, exchanges
the password with Supabase Auth and checks the active profile before returning
tokens. The database receives no password. Never log request bodies, tokens or
upstream errors. Invalid credentials and inactive profiles share a response.

## Activation on the existing storage-only installation

1. Deploy the compatible updater, Rust worker, Caddy and Edge runtime with
   the login switch absent. Keep `PORTAL_RUST_STORAGE_ONLY=1`. Pause traffic
   and updates for the handover.
2. Install both supplied `luminovia-login-proxy` units and the supplied
   `luminovia-worker@entry.service.d/login.conf` under `/etc/systemd/system`,
   preserving the directory layout, root ownership and mode 0644. Reload
   systemd. The administrator records approval in a root-owned regular file
   `/etc/luminovia/human-login/ingress.approved` with no group or world write access.
3. In `/etc/luminovia/workers/entry.env` set `LUMINOVIA_LOGIN_HTTP=1`,
   `LUMINOVIA_LOGIN_ORIGIN` to the canonical HTTPS `PORTAL_APP_ORIGIN` and
   `LUMINOVIA_LOGIN_PUBLISHABLE_KEY` to the Supabase publishable key.
   The worker connects to this site's TLS endpoint on 127.0.0.1 port 443.
   Caddy must serve a trusted certificate for that hostname and route
   `/backend/auth/v1/token` to Supabase Auth.
4. Restart `luminovia-worker@entry.service` and enable and start
   `luminovia-login-proxy.socket`. Confirm that the root-only proxy socket
   `.human-login.sock` in the site directory forwards to
   `/run/luminovia-edge/entry/http.sock`. Keep `entry.sock` private for IPC.
5. Set `PORTAL_RUST_LOGIN_INGRESS=1` in both `web.env` and `selfhost.env`.
   Recreate the web and functions containers together. Confirm allowed origins,
   login, inactive profiles and throttling before resuming traffic.

With direct ingress active the updater omits the Edge login modules and retires
only unchanged previously managed copies. A missing listener fails closed.
