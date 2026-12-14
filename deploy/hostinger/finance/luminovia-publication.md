# Scheduled publication

The optional timer starts one private batch each minute. It has separate
credentials and schedules from retention. Staging leaves both publication
jobs under pg_cron. Keep every existing job status, notification, deletion
and curriculum trigger installed.

## Prepare without activation

Stage the reviewed `finance-db` build of `luminovia-maintenance` in
`/opt/luminovia-portal/finance/` and both publication units. Keep the timer
disabled and stopped and leave the approval marker absent. Use the dedicated
Linux account and group `luminovia-publication`. A private, host-accessible
PostgreSQL socket is required. The base Compose file does not expose one.

Provision the independent `luminovia_publication` PostgreSQL login with
NOINHERIT, no memberships, no elevated attributes, no table ownership or
direct application grants. Review the one-time output of
`luminovia-maintenance --emit-publication-views` offline. The installer targets
the pg_cron database and requires its superuser, schema migrations and
GoTrue MFA tables. Keep installer credentials off the service account.
Verify both rows in `portal_publication.schedule` remain disabled.

Prepare `/etc/luminovia/publication/` as a root-owned directory with mode
0700. Store the dedicated password in `database.password` and only the
following configuration in `scheduled.env`. Both files should have mode
0600 and belong to root. Replace the installation and socket placeholders.

```dotenv
LUMINOVIA_PUBLICATION=0
LUMINOVIA_INSTALLATION_ID=REPLACE_INSTALLATION_UUID
LUMINOVIA_INVOICE_DB_SOCKET=/run/REPLACE_SOCKET_DIRECTORY
LUMINOVIA_INVOICE_DB_DATABASE=REPLACE_DATABASE
```

Rehearse with disposable data, including cancellation during locking,
expired licences, revoked permissions, AAL2 requirements, priority windows,
invoice pricing rules, duplicate notifications and rollback. Each transaction
uses a 50-second deadline. A per-batch limit of 20 applies separately to
curricula, job openings and selection windows. Inspect the journal for
unavailable batches and the audit log for blocked reviews.

## Transfer scheduling only after approval

Install the guarded supervisor first. Stop any previous bootstrap capable of
recreating the two cron schedules. Record all owners and commands for
`portal-course-curriculum-publication` and `portal-job-publication` and
aliases running the same commands. In one administrator transaction take
`pg_advisory_xact_lock(hashtextextended('luminovia:publication-cutover',0))`,
unschedule only those reviewed IDs and verify `portal_publication.legacy`
is empty. Enable both schedule rows together under that lock. Roll back any
partial transition. Leave pg_cron installed and preserve all other jobs.

Wait for all in-flight old jobs to finish. Confirm the supervisor leaves
the new schedules alone. Only then authorize `LUMINOVIA_PUBLICATION=scheduled-v1`
in the service environment, a root-owned `scheduled-v1.approved` file in
that directory and activation of the timer. Verify both minute cursors,
blocked reviews, audit events and notification counts. The worker refuses
an active matching legacy schedule or a partially enabled pair.

To revert, stop and disable the timer, remove the approval marker and
restore the environment switch to 0. Drain service transactions first.
Under the same advisory lock disable both publication rows and restore each
original pg_cron schedule once. Check its owner, socket and database.
