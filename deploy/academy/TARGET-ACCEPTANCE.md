# Accept a dedicated Academy on its intended customer target

Use this procedure for one authorised customer-operated or managed installation. Record the approved environment, the installation UUID, edition, current release commit, UTC time and operator against each check. Keep receipts with the private handover. Use fictional accounts and course data for delivery and recovery rehearsals. Keep credentials, message bodies, receipt tokens and customer records out of shared evidence.

Record each applicable check as **passed**, **failed** or **pending**. Optional delivery channels disabled by the agreed configuration can be marked **disabled by agreement** after their runtime settings are checked. For every pass, retain the evidence listed below. Open normal traffic and enable delivery only with the agreed release approval.

## Local handover rehearsal

Use both Academy editions before evaluating the real installation. The rehearsal owns a fresh loopback stack per edition and requires the locked Node dependencies, local Docker and Chromium. Coordinate with other runs that use the shared local QA resources.

```sh
cargo run --quiet --locked --manifest-path backend/Cargo.toml --features finance-db --bin luminovia-ops -- \
  --academy-course-material-rehearsal --auth-mail --swagger
PORTAL_DB_CONTAINER=<owned-local-test-db> cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --test db academy_migrations
cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --bin luminovia-academy academy_operator::recovery::tests
```

The HTTP run creates the draft, confirms a teaching assignment, publishes, enrols and saves a learner result using the edition’s real Auth and Data API. It verifies that the wrong roles cannot publish, enrol outside the organisation or read the course, that a learner cannot read the quiz answer key, and that replay returns the original attempt. Exact validated files, invitation and recovery in Mailpit, and the browser contract checks are reported separately. Use the isolated PostgreSQL fixture to check that an older Academy’s accounts, enrolment, quiz result, chat and file metadata survive the candidate migration. Ensure `age` and `age-keygen` are installed on `PATH` so the Rust recovery suite exercises real `age` round-trip and tamper checks.

Keep the local test results with the intended customer’s handover record. Customer DNS, the independent SMTP and webhook destinations, and the serving installation’s retained-data upgrade still need the target checks below.

## Host preflight before activation

