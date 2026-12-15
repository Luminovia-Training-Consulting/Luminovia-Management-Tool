# Optional course start alerts

The original migration registered `portal-course-start-alerts` directly
with pg_cron. This independent timer covers that job. It checks every ten
minutes in UTC, creates at most 50 missing policies and checks at most 50
policies in one transaction. Each course, deadline and stage can produce
only one alert. The existing inbox and delivery triggers remain in place.
The worker uses the same Rust readiness checks as the staff overview.

## Upgrading an existing timer

Drain the old alert worker before refreshing the reader projections. Use
the schema owner that provisioned the alert views. The reader refresh
checks the existing target view and dedicated login before installing
`portal_alerts.training_exam_settings` and `portal_alerts.training_paper_versions`.
The worker selects the current exam PDF in Rust. Refreshing leaves the
timer state and cursor unchanged. Do not repeat initial provisioning on an
existing installation.

## Operator handover

1. Rehearse on an isolated restore under the host maintenance lock. Record
   the existing job definition, owner, enabled state and database privately.
   If no job exists, treat activation as new scheduling work requiring approval.
2. Use a separate Linux account and group `luminovia-alerts` and an independent
   PostgreSQL login `luminovia_alerts` with LOGIN, NOINHERIT, CONNECT and no
   memberships, administrative attributes, schema creation or direct table
   rights. Review the SQL printed by `luminovia-maintenance --emit-alerts-views`
   before a database operator installs it once. It creates an inactive
   `portal_alerts.schedule` row. Do not grant the login access to the private
   RPC or to pg_cron. Keep the new schema outside PostgREST.
3. Stage the two systemd units disabled. Store the dedicated password in
   `/etc/luminovia/alerts/database.password` and the root-only settings in
   `/etc/luminovia/alerts/scheduled.env`. Set `LUMINOVIA_INSTALLATION_ID`,
   `LUMINOVIA_INVOICE_DB_SOCKET` and `LUMINOVIA_INVOICE_DB_DATABASE` for the
   reviewed installation. Keep `LUMINOVIA_ALERTS=0` and the approval file
   absent until handover. Apply the reviewed managed-runtime and database
   socket drop-ins to this service when using those deployment options.
4. Under the same lock, stop the old schedule and drain running copies.
   Confirm that `portal_alerts.legacy` is empty. Only after approval may
   the operator enable the singleton row, set `LUMINOVIA_ALERTS=starts-v1`,
   stage the root-owned `starts-v1.approved` marker beside the environment
   file and start the timer. Verify the slot advances and no notices repeat.
   For managed updates record `PORTAL_RUST_ALERTS=1` in the private
   `selfhost.env` with the native runtime enabled. This registers the timer
   and its dedicated login for update fencing and socket checks.

A concurrent legacy schedule, incorrect installation, invalid login or
failed checklist aborts the transaction. The timer never edits cron jobs.
For rollback stop the timer and service, drain transactions, remove approval,
disable the schedule row and clear the updater flag before restoring the
previous cron state. Keep existing alerts for duplicate prevention.
