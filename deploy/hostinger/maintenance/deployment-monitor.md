# Development CMS deployment monitor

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

## Activate on the existing development VPS

The reviewed release installs the Python source and unit templates beneath
`/opt/luminovia-portal/source/deploy/hostinger/maintenance`. Installing and
enabling the systemd units is a separate host operation. The main updater's
checked-in timer polls hourly. The monitor polls its local and GitHub evidence
every five minutes and never installs a release.

Run the diagnostic before enabling the unit. It sends a notification only if a
recipient was already configured and the current condition qualifies. The
manual diagnostic does not restart containers.

```sh
monitor_root=/opt/luminovia-portal/source/deploy/hostinger/maintenance
sudo /usr/bin/python3 -I "$monitor_root/deployment_monitor.py" --once
sudo /usr/bin/python3 -I "$monitor_root/deployment_monitor.py" --status
sudo install -m 0644 "$monitor_root/luminovia-deployment-monitor.service" /etc/systemd/system/
sudo install -m 0644 "$monitor_root/luminovia-deployment-monitor.timer" /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now luminovia-deployment-monitor.timer
systemctl list-timers luminovia-deployment-monitor.timer
```

The packaged unit enables the limited stateless recovery described above.
For an observation-only installation, omit `--recover-stateless` from the
unit's command in a host-side drop-in.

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
A missing file keeps notifications in the journal. Nothing in this release
contains credentials, and the monitor never prints the configuration or SMTP
exception details.

There is at most one SMTP attempt per incident. The attempt is recorded before
sending so an ambiguous provider reply or process restart does not resend it.
Inspect a `notification_failed` or `claimed` status in the private record to
resolve delivery. A new qualifying incident gets its own attempt.
