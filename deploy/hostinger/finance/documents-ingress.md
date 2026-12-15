# Native course documents

The existing course-documents endpoint can run on the files worker when the
storage-only profile is active. User RPCs and private object reads go through
the portal HTTPS origin pinned to local port 443. Authorization uses the
caller's session. The service credential is limited in code to private object operations
against portal-clean and, for uploads, portal-quarantine. The worker checks the size, digest and current grant before
returning content. PDF generation uses the same bounded rendering pool as IPC.

1. Provision /etc/luminovia/documents as root with mode 0700. Install the
   selfhost SERVICE_ROLE_KEY as storage.key (root, 0600), outside the release.
   Rotate the file alongside the Supabase key. Keep it out of worker.env.
2. Install luminovia-documents-proxy.socket, luminovia-documents-proxy.service
   and luminovia-worker@files.service.d/documents.conf under /etc/systemd/system
   with root ownership and mode 0644. Set LUMINOVIA_DOCUMENTS_HTTP=1 and
   LUMINOVIA_DOCUMENTS_ORIGIN to PORTAL_APP_ORIGIN in
   /etc/luminovia/workers/files.env. Reload systemd and restart the files worker.
3. After provisioning, create /etc/luminovia/documents/ingress.approved as a
   root-owned file without group or world write access. Enable and start
   luminovia-documents-proxy.socket. It forwards .documents.sock to
   /run/luminovia-edge/files/http.sock. Keep files.sock for private IPC.
4. Set PORTAL_RUST_DOCUMENTS_INGRESS=1 in both web and selfhost environments
   and recreate the two containers together. The updater skips the replaced
   TypeScript entry points for this configuration and only retires files
   matching the previously recorded release hashes. Other installations
   still require the Edge handler.

## File downloads

With both storage-only and documents ingress enabled, JSON POST requests to
`/backend/functions/v1/files` also use this socket. The worker validates the
query and action together, resolves the actor from the bearer session, and
rechecks the grant before releasing bytes. Object paths come from authorized
metadata. Availability checks use object metadata without fetching file content.

## Multipart uploads

Keep the documents configuration above. To enable native uploads, provision
ClamAV on 127.0.0.1 port 3310 for the files worker. Restrict the port to the
local host. Configure fresh signatures and stream, file and scan size limits
for the maximum accepted size of 100 MiB. Set
`LUMINOVIA_UPLOAD_CLAMAV_ADDR=127.0.0.1:3310` in the files worker environment
and restart it. Create the approval file
`/etc/luminovia/documents/uploads.approved` with the same ownership and mode as
the documents approval. Set `PORTAL_RUST_UPLOADS_INGRESS=1` in both web and
selfhost settings, retaining storage-only mode, documents ingress and the files
worker. Recreate both containers together.

One upload per worker is admitted at a time. Retry HTTP 429 with the same
client ID and bytes. A scan failure leaves the object in quarantine. A write
with no definitive response retains the deletion barrier until reconciled.
Without branding ingress, the logo and PWA icon publishers and CORS preflight need the
files Edge handler. See [academy branding](branding-ingress.md) for the final handover.
