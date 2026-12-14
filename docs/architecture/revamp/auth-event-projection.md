# Optional GoTrue activity projection

This is a separately commissioned maintenance process. Packaging the executable, installing views and enabling the Rust API leave the existing GoTrue trigger in service. No timer is enabled by the updater.

## Before commissioning

- Keep GoTrue audit logging enabled and retain every source entry until consumed. The feed must be append-only with unique, immutable UUIDs and accurate event timestamps. Never purge unprocessed entries. If immediate, synchronous journal visibility is required, keep the existing trigger.
- Provision a dedicated login `luminovia_auth_events` with database CONNECT, LOGIN, NOINHERIT, NOSUPERUSER, NOCREATEDB, NOCREATEROLE, NOREPLICATION and NOBYPASSRLS. Give it no memberships, schema creation rights, direct data access or API credentials. Restrict the Unix socket and password file to the timer identity.
- Deploy the matching native writer and clear command first. All journal clears must use the current Rust API. Stop old writers before switching. Confirm that the legacy public and private `clear_administration_activity` routines are retired or that the anonymous, authenticated and service API roles have no effective EXECUTE privilege, including grants inherited from PUBLIC. The installer checks this at handoff and the worker checks it on every tick. Neither tool changes those grants.
- Use the enrolled installation UUID and the actual command login. Check the pinned GoTrue trigger and activity definitions against the reviewed installation. Use this procedure only for the intended database, as its offline owner. Verify the maintenance timer and journal-clear interleavings in isolation before enabling production.

## Owner actions

Run `luminovia-maintenance --emit-auth-events-views` to print the single-use provisioning transaction. Inspect the output. When approved, apply it through psql with `-X -v ON_ERROR_STOP=1 -v installation=<uuid>`. Provisioning creates a disabled schedule, empty UUID receipts and scoped projections. The journal, existing GoTrue events and triggers are unchanged.

Schedule `luminovia-maintenance --auth-events-tick` externally using these settings. Keep the timer stopped until the handoff commits.

- `LUMINOVIA_AUTH_EVENTS=auth-audit-v1`
- `LUMINOVIA_INSTALLATION_ID` with the same installation UUID
- `LUMINOVIA_INVOICE_DB_SOCKET` and `LUMINOVIA_INVOICE_DB_DATABASE` for the existing local database
- `LUMINOVIA_AUTH_EVENTS_DB_PASSWORD_FILE` for the isolated login

Run `luminovia-maintenance --emit-auth-events-handoff` to print the separate cutover transaction. This step changes the active producer. Review it and use a low-traffic window. In addition to the provisioning parameters, psql requires `-v command_login=<writer>` and `-v confirm=handoff-auth-events-v1`. The handoff briefly blocks GoTrue audit writes, records every existing UUID without replaying the journal, disables only the verified application trigger `capture_auth_account_activity` and enables the schedule atomically. The write lock waits for earlier transactions. Later inserts have unseen UUIDs even when the clocks coincide. A lock or statement timeout aborts the transaction. Start the timer only after successful commit. Never reset receipts, blindly re-enable the trigger or reseed a live worker.

## Operations and limits

Run one tick per minute initially. Each transaction consumes up to 1,024 facts and reports only consumed and published counts. Repeated full batches indicate backlog. Increase tick frequency within the observed database budget. Alert on unsuccessful ticks or a sustained backlog. Only one tick can hold the source lock. Gaps in the schedule delay journal visibility. A failed transaction acknowledges nothing.

The restricted projection returns UUIDs, timestamps and allowlisted tags only. A canonical actor UUID can accompany account events. Mail events have anonymous actors. GoTrue payloads, addresses and IPs stay outside the worker. Rust maps the eight event types, drops unknown tags, bounds future or missing dates at processing time and skips events older than the 720-hour retention window. Keep the normal journal-pruning job active.

Journal clear takes its existing writer lock and acknowledges pending source IDs in the same transaction as deleting visible entries. It returns the number of journal rows removed. Audit history in GoTrue is unaffected. A subsequent tick cannot republish the cleared rows. The UUID index tracks the size of the source log and prunes up to 1,024 orphan receipts per tick. The anti-join may scan the source index while idle. Measure this on a representative installation. If source records disappear before the worker reads them, those events cannot be projected. This procedure leaves GoTrue signup, password and profile hooks untouched.

## Optional KVM 1 lifecycle

The reviewed unit files are in `deploy/hostinger/finance`. Install the service and timer as an operator. Use the dedicated OS user and group `luminovia-auth-events` with access to the database socket. The SQL login uses underscores. Give neither account any interactive or portal privileges.

Use a root-owned `/etc/luminovia/auth-events` directory. Put the four non-secret settings listed above in `scheduled.env`, excluding the password path. The unit loads `database.password` as a systemd credential. Keep that file root-only. After the handoff, put the single setting `LUMINOVIA_INSTALLATION_ID` with the same UUID in `auth-audit-v1.approved`. Validate a first tick before starting the timer. Each minute it can consume up to 1,024 source events. Monitor the consumed and published counts. Consistently full batches indicate a growing backlog. Investigate failures before pruning source events.

For managed updates set `PORTAL_RUST_AUTH_EVENTS=1` in the private self-host configuration only after the timer is active and native-only routing is verified. Include `luminovia_auth_events` in any managed database socket configuration. The controller checks the approved installation, socket, release capability and timer state, stops the worker for the maintenance window and resumes the scheduled timer. It never commissions the database views or authorizes the handoff.
