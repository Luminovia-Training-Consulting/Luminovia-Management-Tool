# Native academy branding ingress

Enable this only when uploads, documents ingress, and storage-only mode are
already enabled. Install the branding proxy socket and service plus the
platform worker drop-in under /etc/systemd/system, owned by root and mode 0644.

Create /etc/luminovia/documents/branding.approved as a root-owned file without
group or world write permission. Set LUMINOVIA_BRANDING_HTTP=1 and
LUMINOVIA_BRANDING_ORIGIN to the same site origin used by the platform worker
in /etc/luminovia/workers/platform.env.

Set PORTAL_RUST_BRANDING_INGRESS=1 in both web and selfhost environments,
then recreate both containers together. Reload systemd, restart the platform
worker, and enable luminovia-branding-proxy.socket. Caddy connects to
/opt/luminovia-portal/www/.branding.sock, which forwards to
/run/luminovia-edge/platform/http.sock. The proxy accepts Unix sockets only;
the platform worker drop-in permits outbound network connections to loopback
only. No Storage credential is configured for branding ingress.
