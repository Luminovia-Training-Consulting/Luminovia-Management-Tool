# Delivery and exclusive ownership

The local checks cover package boundaries, the configuration of the supplied units and the behavior of the available Rust binaries with test data. Evidence from KVM 1 is still missing for the installed version, running processes, queue contents and delivery receipts. No messages were sent or timers enabled.

## Academy and native mail services

The five mail settings in `runtime.env` jointly select the native Compose profile. Partial configurations abort the operation. Local Docker Compose checks for both editions confirmed that the resolved configuration includes the Rust programs and supplies no service-role key to the mail services. The Rust health check compares the image, executable, user and read-only bind mounts with the profile. On a shared network the relay must use the Auth container from the same project.

In the compatibility profile, the notification service must match the configured delivery state. The signed native profile excludes a second delivery service in the container. Operators still need to verify the running host worker, ownership of each queue and successful delivery on site.

## Checks by package profile

The [Rust planner](../../../scripts/revamp/migration-history/src/runtime/inputs.rs) selects files from the same directory as the package verifier. Only `mixed` and `storage-edge` include the seven legacy delivery source files and request a JavaScript worker build. With `storage-edge-native-delivery`, Edge ingress remains active and Rust handles delivery. The `native` profile removes both legacy paths. The package tool checks this decision against the selected flags. The selection alone cannot establish which services run on KVM 1.

| Schema | Delivery and relay | Local evidence |
| --- | --- | --- |
| 1 | Compatibility profile without guaranteed delivery handoff | Both native checks reject the unmodified base file with its Python relay. |
| 2 | The package plan requires `native-delivery-v1` for mail, push and webhooks. The SMTP relay has a separate handoff. | The declaration was verified in the package plan. No installed package was checked. |
| 3 | Historical intermediate profile for the Functions handoff | The current Rust planner does not generate this schema. |
| 4 | Native delivery, Functions and SMTP relay | The locally rendered profile passes `--verify-native-relay`. The stricter Schema 5 check rejects it. |
| 5 | Schema 4 with a dedicated native Compose configuration | Both checks accept the rendered file. Output includes `native-relay-v1` and `native-compose-v1` with both template checksums. |

The [package planner](../../../scripts/revamp/migration-history/src/runtime/owners.rs) includes the relay and health check templates. In the local check, `migration-history compose 4` received the base file and relay template as a JSON list on standard input. The `compose 5` check added the health check template. The output passed unchanged to both `luminovia-maintenance` checks. The rendered template alone cannot establish which containers run or which environment values apply.

## Ownership in the supplied units

| Channel | Trigger | Responsible process | Before handoff |
| --- | --- | --- | --- |
| [Mail](../../../deploy/hostinger/finance/native-notices.md) | `luminovia-notices.timer` every five minutes UTC | `luminovia-notices --run` with `luminovia-worker@mail.service` | Verify the old mail timer and service are inactive and blocked from restarting. Reconcile pending SMTP confirmations individually. |
| [Push](../../../deploy/hostinger/finance/native-push.md) | `luminovia-push.timer` every five minutes UTC | `luminovia-push --run` with the same mail worker | Verify the old push timer and service are inactive. Check delivery receipts, device state and expiring leases. |
| [Webhook](../../../deploy/hostinger/finance/webhook-delivery.md) | Continuous operation without a second timer | `luminovia-webhook --watch` with `luminovia-worker@webhook.service` | Rule out independently started Node processes, timers and external callers. |
| SMTP relay | Connections from the Auth network and mail delivery | `luminovia-worker --mail-relay` in the `mail-relay` service for Schemas 4 and 5 | Compare the rendered and running Compose configurations, including the worker socket, authentication and health check. |

The local service templates specify one start command per channel. Mail and push each use one timer. Each timer and its service agree on the file that enables delivery. All three services require their respective workers through `After` and `Requisite`. The [updater](../../../backend/src/bin/updater/compose.rs) explicitly checks the old mail and push units. Independently started webhook senders fall outside this check. A systemd oneshot unit prevents its own executions from overlapping. Another application with the same credentials could still run.

## Concurrent webhook senders

The [Rust dispatcher](../../../backend/src/bin/webhook/ownership.rs) takes an exclusive lock on the existing `/run/luminovia-webhook` directory for `--run` and `--watch`. A second cooperating process using the same directory exits before reserving a delivery. Neither check mode takes the lock. The service needs read access through the worker group as specified in the supplied unit. `LUMINOVIA_WEBHOOK_WORKER_UID` provides the expected owner ID.

Before each new reservation the dispatcher checks the directory owner, permissions and identity. If a worker restart replaces the directory, the dispatcher finishes the current operation and returns an error at the next check so the service can restart. The kernel also releases the lock on abnormal termination. A local test with two separate processes confirmed that the second was denied access and could take over once the first exited. The directory remained empty. Check older programs without the lock and senders on other hosts separately. Delivery reservations and server-side validation remain necessary.

## Repeat the checks

The [Rust integration test](../../../backend/tests/delivery_ownership.rs) exercises the actual maintenance command with synthetic facts. Every missing or duplicate row must fail. Row order may vary. The check must reject unrelated installations, active legacy schedulers, changed password protection and duplicate or modified relays. Without configuration, mail and push report zero network requests. The local webhook configuration check fails without a key as expected.

```sh
cargo test --manifest-path backend/Cargo.toml --features finance-db --test delivery_ownership --bin luminovia-webhook
```

The local run used existing binaries and a test driver compiled separately with Rust. All four cases passed. Another 59 selected library tests for mail, consent and webhook reservations passed, along with six push tests and eight maintenance tests. The webhook test suite rebuilt with the available dependencies passed all nine cases, including three lock checks. These results apply to the programs available locally. A fresh release build and a delivery test on the host still require separate evidence.

Successful output from `--verify-schedule-owners` is `native-schedules-v2`. It checks retention, publication, alerts and Auth ownership. The entry `maintenance|company-course-webhook|t` confirms only the cleanup of delivery history. Before approval on KVM 1, reconcile each channel's active owner, pending reservations, acknowledged events and last delivery attempt. If the outcome is uncertain after external acceptance, check the receipt first. A retry could send the same message twice.
