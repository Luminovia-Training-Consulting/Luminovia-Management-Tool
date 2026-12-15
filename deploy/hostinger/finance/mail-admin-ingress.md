# Rust mail administration on KVM 1

The Rust API handles GET, POST and OPTIONS at `/backend/functions/v1/mail-admin`.
A live Supabase session and the existing scoped configuration or queue command
authorize each request. Only the authenticated account's confirmed email may
receive a self-check. The caller cannot supply a recipient or relay address.

The SMTP and IMAP relay still performs the network exchange. In direct mode,
the API signs the exact request and checks the signed relay result. Each
connection check has a single-use ticket. The control key stays out of
requests, browser responses and the functions container.

## Handover

1. Install the compatible release with the new switch absent first. Use the
   existing storage-only profile and native mail worker. Pause traffic and
   updates during handover.
2. Provision the existing relay control token in
   `/etc/luminovia/mail-relay/control.token` as a root-owned regular file
   with mode 0600. Install the supplied `luminovia-finance.service.d/mail-admin.conf`
   under `/etc/systemd/system` with root ownership and mode 0644. Reload systemd.
3. In `/etc/luminovia/finance.env` set `LUMINOVIA_MAIL_ADMIN_INVITES` to the
   same literal `true` or `false` as `PORTAL_INVITES_ENABLED` and restart
   `luminovia-finance.service`. An absent setting leaves this route disabled.
4. Set `PORTAL_RUST_MAIL_ADMIN_INGRESS=1` in both web.env and selfhost.env.
   Apply the supplied native-mail-admin.yml after native-mail.yml. Recreate
   Auth, the relay sharing its network namespace, functions and web together.
   Only 127.0.0.1 port 18768 may publish the relay's port 8080.
5. Check the effective socket, container port bindings, status permissions
   and authorized SMTP and IMAP outcomes before reopening traffic. Never
   include tokens or provider responses in diagnostics.

The updater checks the overlay, systemd credential configuration and
loopback binding. It retires managed Edge copies only on the direct profile.
