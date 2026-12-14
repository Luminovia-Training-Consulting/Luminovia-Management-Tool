# Native protected mail notices (dormant)

These files define an opt-in systemd timer and service for the merged Rust
`luminovia-notices` binary. Neither unit has an `[Install]` section, and this
change does not register or activate them. A root-owned approval marker at
`/etc/luminovia/notices/mail.approved` is required before either unit can run.
The service also defaults mail delivery off; enablement requires an explicit
`PORTAL_NOTIFICATION_MAIL_ENABLED=true` in the optional environment file.

Install the verified binary at
`/opt/luminovia-portal/finance/luminovia-notices`, preserving the existing
native finance convention for root-owned, non-service-writable binaries and
parent directories. Record and verify the intended commit and SHA-256 before
staging. This document does not authorize deployment or activation.

## Identity, relay, and overlap

Run as dedicated non-root `luminovia-notices` with primary group
`luminovia-mail`. The worker authenticates to
`/run/luminovia-mail/mail.sock` using the mail worker key. The mail worker
service must create that socket and be running; `After=` and `Requisite=`
order the notices run after it and refuse a run if it is inactive. The timer
starts one bounded batch every five minutes. systemd does not start another
instance of the same oneshot service while one is already running, preventing
overlap between timer invocations.

The Rust connector fixes the relay endpoint: standard edition connects to
`127.0.0.1:2526`; academy edition connects to `mail-relay:2526`. This worker
must be coordinated with the existing legacy relay so both workers do not
claim and deliver the same notice queue concurrently. Keep the timer dormant
until the legacy notices relay is stopped or otherwise proven not to consume
the same queue. No relay host, port, or provider is configurable here.

The sandbox permits Unix sockets for queue RPC and IPv4/IPv6 TCP for SMTP
relay delivery. No capabilities are granted; the unit uses private devices
and temporary storage, protected system and home paths, bounded memory and
tasks, and disabled core dumps.

## Configuration and credentials

If separately approved for activation, create `/etc/luminovia/notices/notices.env`
root-owned, mode `0600`, containing only reviewed non-secret values:

```dotenv
PORTAL_NOTIFICATION_MAIL_ENABLED=true
PORTAL_NOTIFICATION_EDITION=internal
PORTAL_NOTIFICATION_APP_ORIGIN=https://cms.luminovia.org
LUMINOVIA_MAIL_WORKER_UID=REVIEWED_MAIL_WORKER_UID
PORTAL_NOTIFICATION_SMTP_USERNAME=reviewed-sender@example.org
PORTAL_NOTIFICATION_BATCH=10
PORTAL_NOTIFICATION_TIMEOUT_SECONDS=15
```

Choose `academy` only where the academy relay DNS name is reachable and the
academy notice queue is intended. Set the numeric worker UID to the actual
`luminovia-worker@mail` process UID. The SMTP username is also the sender
address. Keep the two credential path variables out of the environment file;
the unit fixes them to `/etc/luminovia/notices/mail-worker.key` and
`/etc/luminovia/notices/smtp-password`.

Provision both credential files owned by UID `luminovia-notices`, regular,
single-link, exactly mode `0600`, with parent directories owned by root or the
service UID and not group/world writable or set-ID. The worker key must match
the mail worker's configured key. The SMTP password must belong to the chosen
relay account. The application validates file ownership, permissions, size,
and contents itself. Do not put secret values in the environment file or
reuse website, database, finance, or account-login credentials.

Before enabling the timer, validate the deployed binary and credentials with
`luminovia-notices --check` under the service identity and reviewed environment;
that mode performs no network calls. Then confirm the legacy relay is stopped,
install the approval marker only under the separate operational approval, and
observe a single manual batch before scheduling. This change performs none of
those activation steps.
