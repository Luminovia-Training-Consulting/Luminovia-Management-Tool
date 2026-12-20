# Storage access for the native removal worker

Provision this only with the separately approved native removal database fence
and an isolated removal database login. The fixture and ordinary reader
installer can run without this provisioning.

For a template-only rollout, set `LUMINOVIA_REMOVAL_SCOPE=course_template`
on both the private removal worker and the deletions HTTP adapter, and set
`LUMINOVIA_REMOVAL_ACCOUNT_ENABLED=0` on the worker. This
restricts discovery, previews, confirmation and resumed execution to template
targets. Check outstanding operations before switching scope. An unset scope
uses the full supported registry. Unknown scope values prevent startup.
The usual dependency, permission and database policy checks still apply.
Install the storage SQL below to verify the private buckets and the six
policies. For this restricted scope, omit the two lines referencing
`storage.jwt` from the worker's installed `isolation.conf`. Do not set a
Storage origin or token file. Do not mount an account bridge. The worker
rejects object operations and does not construct an HTTP storage client.
Confirm a fictional template on an isolated instance before opening
ingress. Verify that linked courses block removal and that attempting to
resume a different kind is denied.

The dedicated Storage role `luminovia_removal_storage` has no login, no bypass
of row policies and no membership in other roles. Only the configured
`supabase_storage_admin` connector may assume it. The role can inspect or remove
the exact object named by a current native permit, tied to the same operation
and an existing deletion fence. Applying the database deletion closes the
object-delete path. Other Storage policies continue to govern their existing
roles.

On the intended installation, review and apply the emitted SQL with the
database owner. Substitute the approved removal database login.

```sh
luminovia-reader --removal-storage luminovia_removal | psql -X -v ON_ERROR_STOP=1
```

The two portal buckets must remain private and unversioned. This adapter uses
the Storage service's authenticated object info and delete endpoints. The
deployed gateway must forward `X-Luminovia-Removal-Permit` and
`X-Luminovia-Removal-Operation` to Storage on those endpoints. The worker passes
a fresh permit for every object and keeps it through the corresponding absence
check. Keep authorization and permit headers out of request logs.

For a full removal deployment only, give the worker the locally signed JWT for `luminovia_removal_storage` using
its private token file. Use the existing publishable API key. Keep the token and
the database login on the native worker side of the Unix socket. Configure the
isolated HTTPS Storage gateway at `LUMINOVIA_REMOVAL_STORAGE_ORIGIN`, whose
`/storage/v1` path must serve the same installation. Keep
`PORTAL_RUST_REMOVAL_WORKER` off until the operator verifies the worker
preflight and Storage access with the installed policy.

Use the operation receipt to retry on a transient service failure. A failed
verification leaves the receipt pending. Storage providers distinguish an
absent key using a `404 NoSuchKey` response. Before committing database
removal, the worker also checks the authoritative Storage metadata on the
same database. Keep the provider's durable cleanup queue available so it can
finish physical cleanup if the backend fails after committing metadata removal.

### Approval sequence

Use separate dedicated logins for review and execution. Apply the reviewed
output of `luminovia-reader --deletion-all REVIEW` before
`luminovia-reader --removal-worker REVIEW EXECUTOR`. The latter extends
the exact baseline deletion fence for a single permit, authenticated actor
and operation and refuses an unknown definition. No executor has DELETE on
base tables. Review the generated primary-key views before applying them.
Install the dedicated Storage permissions above. With the preconfigured local
Postgres socket run `luminovia-reader --removal-pin EXECUTOR SOCKET DATABASE`
using the isolated identity. Review the actual policies, triggers and grants
before accepting the digest. Never update the digest automatically. The
worker checks the digest again when acquiring execution authority.