Run the [signed staging plan](README.md#prepare-the-runtime-and-signed-browser) with `--check-host` on the intended host. Save the non-secret report with the exact release. In an isolated rehearsal, verify that a blocked check exits with status 1 without publishing a browser package or starting services. Correct the blocker and repeat on the same runtime and release. Require a verified host report before proceeding.

## Public domain and exact release

For native checks, set `PORTAL_ACADEMY_OPERATOR_BIN` to the trusted absolute path of the matching `luminovia-academy` binary. Storage-only mode requires this setting. The CLI verifies the signed inputs and resolves A and AAAA records. Only the explicit `--check-public` mode sends HTTP requests. It pins each connection to a validated public address, requires trusted TLS for HTTPS and streams signed files through SHA-256. It does not follow redirects or use proxy settings. Allow direct access to port 443 and, for ACME redirect verification, port 80. The operator requires the system trust store. Any failed address invalidates the whole check.

After the approved DNS change and ingress activation, run this command from an independent machine with public Internet access and up-to-date trusted roots. Use absolute paths for the original [signed runtime handoff](RUNTIME-HANDOFF.md), target JSON and licensing inputs. Protect the handoff, target JSON and signed licence with mode `0600`. The public environment file contains only the two values intended for the browser. The trust keys come from the previously verified issuer and release signer.

```sh
luminovia-ops --academy-check-public \
  "$private_handoff" "$trusted_vendor_public_key" "$target_json" \
  "$public_env" "$package_directory" "$release_signature" "$signed_licence" \
  "$licence_public_key" "$release_public_key"
```

The check verifies the signed target and the exact current signed archive locally before contacting its approved origin. It connects directly to every resolved public IPv4 and IPv6 address using the approved TLS name. The receipt binds the signed release and handoff fingerprints to matching public shell, callback and password route bytes, entry assets, PWA manifest, service worker and OpenAPI download. It also verifies the anonymous licensed installation identity, the cache controls on the shell files and capability response, and HTTP 404 on raw Storage and Auth administration routes. A certificate error, unexpected status, redirect, stale file or mismatched address fails the receipt.

The public capability response can include `academy_standard_only: true` only for a signed Standard licence. Before course access is bound to the licensed release, the service omits that field. The public check accepts either stage for Standard and rejects the marker for Premium. Course access still requires a separate authenticated check.

For `acme`, the command requires the Caddy HTTP redirect to the same HTTPS origin and preserves the path and query. For `operator-terminated`, record the approved terminal proxy and independently confirm the agreed HTTP policy. The receipt reports that check as required. Verify DNS ownership, intended names and records in the operator's DNS console, including any CDN or regional records beyond what the test vantage point sees. Retain the public receipt, DNS record review reference and any terminal proxy evidence.

## Browser dependency handoff

For new browser packages, retain the signed archive entries `api/browser-sbom.cdx.json` and `api/dependency-licenses.txt`. The CycloneDX report binds the edition and built commit and identifies delivered files for each npm or Workbox dependency and the packaged Space Grotesk font. The licence index includes the publisher's notices, including the separately sourced upstream MIT notice for `react-remove-scroll-bar@2.3.8`. Both entries are covered by the package inventory and the release signature. Compare the verified archive with the public downloads on the target.

The browser report covers the static ZIP. Obtain component and licence evidence for the exact separately pinned runtime images and for any target-specific provider or proxy. Record those references alongside the browser handoff.

## Operational health and signed-in browser

On the installation host, configure the [private operator socket](README.md#rust-only-installation-commands) for every profile. Use the private licence and the latest encrypted backup receipt. For a signed schema 5 topology, append `--native-profile "$verified_profile_path"` to the command below. Store the result under permissions appropriate for the deployment operator.

Pass the verified absolute operator path and socket settings explicitly
through `sudo`. If authentication requires a password file, add
`PGPASSFILE="$private_password_file"` to the environment below. Use a
private file readable by the monitoring account.

```sh
sudo env PORTAL_ACADEMY_OPERATOR_BIN="$verified_absolute_operator_path" \
  PORTAL_RUST_STORAGE_ONLY="${PORTAL_RUST_STORAGE_ONLY:-0}" \
  PGHOST="$runtime_root/data/operator-socket" PGDATABASE=postgres PGUSER=postgres PGPORT=5432 \
  luminovia-ops --academy-health \
  "$runtime_root" "$signed_licence" "$licence_public_key" \
  "$installation_id" "$edition" "$release_commit" \
  --backup-receipt "$backup_receipt" --max-backup-age-hours 24 \
  --verify-backup --expect-ingress
```

Use the agreed maximum backup age. Require exit 0, a matched staged licence, active licence and course access, recognised topology, `file_validation: "format-only"` and a fresh backup with `digest_verified: true`. Confirm the exact applied migration prefix against the reviewed release before accepting changes. Check that both `web` and `api-ingress` are running. For provider delivery, confirm the capture override is absent and the Mailpit service is stopped. Verify any optional notification and webhook workers under their configured supervisor. Confirm that the agreed monitor observes the healthy target and that a controlled staging failure reaches the responsible operator. Retain the health receipt and the monitoring check reference. Test the monitors for `database.state=ledger_mismatch`, full seat or storage quotas, file-validation configuration and backup freshness using a disposable target or a controlled monitor fixture.

Use the actual domain in an ordinary browser to sign in with the local administrator, teaching and learner test accounts, then publish a course, enrol, open the protected course material and record learner progress. Follow a real invitation or recovery link during the mail test. Confirm file-byte digests after download. Confirm a signed-out user and an account outside the course cannot open the same protected material. Retain the release, test roles, result references and the fictional file digests.

## API contract and data flows (WL-T16–WL-T22 and WL-T37)

1. From the target's Swagger page, download OpenAPI and the business workflow index `/api/workflows.json`. Confirm that both match the archive under this release signature, and that the index has the same API version, edition and installation UUID. Use the index to record each workflow's operation IDs and applicable exceptions. An operation marked as unavailable in the interactive explorer remains documented in OpenAPI. It may require a dedicated integration client or an approved operator action.
2. Use an authorised rehearsal account for current session permissions and a separately scoped integration key for the company API. Record status and schema validation for successful requests and the actual unauthenticated, forbidden, invalid-input, stale-write or throttled responses that apply. Exercise an earlier supported client against the same current target, and match the response against its contract. Retain statuses and test IDs without credentials, payloads or customer details.
3. Read a small first page and follow its exact continuation cursor. Repeat a single supported idempotent write with the same key concurrently and check that the committed resource is the same. Try competing updates against the same version and check that a stale update is rejected. Rotate the key and verify old-key denial, then revoke the replacement and retest. Exercise the configured limit on an isolated or approved staging target with a bounded request count.
4. On a fictional course upload a known permitted file, record its SHA-256 and exact version, check the validation receipt, publish and compare the authorised download bytes with the original digest. Prove denied downloads for an account outside the course and after access is withdrawn from a previously permitted account. Record the status and digest without retaining file content in the acceptance report.
5. Exercise the signed receiver procedure below. Copy the stable event ID in Academy delivery history and compare it to the customer receiver’s durable receipt. Retain the outcome and attempts for retry, duplicate processing, signing key replacement and revocation.

The replay suite runs the Rust database tests `academy_course_index` and `academy_course_webhooks` (`PORTAL_DB_CONTAINER=<owned-local-test-db> cargo test --locked --manifest-path backend/Cargo.toml --features finance-db,calendar-api --test db academy_course_index academy_course_webhooks`) against owned databases for both Academy editions. The former drives the shared integration handler over real loopback HTTP and validates responses against the current and previous catalogue. The latter verifies the receiver and delivery history. The signed-package verifier checks the downloadable index and historical signed API contracts. Run `cargo run --quiet --locked --manifest-path backend/Cargo.toml --features finance-db --bin luminovia-ops -- --academy-course-material-rehearsal --swagger` for the local signed-in DE/EN, light/dark and desktop/mobile Chromium matrix, native Auth expiry and current-role checks, and exact file validation. Omit `--swagger` to run only the file rehearsal. The command starts and cleans up a fresh local stack for each edition. Record the two rehearsal receipts and the separate customer target results alongside these checks.

## Provider mail and signed webhook delivery

`luminovia-ops --academy-course-material-rehearsal --auth-mail` exercises the invitation and recovery workflow through local Auth and Mailpit for both editions. Its receipt identifies the local capture evidence. Use the approved independent provider and test mailbox for the target receipt below.

- **Auth mail.** Run the provider connection test in **Academy administration → Email transport**. With the agreed transport and test mailbox, use the invitation flow where enabled and the password recovery flow separately. Receive the messages in that mailbox. Confirm the sender and expected language, that the link points to this exact installation, and that completion updates the intended test account. Record the provider's acceptance reference, the independent mailbox receipt and the browser result. An isolated capture-mode run establishes capture-mode evidence.
- **Notification email.** Where enabled, follow the [notification worker procedure](README.md#optional-course-notification-email) with the same provider. Trigger a supported fictional course event for an opted-in test recipient and exercise the same event for a test recipient who has opted out. Confirm the generic message arrives once, its only action leads to the expected Academy inbox, and the recipient who opted out has no queued or delivered notice for the event. Review the delivery outcomes after the worker's next eligible cycle. Retain the two test outcomes and the independent mailbox reference.
- **Signed course webhook.** Run the [configured destination check](README.md#signed-course-webhooks) for the approved receiver. Publish a fictional course for that subscription and verify the received signature over the exact HTTP body with the configured signing key. Match the receiver's stable event ID with the event ID and attempt count in Academy delivery history. Exercise a retry on a staging receiver, keep one persisted result for the same event ID and confirm that a revoked subscription does not receive the next event. Retain the receiver and worker results without raw payloads or keys. Evaluate each configured customer destination separately.

## Encrypted recovery and retained-data upgrade

1. Before changing the release, use the [cold backup procedure](README.md#encrypted-recovery-for-a-dedicated-installation). Retain the trusted archive SHA-256, encrypted off-host copy, current release and exact PostgreSQL and Storage image references. Rehearse with the off-host copy on an independent machine with an empty Compose namespace and the same absolute runtime path. Keep ingress isolated and outbound delivery stopped. Retain both recovery receipts.
2. In the restored instance, verify the original signed release, licensed edition and migration ledger. Sign in with an existing rehearsal account, verify its membership and permission boundaries, and open retained courses, progress, documents and chat. Compare protected file bytes with the recorded SHA-256. Verify retained integration state where enabled, keeping external delivery disabled. Keep the protected baseline and references for the comparison.
3. On the same restored copy, exercise the [exact upgrade procedure](README.md#upgrade-an-existing-academy) with the newly signed browser and licence. Run the new release's migration command, apply the licence and verify active course access. Repeat the signed-in and prohibited-role cases against the new release and compare the retained data and file digests. Add a new course operation and verify it persists after restart. Keep the source and destination release receipts, migration results, retained-data results and latest backup evidence. Confirm the approved independent recovery remains available before applying the release to the customer installation.
4. Apply the same reviewed release to the authorised serving installation using its agreed maintenance window. Verify the private health and exact public release again. Confirm permitted signed-in access and the configured delivery channels on that target. Record the serving release and the completion of the maintenance window.

Track customer acceptance by the target's own receipts. A rehearsal receipt records the configuration, environment and release where that rehearsal ran.
