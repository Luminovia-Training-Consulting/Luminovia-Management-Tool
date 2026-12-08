"""Owned-file fixtures for version reporting, alert deduplication and recovery fences."""

import contextlib
import datetime as dt
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import deployment_monitor as monitor

CURRENT = "a" * 40
DESIRED = "b" * 40
GATEWAY = "1" * 64
NOW = dt.datetime(2026, 12, 6, 9, tzinfo=dt.timezone.utc)
HEALTHY = {"frontend": "ok", "auth": "ok"}
GATEWAY_DOWN = {"frontend": "ok", "auth": "unreachable"}


class DeploymentMonitor(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.private = self.root / "private"
        self.directory = self.private / "deployment-monitor"
        self.directory.mkdir(mode=0o700, parents=True)
        self.updates = self.private / "updates"
        self.updates.mkdir(mode=0o700)
        (self.root / "www").mkdir()
        self.lock = self.root / "maintenance.lock"
        self.lock.touch(mode=0o600)
        self.write_journal(lastSuccessAt=NOW.isoformat())
        self.installed = {"status": "installed", "commit": CURRENT}
        self.candidate = {"status": "current", "commit": CURRENT}
        self.settle = patch.object(monitor, "updater_status", side_effect=self.read_updater)
        self.settle.start()
        self.addCleanup(self.settle.stop)
        self.checks = patch.object(monitor, "health", return_value=HEALTHY)
        self.health = self.checks.start()
        self.addCleanup(self.checks.stop)
        identity = patch.multiple(
            monitor,
            ROOT=self.root,
            MAINTENANCE_LOCK=self.lock,
            REBOOT_PENDING=self.root / "reboot-pending",
        )
        identity.start()
        self.addCleanup(identity.stop)

    def write_journal(self, **data):
        """Keep all updater evidence local and private."""
        with (self.updates / "state.json").open("w") as stream:
            json.dump(data, stream)
        (self.updates / "state.json").chmod(0o600)

    def read_updater(self, _root, option):
        """Return separate installed evidence and prospective GitHub state."""
        return self.installed if option == "--installed" else self.candidate

    def observe(self, minutes=0, recover=False):
        with contextlib.redirect_stderr(io.StringIO()):
            return monitor.once(
                self.root, self.directory, recover, NOW + dt.timedelta(minutes=minutes),
            )

    def test_records_the_installed_version_separately_from_a_waiting_sha(self):
        self.candidate = {"status": "waiting_for_main_release", "commit": DESIRED}
        state = self.observe()
        self.assertEqual(state["status"], "waiting_for_release")
        self.assertEqual(state["desiredCommit"], DESIRED)
        self.assertEqual(state["installedCommit"], CURRENT)
        self.assertEqual(state["lastSuccessfulInstallAt"], NOW.isoformat())
        self.assertEqual(state["health"], HEALTHY)
        self.assertEqual(monitor.read_object(self.directory / "status.json"), state)

    def test_wait_alert_tracks_the_installed_sha_across_new_pending_releases(self):
        self.candidate = {"status": "candidate", "commit": DESIRED}
        with patch.object(monitor, "notify", return_value="sent") as send:
            for minute in [0, 5, 15, 119]:
                self.assertIsNone(self.observe(minute)["incident"]["notification"])
            self.candidate = {"status": "waiting_for_main_release", "commit": "d" * 40}
            self.assertEqual(self.observe(120)["incident"]["notification"], "sent")
            self.assertEqual(self.observe(125)["incident"]["notification"], "sent")
            send.assert_called_once()

    def test_treats_exact_migration_hold_as_review_not_failure_or_recovery(self):
        self.candidate = {"status": "failed_release_suppressed", "commit": DESIRED}
        self.write_journal(failedCommit=DESIRED, failureCode="migration_requires_operator_review")
        with patch.object(monitor, "recover") as restart, patch.object(
            monitor, "notify", return_value="journal_only",
        ) as send:
            state = self.observe(recover=True)
            self.assertEqual(state["status"], "waiting_for_migration_review")
            self.assertEqual(state["incident"]["kind"], "waiting_for_migration_review")
            self.assertEqual(state["incident"]["notification"], "journal_only")
            restart.assert_not_called()
            send.assert_called_once()

    def test_maintenance_and_reboot_do_not_report_public_probe_failures(self):
        fence = self.root / "www/maintenance.enabled"
        for path in (fence, monitor.REBOOT_PENDING):
            with self.subTest(path=path):
                path.touch()
                state = self.observe(recover=True)
                self.assertEqual(state["status"], "maintenance")
                self.assertEqual(state["health"]["frontend"], "not_checked")
                self.assertIsNone(state["incident"])
                path.unlink()
        self.health.assert_not_called()

    def test_manual_recovery_alert_is_immediate_with_probes_fenced(self):
        self.write_journal(manualRecoveryRequired=True, failedCommit=DESIRED)
        with patch.object(monitor, "notify", return_value="journal_only") as send:
            state = self.observe(recover=True)
            self.assertEqual(state["status"], "operator_recovery_required")
            self.assertEqual(state["incident"]["notification"], "journal_only")
            self.health.assert_not_called()
            send.assert_called_once()

    def test_rest_only_outage_alerts_without_gateway_recovery(self):
        self.health.return_value = {**HEALTHY, "rest": "unreachable"}
        with patch.object(monitor, "unhealthy_gateway") as gateway, patch.object(
            monitor, "notify", return_value="journal_only",
        ) as send:
            for minute in [0, 5, 10]:
                result = self.observe(minute, recover=True)
            self.assertEqual(result["incident"]["kind"], "rest_unreachable")
            self.assertEqual(result["incident"]["notification"], "journal_only")
            gateway.assert_not_called()
            send.assert_called_once()

    def test_rest_shape_must_match_internal_capabilities(self):
        self.assertTrue(monitor.internal_rest_ready(b'{"edition":"internal","licence_status":"not-required"}'))
        for response in (None, b"<html>wrong route</html>", b'[]', b'{"edition":"customer-managed"}'):
            self.assertFalse(monitor.internal_rest_ready(response))

    def test_frontend_drift_does_not_restart_the_gateway(self):
        self.health.return_value = {"frontend": "drift", "auth": "ok"}
        with patch.object(monitor, "unhealthy_gateway") as inspect:
            state = self.observe(recover=True)
            self.assertEqual(state["status"], "installed_release_drift")
            self.assertEqual(state["health"]["frontend"], "drift")
            inspect.assert_not_called()

    def test_one_verified_restart_is_recorded_before_docker_and_alerts_if_outage_continues(self):
        self.health.return_value = GATEWAY_DOWN
        with patch.object(monitor, "unhealthy_gateway", return_value=GATEWAY), patch.object(
            monitor.subprocess, "run",
        ) as command, patch.object(monitor, "notify", return_value="journal_only") as send:
            def restart(arguments, **_kwargs):
                self.assertEqual(arguments, [*monitor.DOCKER, "restart", "--time", "10", GATEWAY])
                record = monitor.read_object(self.directory / "status.json")
                self.assertEqual(record["lastRecovery"]["api-gw"]["result"], "requested")

            command.side_effect = restart
            self.observe(0, recover=True)
            command.assert_not_called()
            self.observe(5, recover=True)
            self.observe(10, recover=True)
            self.observe(420, recover=True)
            command.assert_called_once()
            send.assert_called_once()
            self.health.return_value = HEALTHY
            self.assertIsNone(self.observe(425, recover=True)["incident"])
            self.health.return_value = GATEWAY_DOWN
            self.observe(430, recover=True)
            self.observe(435, recover=True)
            self.assertEqual(command.call_count, 2)

    def test_no_restart_while_the_shared_maintenance_lock_is_held(self):
        self.health.return_value = GATEWAY_DOWN
        self.observe(0, recover=True)
        with monitor.shared_lock(self.lock) as owned, patch.object(monitor, "unhealthy_gateway") as inspect:
            self.assertTrue(owned)
            self.observe(5, recover=True)
            inspect.assert_not_called()

    def test_restart_requires_health_to_still_fail_under_the_lock(self):
        self.health.return_value = GATEWAY_DOWN
        self.observe(0, recover=True)
        self.health.side_effect = [GATEWAY_DOWN, HEALTHY]
        with patch.object(monitor, "unhealthy_gateway") as inspect:
            self.observe(5, recover=True)
            inspect.assert_not_called()

    def test_detects_only_the_expected_running_unhealthy_container(self):
        patterns = (
            (["luminovia-supabase", "api-gw", "running", "unhealthy"], GATEWAY),
            (["other-project", "api-gw", "running", "unhealthy"], None),
            (["luminovia-supabase", "db", "running", "unhealthy"], None),
            (["luminovia-supabase", "api-gw", "exited", "unhealthy"], None),
            (["luminovia-supabase", "api-gw", "running", "healthy"], None),
        )
        for values, expected in patterns:
            with self.subTest(values=values), patch.object(
                monitor.subprocess, "run",
                return_value=subprocess.CompletedProcess([], 0, stdout="\n".join([GATEWAY, *values, ""])),
            ) as inspect:
                self.assertEqual(monitor.unhealthy_gateway(), expected)
                args = inspect.call_args.args[0]
                self.assertEqual(args[-1], monitor.RECOVERY_CONTAINER)
                self.assertNotIn(".Config.Env", args[-2])

    def test_optional_mail_sends_sanitized_status_via_tls_and_uses_no_real_transport(self):
        self.candidate = {"status": "failed_release_suppressed", "commit": DESIRED}
        config = self.directory / "smtp.json"
        config.write_text(json.dumps({
            "host": "smtp.example.invalid",
            "username": "monitor@example.invalid",
            "password": "fixture-password",
            "recipient": "operator@example.invalid",
        }))
        config.chmod(0o600)
        with patch.object(monitor.smtplib, "SMTP_SSL") as smtp:
            self.observe(0)
            self.observe(5)
            state = self.observe(10)
            self.observe(15)
            self.assertEqual(state["incident"]["notification"], "sent")
            smtp.assert_called_once()
            server = smtp.return_value.__enter__.return_value
            server.login.assert_called_once_with("monitor@example.invalid", "fixture-password")
            message = server.send_message.call_args.args[0]
            self.assertNotIn("fixture-password", message.as_string())
            self.assertEqual(json.loads(message.get_content())["desiredCommit"], DESIRED)

    def test_accepts_exact_https_bytes_and_extracts_only_the_publishable_key(self):
        self.checks.stop()
        release = self.root / "www/releases" / CURRENT
        release.mkdir(parents=True)
        expected = b"<html>fixture</html>"
        (release / "index.html").write_bytes(expected)
        env = self.private / "selfhost.env"
        env.write_text("OTHER_CREDENTIAL=fictional-private-secret\nSUPABASE_PUBLISHABLE_KEY='sb_publishable_fictional'\n")
        env.chmod(0o600)
        capabilities = b'{"edition":"internal","licence_status":"not-required"}'
        with patch.object(monitor, "probe", side_effect=[expected, b"{}", capabilities]) as probe:
            self.assertEqual(monitor.health(self.root, CURRENT), {**HEALTHY, "rest": "ok"})
            probe.assert_any_call(monitor.ORIGIN + "/backend/auth/v1/health", key="sb_publishable_fictional")
            probe.assert_any_call(monitor.ORIGIN + "/backend/rest/v1/rpc/installation_capabilities",
                                  key="sb_publishable_fictional", limit=4096)
        with patch.object(monitor, "probe", side_effect=[b"<html>different</html>", b"{}", capabilities]):
            self.assertEqual(monitor.health(self.root, CURRENT)["frontend"], "drift")


if __name__ == "__main__":
    unittest.main()
