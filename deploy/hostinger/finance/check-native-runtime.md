# KVM2 native runtime inventory

Use [check-native-runtime.sh](check-native-runtime.sh) from a reviewed checkout on the Linux host. The script is an operator diagnostic. It does not install units or change release packaging.

Run the fixture test locally with Bash and GNU date. It uses no host probes.

```bash
bash deploy/hostinger/finance/check-native-runtime.sh --self-test
```

For the on-host inventory, use an authorized local shell with access to systemd, the Docker socket and the private runtime directories. This requires Bash with TCP support, GNU coreutils, awk, curl, Docker CLI, systemctl and Linux procfs. Use a standard system PATH.

```bash
sudo bash deploy/hostinger/finance/check-native-runtime.sh
```

### Investigate a CPU spike

Run `bash deploy/hostinger/finance/check-native-runtime.sh --cpu` during the
spike and again when the host is quiet. This takes two Linux procfs snapshots
five seconds apart. No persistent agent, host configuration or files are needed.
Percentages refer to total VM capacity across all cores. Host idle, I/O wait
and hypervisor steal are separate from the sampled process groups.

The groups cover compiler and linker processes, Luminovia binaries, PostgreSQL,
ClamAV, JavaScript runtimes and other visible processes. Names are approximate.
Short-lived processes and processes hidden by procfs permissions may be missed.
A PID with a changed start time is discarded. The sampled shares therefore
need not add up to total utilization. Compare the readings with build times,
request latency and query planning times before attributing a spike to a service.

The check neither starts units nor connects to socket-activated services. It reads selected properties from the system manager, local Docker state and the kernel's Unix listener list. It sends a loopback GET to the API liveness route and a scanner version query followed by a four-byte clean test stream. It never submits a user document, authenticates to the database, reads deployment secrets, invokes a deletion, sends a notification or starts a backup. Avoid shell tracing and do not attach environment dumps or container logs.

## Scope and interpretation

| Check | Expected state |
| --- | --- |
| Native API | `luminovia-finance.service` running and HTTP 200 from `127.0.0.1:18765/health/live`. |
| Worker instances | Entry, files, identity, integration, launch, mail, platform, webhook and removal running with listening private IPC sockets. Mail and webhook use separate runtime directories. |
| Ingress | Invite and deletions HTTP services running. Finance, login, invite, deletions, documents, branding, LTI and integration proxy sockets listening with their upstreams available. Socket-triggered services may be idle. |
| Database | PostgreSQL socket at `/run/luminovia-postgres/socket/.s.PGSQL.5432`. When the DB proxy is in use, its host listener is checked. A direct container socket can belong to a different network namespace, so only its presence is checked alongside database container health. |
| Upload scanner | `clamav-daemon` and `clamav-freshclam` running. ClamAV on `127.0.0.1:3310` must return a version with signatures at most 14 days old and at most one day ahead, then accept the harmless stream. The [native upload preflight](../../../backend/src/bin/updater/uploads.rs) remains authoritative for configuration and approval checks. |
| Delivery | Notices and push timers active. A completed oneshot may be inactive. Failed results are reported. Active static units are accepted. Inspect their boot dependencies separately. |
| Optional roles | Website enquiry and proxy, webhook relay, DB proxy and timers for maintenance, alerts, publication, auth events, deployment monitoring, updates, complete backups and recovery replication/restore enter checks when enabled or active. A failed unit is reported even if disabled. |
| Docker | The [native controller](../../../backend/src/bin/updater/compose.rs) expects `luminovia-supabase-<service>-1` for db, auth, rest, realtime, storage, api-gw, mailpit and mail-relay. Each must be running and healthy. A running, healthy container with the OOM-kill flag set produces `WARN` with the original status. Investigate prior memory pressure even if service has recovered. `luminovia-portal-web-1` may run without a health check. This container serves the portal independently of optional website enquiry. |

On KVM2 the enabled `luminovia-runtime-start.service` coordinates startup through `/etc/luminovia/runtime-control/start`. When this coordinator is active with a successful result, the inventory accepts individually disabled but running Luminovia services and listening sockets. It records `boot=runtime-start` and retains their actual unit-file state. This rule does not cover timers or ClamAV. Check coordinator membership separately after boot changes. The script does not read or execute the startup program. An inactive socket target with a successful result may have never been started. Its checked socket must still be active and listening.

The report includes the unit load state, unit-file state, active state, substate and result when available. `SKIP` means an optional unit is absent or dormant. A checked timer or socket also requires its target service to load. Exit code 0 means no in-scope checks failed, including runs with warnings, 1 indicates a failed check and 2 indicates incorrect invocation. Recheck a transient failure after startup completes.

This fixed profile expects a running removal transport. Its presence says nothing about account deletion approval or template-only authorization. Never enable additional operations to satisfy a diagnostic. The inventory cannot verify binary provenance, credentials, per-route authorization, actual job delivery, future timer execution or backup recoverability. Keep the separate release, authorization and recovery checks.
