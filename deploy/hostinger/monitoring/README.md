# Production CMS uptime and operational measurements

The single production CMS is https://cms.luminovia.org on KVM 1 in Frankfurt. The legacy development label in [instance.json](../instance.json) and the existing workflow name identify this live service.

## Independent uptime check

[CMS development uptime](../../../.github/workflows/cms-uptime.yml) runs on a GitHub-hosted runner at minutes 07, 22, 37 and 52 UTC and can also be run manually from `main`. Enable it with the repository Actions variable `CMS_UPTIME_ORIGIN=https://cms.luminovia.org`. A missing variable skips the job. A different target fails configuration validation before any request. Review the first manual result and assign an operator to monitor failures and missing scheduled samples.

The check validates public HTTPS using the runner's trusted certificates. It checks the Luminovia app shell, verifies that its same-origin built JavaScript responds as JavaScript, and checks that the public Auth signing key endpoint returns a populated public key set through the application gateway. HTTP redirects, maintenance responses, wrong content and timeouts fail the run. There are at most three requests with an eight-second limit per request. HTML and Auth responses are limited to 64 KiB with identity encoding requested. The GitHub result shows check names, outcomes, status codes and timings. These samples cover public ingress and the Auth gateway. Use separate authorized checks for sign-in, database reads, private Storage, Realtime and delivery.

GitHub schedules can be delayed or disabled. In availability reports, record planned samples, observed successes and failures, missing samples, and maintenance windows separately. Report coverage as observed samples divided by planned samples, with availability among observed samples alongside it. Use a separate scheduler heartbeat if a missed sample must alert within a guaranteed interval. A successful sample records service visibility at that instant.

### Optional alert destination

An operator may approve a Slack channel and add its Incoming Webhook as the repository Actions secret `CMS_UPTIME_ALERT_WEBHOOK`. Set the separate Actions variable `CMS_UPTIME_ALERTS_ENABLED=true` only after that channel is approved. A failed probe can then send one generic message with the GitHub run link. The step uses the secret only for that provider request and reports only a fixed delivery outcome. It accepts Slack Incoming Webhook URLs on `hooks.slack.com` and does not follow redirects or retry a submission. GitHub retains the failed result regardless of alert delivery. Disable the variable to pause notifications and rotate the webhook with the channel owner as needed. A failing interval can generate one alert each time it is sampled. Use the channel's incident process to consolidate repeated failures.

## Capacity and storage evidence

Use a separately approved isolated target with the same resource limits and service topology as the planned production tier. Record the date, exact release and migrations, instance/storage types, quotas, starting disk use, fixture size and tool versions. Use fictional roles and course data, capture mail and push locally, and keep test credentials out of evidence.

- Run a documented profile of 15 to 25 concurrent users with realistic think time and a mix of sign-ins, calendars, course pages, assignments, search, chat and private file transfers. Record warm-up, sustained and peak windows and the number of operations in each. Record the per-operation p50, p95 and p99 latency, success and error counts, and server-side CPU, memory, restart/OOM and database-connection high-water marks.
- Include typical files and the current 100 MiB file limit, simultaneous uploads and downloads, historical versions and private access checks. Report sustained throughput, completion time, validation delays, failed or abandoned uploads and peak temporary space. Measure aggregate stored bytes and count, quota rejections and remaining headroom. Verify restored private bytes by hash.
- Size for the planned approximately 100 GB of documents plus accumulated versions, PostgreSQL, working space and retained backups. Measure actual occupied and peak temporary bytes during backup, replica copy and recovery. Confirm free operating space with the approved retention policy and degraded service scenarios. The development limits remain 10 GiB total and 1 GiB per owner, keeping sufficient free operating reserve for atomic update checkpoints.

Record the actual acceptance thresholds and owner before testing. Keep the claim-concurrency and SQL quota correctness tests as separate evidence. Update the load profile whenever release behavior, storage volume or resource limits materially change.

### Bounded local QA exercise

Run the canonical isolated system phase with the measurement enabled from the checkout being verified:

```sh
LUMINOVIA_QA_LOAD_SESSIONS=15 ./portal test --phase system
```

Use `25` for the larger exercise. The measurement joins the existing disposable Auth, REST, Edge and Storage stack after it is ready. It verifies the randomly named project, owned Docker network, exact gateway listener and direct loopback requests before accessing fixture credentials. It creates fictional lecturers and private calendar events. Three bursts read the Auth session, the marketplace and the expected calendar event under each separate lecturer session. Six file transfers per direction use real 512 KiB uploads into private Storage and exact-version downloads through the normal file gateway, with a SHA-256 comparison of downloaded bytes. Fixture creation and cleanup are outside the timed interval. The test removes its own documents, object paths, calendar events and accounts.

The JSON report includes the peak requests in flight, total elapsed time, sample counts, errors, successful bytes and nearest-rank p50, p95 and p99 by operation for successful requests. Each measured request has a ten-second limit. A failed operation or missing download fails the check. This sample measures the bounded local burst with a synthetic dataset. Use the capacity profile above for sustained conditions, large files and representative document volume.

Without `LUMINOVIA_QA_LOAD_SESSIONS` the runner skips the live measurement. The [Rust component tests](../../../backend/examples/qa_load/main.rs) still exercise the diagnostic against their own temporary loopback HTTP server. Run them separately with

```sh
cargo test --locked --manifest-path backend/Cargo.toml --features finance-db --example qa_load
```

The diagnostic checks both session counts, failed sign-in, mismatched downloads and ownership limits. Only the opt-in system phase measures portal services. The current disposable profile requires the local Edge container. Its public job discovery URL is also served by the native Rust reader on installations with native ingress. A local harness test cannot prove which implementation serves production.


## Recovery evidence

Follow the VPS/platform-level backup procedure and the [atomic update checkpoint runbook](../maintenance/README.md). Verify backup freshness and recorded fingerprints on an independent target. An operator with the protected recovery identity then restores an exact reviewed release to an empty isolated environment. Record the storage host and operator ownership, fingerprint, replica verification time, captured catalog start and completion times, and the versions of the recovered database, storage, Auth and application.

For an authorized exercise, record an acknowledged fictional write immediately before the simulated incident and keep its time and identifier independently of the restore. Report the **observed RPO** as the elapsed time between the simulated incident and the newest acknowledged write verified after recovery. Keep the catalog backup age as a separate observation. Report the **observed service RTO** from the exercise incident timestamp to the first successful post-restore sign-in, authorized application read and hash-matched private file retrieval on the recovery target. Report the timing of detection, acknowledgement, isolated provisioning, transfer, restore, verification and traffic readiness separately. Repeat with representative volume. Use a dated owner-approved target for each objective. A database-only restore result records native recovery time and capacity at the tested scale.

## Delivery reliability and environment boundaries

Read back the current mail and push timers and worker configuration in the approved environment. Record the ages and counts of queued, retried, failed and uncertain deliveries, lease handling, evidence of suppression, and the current channel consent checks. Add operator-visible thresholds and a dated alarm exercise. After an authorized live check, record provider acceptance and actual receipt separately. Use the established private relays and fictional recipients for internal failure tests. Treat uncertain SMTP outcomes as requiring reconciliation before a resend. Physical-device push is a separate acceptance check.

Run all development and QA on isolated fixtures with separate credentials. Record the deployed SHA, incident contacts and backup status for KVM 1. This workflow measures availability only. Verify release identity, recovery and delivery separately.

Run the isolated tests with `cargo test --locked --manifest-path deploy/hostinger/monitoring/Cargo.toml`.
