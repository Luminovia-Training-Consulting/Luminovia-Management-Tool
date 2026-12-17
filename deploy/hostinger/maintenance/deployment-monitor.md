# CMS deployment monitor on KVM 1

The monitor records the installed SHA, desired current-main SHA, last successful
installation and independently observed frontend, Auth and database-backed REST health. It compares
the served HTTPS index with the installed release's local index. The frontend
build number in the browser can still refer to the version that its PWA loaded.

`waiting_for_release` means the current main SHA has no eligible published
package. `waiting_for_install` means its package is available. The monitor
alerts if either condition persists for two hours. An exact release held for
migration review generates a separate review notice. A known update failure or
operator recovery alerts immediately. Other health failures and unavailable
checks require three matching observations. Ordinary maintenance and required
reboots suppress checks.

On two matching Auth failures with the exact installed frontend still healthy,
the monitor can restart the running, explicitly unhealthy Compose
`luminovia-supabase/api-gw` container. It rechecks current installation and
health while holding the existing host maintenance lock. A persisted attempt
limits recovery to one restart per incident and a six-hour cooldown across
incidents. Docker's restart policy still handles process exits. Caddy, Auth,
database, storage, mail, timer, DNS and firewall changes remain operator work.
A REST-only failure receives its own incident and does not trigger a restart. The next probe establishes whether the requested restart restored health.

## Native monitor on KVM 1

Schema 4 and 5 releases built with `PORTAL_RUST_NO_EDGE=1` ship the monitor
inside the verified `luminovia-maintenance` binary. Rust reads the private
updater state under a nonblocking shared lock and compares it with the
exact frontend link and release directory. It releases the lock before
contacting GitHub and rechecks the local snapshot after the probes. An
overlapping update preserves the previous incident and suppresses recovery.
The Python updater remains responsible for installing releases.
The monitor can observe a release but cannot install it. Frontend, Auth and
REST probes run concurrently against the fixed HTTPS origin. Redirects and
HTTP proxies are disabled. The release check and all probe bodies are bounded.

The native package contains the direct Rust service and the existing timer.
Before updating a host with a copied Python unit, stop the timer and let any
running observation finish. On an existing native installation, replace the
unit with the reviewed native service from the installed package, reload
systemd and verify the effective command, including local overrides. Use
the installation steps below. Keep one timer and preserve the private status
file, incident identity and restart cooldown.

The updated storage controller checks the effective service before downtime
and again before retiring a recorded launcher. The Rust verifier accepts a
single direct invocation with `--deployment-monitor --once`, optionally
followed by `--recover-stateless`. A stale configuration, a Python or shell
wrapper or additional commands require operator review. Absent and masked
services stay inactive. Only the exact historical launcher with a recorded
installation path can be removed. Locally changed scripts remain untouched.
Older controllers may leave an unused launcher on disk. Check the actual
unit when upgrading those hosts.

For a verified schema 4 or 5 installation, use these commands for local status
and one diagnostic observation. Only `--status` is offline and it requires a
previous observation. A qualifying incident can trigger the configured
notification during `--once`. The diagnostic cannot restart a container.

```sh
monitor=/opt/luminovia-portal/source/deploy/hostinger/rust/luminovia-maintenance
sudo "$monitor" --deployment-monitor --once
sudo "$monitor" --deployment-monitor --status
```

For direct release evidence, the following commands do not update the
monitor journal or trigger delivery or recovery. The first is local only.
The second compares the official main branch with the local journal.
It reports a new candidate only after checking the immutable release,
the exact commit behind the `cms-dev-` tag, and both uploaded asset URLs.
The installation step separately verifies downloaded content.

```sh
sudo "$monitor" --release-status --installed
sudo "$monitor" --release-status --check
```

Earlier release profiles retain the standalone Python monitor. For those
installations use `sudo /usr/bin/python3 -I "$monitor_root/deployment_monitor.py" --once`
or `--status` with the directory below. Always use the unit from the installed
release. Restore the matching unit when changing release profiles.

## Install the matching timer and service

Installation and activation are separate host operations. The packaged unit
opts into the limited stateless recovery described above. For observation
only, omit `--recover-stateless` from the command in a host-side drop-in.
The monitor polls every five minutes independently of the hourly updater.

```sh
monitor_root=/opt/luminovia-portal/source/deploy/hostinger/maintenance
sudo install -m 0644 "$monitor_root/luminovia-deployment-monitor.service" /etc/systemd/system/
sudo install -m 0644 "$monitor_root/luminovia-deployment-monitor.timer" /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now luminovia-deployment-monitor.timer
systemctl list-timers luminovia-deployment-monitor.timer
```

The private status file is
`/opt/luminovia-portal/private/deployment-monitor/status.json`. Read it through
`--status`, or inspect `journalctl -u luminovia-deployment-monitor.service`.
The monitor makes no changes to updater state, release assets or the database.

## Optional deployment email

The journal records a notice for each qualifying incident. An administrator may
also create `/opt/luminovia-portal/private/deployment-monitor/smtp.json` as a
root-owned mode-0600 file. Its JSON object has four string fields: `host`
(the SMTP hostname serving implicit TLS on port 465), `username` (the mailbox
and From address), `password` and `recipient`. Use a dedicated approved
operational recipient, separate from application notification settings.
The native sender requires an external SMTP host with only public DNS
addresses and AUTH PLAIN over verified TLS. Confirm provider support before
switching profiles. A missing file keeps notifications in the journal. Nothing in this release
contains credentials, and the monitor never prints the configuration or SMTP
exception details.

There is at most one SMTP attempt per incident. The attempt is recorded before
sending so an ambiguous provider reply or process restart does not resend it.
Inspect a `notification_failed` or `claimed` status in the private record to
resolve delivery. A new qualifying incident gets its own attempt.
