# Native push delivery (dormant)

The Rust `luminovia-push` binary supports `--run` for one bounded delivery
batch and `--check` for local configuration validation. This document describes
the optional service only; it does not install or activate it. Require the
root-managed `/etc/luminovia/push/delivery.approved` marker before scheduling delivery. The check mode never contacts the network. The systemd units are intentionally dormant until separately
reviewed and enabled.

Install the verified binary at
`/opt/luminovia-portal/finance/luminovia-push`, root-owned and not writable by
the service. Run it as `luminovia-push` with primary group
`luminovia-mail`. The mail worker service must provide its socket first; order
the push unit after and require the mail worker service so it cannot start
without the worker. Use a oneshot service and timer for bounded, non-overlapping
batches.

## Managed delivery cutover

For managed updates use the storage-only profile and install the reviewed
`luminovia-push.service`, `luminovia-push.timer` and
`luminovia-push.service.d/managed-runtime.conf` under `/etc/systemd/system`.
Reload systemd before the handover. The updater compares installed files to
the new release, requires the old timer and service to be disabled and inactive,
and resumes the approved timer only after the backend is ready.

Set `PORTAL_RUST_PUSH_DELIVERY=1` in protected `selfhost.env` and in
the legacy push worker environment. The JavaScript CLI poller then returns
without consuming queue entries; its imported helpers remain available to
other workers. Drain in-flight deliveries and stop the legacy scheduler before
activating the Rust consumer. Do not run both queue consumers concurrently.

The Rust binary remains dormant until its verified service, credentials,
approval marker, mail worker dependency, and timer are provisioned through the
approved host procedure. The flag alone does not install or start anything.

## Configuration and credentials

Create `/etc/luminovia/push/delivery.env` root-owned, mode `0600`, containing
only reviewed non-secret values:

```dotenv
PORTAL_PUSH_ENABLED=true
LUMINOVIA_MAIL_WORKER_UID=REVIEWED_MAIL_WORKER_UID
PORTAL_PUSH_VAPID_PUBLIC_KEY=REVIEWED_VAPID_PUBLIC_KEY
PORTAL_PUSH_VAPID_SUBJECT=mailto:push-operator@example.org
```

Set the UID to the actual mail worker process UID. Keep private key paths in
the service configuration, not the environment file:

```dotenv
LUMINOVIA_MAIL_WORKER_KEY_FILE=/etc/luminovia/push/mail-worker.key
LUMINOVIA_PUSH_VAPID_PRIVATE_KEY_FILE=/etc/luminovia/push/vapid-private
```

Provision both credential files for the `luminovia-push` service identity with
strict owner-only access. The mail worker key must match the configured mail
worker key; the VAPID private key must correspond to the reviewed public key.
Validate with `luminovia-push --check` under the service identity before any
approval marker or timer is installed. This change performs no activation.

## Standalone worker selection

Managed units can leave rollout flags unset. Standalone environments that set `PORTAL_RUST_STORAGE_ONLY=1` must also set `PORTAL_RUST_MAIL_WORKER=1`. Explicitly disabling the worker prevents delivery. Use the canonical decimal non-root peer UID in `LUMINOVIA_MAIL_WORKER_UID`.
