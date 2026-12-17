# Owned synthetic sets exercise permissions, ownership, locks and retention. Native age round trips verify authenticated extraction without customer data.
import datetime as dt
import fcntl
import hashlib
import importlib.util
import io
import json
import os
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

HERE = Path(__file__).parent
spec = importlib.util.spec_from_file_location("complete_backup", HERE / "complete_backup.py")
b = importlib.util.module_from_spec(spec)
spec.loader.exec_module(b)
sys.modules.setdefault("complete_backup", b)
from create_recovery_key import classic_keygen_options

AGE = os.environ.get("AGE_TEST_BINARY") or shutil.which("age")
KEYGEN = os.environ.get("AGE_KEYGEN_TEST_BINARY") or shutil.which("age-keygen")


def fixture_disk_headroom(directory):
    """Use a fixed capacity for small recovery fixtures on any test host."""
    gib = 1024**3
    usage = shutil.disk_usage(directory)._replace(total=128 * gib, used=64 * gib, free=64 * gib)
    return patch.object(shutil, "disk_usage", return_value=usage)


# Build a minimal owned encrypted-set inventory for freshness/retention cases.
def synthetic_set(root, ordinal, *, hours=0):
    directory = root / ("20260101T0000" + str(ordinal).zfill(2) + "Z-" + str(ordinal).zfill(12))
    b.private_dir(directory)
    parts = {}
    for name in ["catalog.json.age", "globals.sql.age", "files.tar.gz.age", "database-000.dump.age", "database-001.dump.age"]:
        path = directory / name
        path.write_bytes(b"age-encryption.org/v1\nSYNTHETIC-CIPHERTEXT-FOR-RETENTION-ONLY")
        path.chmod(0o600)
        parts[name] = {"sha256": b.digest(path), "bytes": path.stat().st_size}
    stamp = (dt.datetime.now(dt.timezone.utc) - dt.timedelta(hours=hours)).isoformat()
    b.write_json(directory / "manifest.json", {"format": b.FORMAT, "status": "complete", "databaseCount": 2, "startedAt": stamp, "completedAt": stamp, "parts": parts})
    return directory


# Exercise privacy, locks, freshness and bounded retention using synthetic sets, not real instances.
class BackupSafetyTests(unittest.TestCase):
    # Create owned temporary fixture paths without reusing existing operational data.
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="luminovia-backup-test-")
        self.root = Path(self.temp.name)
        self.destination = self.root / "sets"
        b.private_dir(self.destination)
        self.portal = self.root / "portal"
        (self.portal / "www").mkdir(parents=True)
        self.backup = b.CompleteBackup(self.portal, self.destination, reserve=0, host_root=self.root / "host")

    # Remove only temporary resources created by this case.
    def tearDown(self):
        self.temp.cleanup()

    # Build fictional completed PostgreSQL proof with its exact historical source chain.
    def postgres_proof_fixture(self):
        # Fictional guard inputs: never a claim that a future engine was tested.
        self.backup.host_root = self.root / "host"
        self.backup.root = self.backup.host_root / "opt/luminovia-portal"
        source = self.backup.root / "source"
        directory = source / "supabase/migrations"
        directory.mkdir(parents=True)
        history = []
        for version, title in [("20260101000000", "first"), ("20260102000000", "second")]:
            text = "-- Fictional " + title + " SQL\n"
            (directory / (version + "_" + title + ".sql")).write_text(text)
            history.append({"version": version, "statements": [text]})
        inventory = [{"path": "supabase/migrations/20260101000000_first.sql", "sha256": hashlib.sha256(history[0]["statements"][0].encode()).hexdigest()}]
        target = "supabase/postgres:17.13.0.000@sha256:" + "a" * 64
        proof = {"schemaVersion": 1, "postgresMajor": 17, "requiresLiveDataPreflight": True, "sourceCommit": "b" * 40,
                 "sourceImage": "supabase/postgres:17.12.0.000@sha256:" + "c" * 64, "targetImage": target,
                 "migrationInventory": inventory, "migrationInventorySha256": hashlib.sha256(json.dumps(inventory, separators=(",", ":")).encode()).hexdigest(),
                 "validation": {"kind": "isolated-selfhost-upgrade-fixture", "passed": True, "migrationSourcesExact": True, "existingCredentialsAndFileExact": True, "roleAndMembershipExact": True}}
        path = source / "deploy/hostinger/selfhost/postgres-candidate-proof.json"
        path.parent.mkdir(parents=True)
        path.write_text(json.dumps(proof))
        return target, proof, path, history

    def test_future_image_requires_installed_completed_proof_and_exact_live_sources(self):
        target, proof, path, history = self.postgres_proof_fixture()
        with patch.object(self.backup, "sql", return_value="\n".join(map(json.dumps, history))):
            witness = self.backup.recovery_image_evidence(target)
            self.assertEqual(len(witness["appliedMigrationInventory"]), 2)
            self.assertEqual(witness["proofSha256"], b.digest(path))
            self.assertEqual(witness["proofPath"], "opt/luminovia-portal/source/deploy/hostinger/selfhost/postgres-candidate-proof.json")
        for invalid in [history[::-1], history + history, [dict(history[0], statements=["a", "b"])]]:
            with patch.object(self.backup, "sql", return_value="\n".join(map(json.dumps, invalid))):
                with self.assertRaisesRegex(b.BackupError, "invalid_live_migration_recovery_inventory"):
                    self.backup.recovery_image_evidence(target)
        history[1]["statements"][0] += "changed"
        with patch.object(self.backup, "sql", return_value="\n".join(map(json.dumps, history))):
            with self.assertRaisesRegex(b.BackupError, "live_migration_recovery_source_differs"):
                self.backup.recovery_image_evidence(target)

    def test_future_image_rejects_incomplete_or_rewritten_historical_proof(self):
        target, proof, path, history = self.postgres_proof_fixture()
        proof["validation"]["passed"] = False
        path.write_text(json.dumps(proof))
        with self.assertRaisesRegex(b.BackupError, "invalid_installed_postgres_recovery_proof"):
            self.backup.recovery_image_evidence(target)
        proof["validation"]["passed"] = True
        proof["migrationInventory"][0]["sha256"] = "d" * 64
        path.write_text(json.dumps(proof))
        with patch.object(self.backup, "sql", return_value="\n".join(map(json.dumps, history))):
            with self.assertRaisesRegex(b.BackupError, "postgres_recovery_proof_history_differs"):
                self.backup.recovery_image_evidence(target)

    def test_missing_future_proof_rejects_while_original_images_remain_supported(self):
        target = "supabase/postgres:17.13.0.000@sha256:" + "a" * 64
        with self.assertRaisesRegex(b.BackupError, "missing_installed_postgres_recovery_proof"):
            self.backup.recovery_image_evidence(target)
        self.assertIsNone(self.backup.recovery_image_evidence(next(iter(b.LEGACY_IMAGES))))

    def test_ciphertext_set_checksums_and_file_modes(self):
        directory = synthetic_set(self.destination, 1)
        self.assertEqual(b.verify_complete(directory)["databaseCount"], 2)
        part = directory / "globals.sql.age"
        part.write_bytes(part.read_bytes() + b"changed")
        with self.assertRaisesRegex(b.BackupError, "checksum"):
            b.verify_complete(directory)

    def test_world_readable_or_symlink_artifact_is_rejected(self):
        directory = synthetic_set(self.destination, 1)
        part = directory / "globals.sql.age"
        part.chmod(0o644)
        with self.assertRaisesRegex(b.BackupError, "unsafe_private_file"):
            b.verify_complete(directory)
        part.chmod(0o600)
        data = part.read_bytes()
        part.unlink()
        external = self.root / "external"
        external.write_bytes(data)
        part.symlink_to(external)
        with self.assertRaisesRegex(b.BackupError, "unsafe_private_file"):
            b.verify_complete(directory)

    def test_missing_database_archive_is_not_complete(self):
        directory = synthetic_set(self.destination, 1)
        manifest = json.loads((directory / "manifest.json").read_text())
        del manifest["parts"]["database-001.dump.age"]
        b.write_json(directory / "manifest.json", manifest)
        with self.assertRaisesRegex(b.BackupError, "missing_database"):
            b.verify_complete(directory)

    def test_adaptive_retention_keeps_last_valid_set(self):
        for n in [1, 2, 3]:
            synthetic_set(self.destination, n)
        free = lambda: (3 - len(b.retained_sets(self.destination))) * 100
        b.make_room(self.destination, 150, reserve=50, free_bytes=free)
        self.assertEqual(len(b.retained_sets(self.destination)), 1)
        with self.assertRaisesRegex(b.BackupError, "last_valid"):
            b.make_room(self.destination, 9999, reserve=50, free_bytes=free)
        self.assertEqual(len(b.retained_sets(self.destination)), 1)

    def test_retention_preserves_unknown_corrupt_and_external_evidence(self):
        good = synthetic_set(self.destination, 1)
        bad = synthetic_set(self.destination, 2)
        (bad / "globals.sql.age").write_text("CORRUPT")
        foreign = self.destination / "foreign-evidence"
        foreign.mkdir()
        (foreign / "keep").write_text("keep")
        linked = self.destination / "20260101T000003Z-000000000003"
        linked.symlink_to(foreign, target_is_directory=True)
        with self.assertRaises(b.BackupError):
            b.make_room(self.destination, 100, reserve=50, free_bytes=lambda: 0)
        self.assertTrue(good.exists() and bad.exists() and (foreign / "keep").exists() and linked.is_symlink())

    def test_retention_caps_at_three_valid_sets(self):
        for n in [1, 2, 3, 4, 5]:
            synthetic_set(self.destination, n)
        b.prune_after_success(self.destination, reserve=0)
        self.assertEqual([p.name[13:15] for p in b.retained_sets(self.destination)], ["03", "04", "05"])

    def test_freshness_is_verified_ciphertext_not_just_status_timestamp(self):
        directory = synthetic_set(self.destination, 1, hours=25)
        self.assertTrue(self.backup.fresh(max_age_hours=26))
        self.assertFalse(self.backup.fresh(max_age_hours=24))
        (directory / "database-000.dump.age").write_bytes(b"broken")
        self.assertFalse(self.backup.fresh(max_age_hours=26))

    def test_freshness_verifies_each_candidate_at_most_once_newest_first(self):
        oldest = synthetic_set(self.destination, 1)
        previous = synthetic_set(self.destination, 2)
        newest = synthetic_set(self.destination, 3)
        with patch.object(b, "verify_complete", wraps=b.verify_complete) as verify:
            self.assertTrue(self.backup.fresh())
            self.assertEqual([call.args[0] for call in verify.call_args_list], [newest])
            verify.reset_mock()
            (newest / "database-000.dump.age").write_bytes(b"corrupt")
            self.assertTrue(self.backup.fresh())
            self.assertEqual([call.args[0] for call in verify.call_args_list], [newest, previous])
        self.assertTrue(oldest.exists() and newest.exists())

    def test_sufficient_disk_space_needs_no_retention_verification(self):
        synthetic_set(self.destination, 1)
        with patch.object(b, "verify_complete") as verify:
            b.make_room(self.destination, 100, reserve=50, free_bytes=lambda: 150)
            verify.assert_not_called()

    def test_freshness_rejects_malformed_manifest_and_invalid_completion_times(self):
        # An update must treat unreadable, missing, unzoned and future completion evidence as no fresh recovery set.
        cases = [
            ("malformed-json", b"{not-json"),
            ("missing-time", None),
            ("invalid-time", "not-a-timestamp"),
            ("unzoned-time", dt.datetime.now().replace(tzinfo=None).isoformat()),
            ("future-time", (dt.datetime.now(dt.timezone.utc) + dt.timedelta(minutes=5)).isoformat()),
        ]
        for ordinal, (name, completion) in enumerate(cases, start=1):
            with self.subTest(case=name):
                directory = synthetic_set(self.destination, ordinal)
                manifest_path = directory / "manifest.json"
                if isinstance(completion, bytes):
                    manifest_path.write_bytes(completion)
                else:
                    manifest = json.loads(manifest_path.read_text())
                    if completion is None:
                        manifest.pop("completedAt", None)
                    else:
                        manifest["completedAt"] = completion
                    b.write_json(manifest_path, manifest)
                self.assertFalse(self.backup.fresh(max_age_hours=26))

    def test_bad_latest_timestamp_does_not_hide_an_earlier_fresh_set(self):
        previous = synthetic_set(self.destination, 1, hours=1)
        newest = synthetic_set(self.destination, 2)
        for timestamp in ("invalid-time", (dt.datetime.now(dt.timezone.utc) + dt.timedelta(hours=1)).isoformat()):
            with self.subTest(timestamp=timestamp):
                manifest = json.loads((newest / "manifest.json").read_text())
                manifest["completedAt"] = timestamp
                b.write_json(newest / "manifest.json", manifest)
                with patch.object(b, "verify_complete", wraps=b.verify_complete) as verify:
                    self.assertTrue(self.backup.fresh())
                    self.assertEqual([call.args[0] for call in verify.call_args_list], [previous])

    def test_ensure_fresh_reuses_a_capture_completed_while_waiting_for_real_lock(self):
        descriptor = os.open(self.backup.global_lock, os.O_CREAT | os.O_WRONLY, 0o600)
        try:
            self.assertFalse(self.backup.fresh())
            fcntl.flock(descriptor, fcntl.LOCK_EX | fcntl.LOCK_NB)

            def finish_competing_capture(_interval):
                synthetic_set(self.destination, 1)
                fcntl.flock(descriptor, fcntl.LOCK_UN)

            with patch.object(b.time, "sleep", side_effect=finish_competing_capture) as waited, patch.object(self.backup, "create") as create:
                self.assertEqual(self.backup.execute(ensure_fresh_hours=26), b.freshness_receipt(26))
                waited.assert_called_once()
                create.assert_not_called()
                self.backup.execute()
                create.assert_called_once()
        finally:
            os.close(descriptor)

    # Verify a copied recovery set only against a manifest pin supplied independently of that copy.
    def run_replica_verification(self, directory, pin=None, *, max_age_hours=26):
        command = [
            sys.executable,
            str(HERE / "complete_backup.py"),
            "--verify-replica",
            str(directory),
            "--max-age-hours",
            str(max_age_hours),
        ]
        if pin is not None:
            command.extend(["--manifest-sha256", pin])
        return subprocess.run(command, capture_output=True, text=True, check=False)

    def copy_replica(self, source, name):
        replica = self.root / name
        shutil.copytree(source, replica)
        return replica

    def test_replica_cli_accepts_exact_copied_ciphertext_with_independent_manifest_pin(self):
        source = synthetic_set(self.destination, 1)
        manifest_bytes = (source / "manifest.json").read_bytes()
        pin = hashlib.sha256(manifest_bytes).hexdigest()
        replica = self.copy_replica(source, "independent-reader-copy")

        result = self.run_replica_verification(replica, pin)

        self.assertEqual(result.returncode, 0, result.stderr)
        evidence = json.loads(result.stdout)
        self.assertEqual(evidence["status"], "replica_ciphertext_verified")
        self.assertEqual(evidence["manifestSha256"], pin)
        self.assertEqual(evidence["decryptionPerformed"], False)
        self.assertGreaterEqual(evidence["backupAgeSeconds"], 0)
        self.assertEqual(evidence["maxAgeHours"], 26)

    def test_replica_cli_rejects_missing_or_mismatched_manifest_pin_without_falling_through(self):
        source = synthetic_set(self.destination, 1)
        replica = self.copy_replica(source, "untrusted-reader-copy")

        missing_pin = self.run_replica_verification(replica)
        self.assertNotEqual(missing_pin.returncode, 0)
        self.assertEqual(json.loads(missing_pin.stderr)["errorCode"], "replica_manifest_pin_required")

        wrong_pin = self.run_replica_verification(replica, "0" * 64)
        self.assertNotEqual(wrong_pin.returncode, 0)
        self.assertEqual(json.loads(wrong_pin.stderr)["errorCode"], "manifest_pin_mismatch")

        malformed_pin = self.run_replica_verification(replica, "not-a-sha256")
        self.assertNotEqual(malformed_pin.returncode, 0)
        self.assertEqual(json.loads(malformed_pin.stderr)["errorCode"], "invalid_manifest_pin")

        pin_without_replica_mode = subprocess.run(
            [
                sys.executable,
                str(HERE / "complete_backup.py"),
                "--run",
                "--manifest-sha256",
                "0" * 64,
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertNotEqual(pin_without_replica_mode.returncode, 0)
        self.assertEqual(
            json.loads(pin_without_replica_mode.stderr)["errorCode"],
            "manifest_pin_requires_replica_mode",
        )

    def test_replica_cli_rejects_tampered_and_partial_copies(self):
        source = synthetic_set(self.destination, 1)
        pin = hashlib.sha256((source / "manifest.json").read_bytes()).hexdigest()
        tampered = self.copy_replica(source, "tampered-reader-copy")
        (tampered / "globals.sql.age").write_bytes(b"changed ciphertext")
        tampered_result = self.run_replica_verification(tampered, pin)
        self.assertNotEqual(tampered_result.returncode, 0)

        partial = self.copy_replica(source, "partial-reader-copy")
        (partial / "database-001.dump.age").unlink()
        partial_result = self.run_replica_verification(partial, pin)
        self.assertNotEqual(partial_result.returncode, 0)

    def test_replica_cli_rejects_stale_future_and_invalid_freshness_evidence(self):
        cases = [
            (1, "stale", dt.datetime.now(dt.timezone.utc) - dt.timedelta(hours=30)),
            (2, "future", dt.datetime.now(dt.timezone.utc) + dt.timedelta(minutes=5)),
            (3, "invalid", "not-a-timestamp"),
        ]
        for ordinal, name, completed_at in cases:
            with self.subTest(case=name):
                source = synthetic_set(self.destination, ordinal)
                replica = self.copy_replica(source, name + "-reader-copy")
                manifest_path = replica / "manifest.json"
                manifest = json.loads(manifest_path.read_text())
                manifest["completedAt"] = (
                    completed_at.isoformat()
                    if isinstance(completed_at, dt.datetime)
                    else completed_at
                )
                b.write_json(manifest_path, manifest)
                pin = hashlib.sha256(manifest_path.read_bytes()).hexdigest()

                result = self.run_replica_verification(replica, pin, max_age_hours=24)

                self.assertNotEqual(result.returncode, 0)

    def test_shared_updater_lock_excludes_backup_without_stopping_services(self):
        b.private_dir(self.backup.lock.parent)
        lock = os.open(self.backup.lock, os.O_CREAT | os.O_WRONLY, 0o600)
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            with patch.object(self.backup, "create") as create:
                with self.assertRaisesRegex(b.BackupError, "lock_busy"):
                    self.backup.execute(lock_wait=0)
                create.assert_not_called()
        finally:
            os.close(lock)

    def test_global_lock_is_first_and_blocks_all_backup_mutation(self):
        descriptor = os.open(self.backup.global_lock, os.O_CREAT | os.O_WRONLY, 0o600)
        try:
            fcntl.flock(descriptor, fcntl.LOCK_EX | fcntl.LOCK_NB)
            with patch.object(self.backup, "create") as create:
                with self.assertRaisesRegex(b.BackupError, "lock_busy"):
                    self.backup.execute(lock_wait=0)
                create.assert_not_called()
            self.assertFalse(self.backup.maintenance.exists())
        finally:
            os.close(descriptor)

    def test_updater_contention_releases_earlier_global_lock(self):
        b.private_dir(self.backup.lock.parent)
        descriptor = os.open(self.backup.lock, os.O_CREAT | os.O_WRONLY, 0o600)
        try:
            fcntl.flock(descriptor, fcntl.LOCK_EX | fcntl.LOCK_NB)
            with self.assertRaises(b.BackupError):
                self.backup.execute(lock_wait=0)
            probe = os.open(self.backup.global_lock, os.O_WRONLY)
            try:
                fcntl.flock(probe, fcntl.LOCK_EX | fcntl.LOCK_NB)
            finally:
                os.close(probe)
        finally:
            os.close(descriptor)

    def test_pending_reboot_refuses_new_backup_before_mutation(self):
        self.backup.reboot_pending.parent.mkdir(parents=True)
        self.backup.reboot_pending.write_text("coordinated reboot")
        with patch.object(self.backup, "create") as create:
            with self.assertRaisesRegex(b.BackupError, "reboot_pending"):
                self.backup.execute(lock_wait=0)
            create.assert_not_called()
        self.assertFalse(self.backup.maintenance.exists())
        self.assertEqual(self.backup.reboot_pending.read_text(), "coordinated reboot")

    def test_existing_maintenance_is_never_overwritten_or_removed(self):
        self.backup.maintenance.write_text("operator maintenance")
        with self.assertRaisesRegex(b.BackupError, "maintenance_already"):
            self.backup.quiesce()
        self.backup.resume()
        self.assertEqual(self.backup.maintenance.read_text(), "operator maintenance")

    def test_symlinked_maintenance_flag_is_not_followed(self):
        target = self.root / "unrelated"
        target.write_text("untouched")
        self.backup.maintenance.symlink_to(target)
        with self.assertRaises(b.BackupError):
            self.backup.quiesce()
        self.assertEqual(target.read_text(), "untouched")

    def test_only_previously_running_services_are_stopped_and_resumed(self):
        self.backup.containers = [{"Name": "/" + b.DB, "State": {"Running": True}}, {"Name": "/luminovia-supabase-auth-1", "State": {"Running": True}}, {"Name": "/luminovia-supabase-rest-1", "State": {"Running": False}}]
        commands = []

        def fake(arguments, **_kwargs):
            commands.append(arguments)
            if arguments[:2] == ["docker", "inspect"]:
                return json.dumps([{"State": {"Running": True, "Health": {"Status": "healthy"}}}]).encode()
            return b""

        with patch.object(b, "run", fake), patch.object(self.backup, "rows", return_value=[]):
            self.backup.quiesce()
            self.assertTrue(self.backup.flag_owned)
            self.assertEqual(stat.S_IMODE(self.backup.maintenance.lstat().st_mode), 0o600)
            self.assertEqual(self.backup.stopped, ["luminovia-supabase-auth-1"])
            self.backup.resume()
        stops = [c[-1] for c in commands if c[:2] == ["docker", "stop"]]
        starts = [c[-1] for c in commands if c[:2] == ["docker", "start"]]
        self.assertEqual(stops, ["luminovia-supabase-auth-1"])
        self.assertEqual(starts, stops)
        self.assertFalse(self.backup.maintenance.exists())
        self.assertFalse(self.backup.flag_owned)

    def test_resume_starts_auth_before_its_mail_relay(self):
        auth = "luminovia-supabase-auth-1"
        relay = "luminovia-supabase-mail-relay-1"
        self.backup.stopped = [relay, auth]
        starts = []

        def fake(arguments, **_kwargs):
            if arguments[:2] == ["docker", "start"]:
                starts.append(arguments[-1])
            if arguments[:2] == ["docker", "inspect"]:
                return json.dumps([{"State": {"Running": True}}] * 2).encode()
            return b""

        with patch.object(b, "run", fake):
            self.backup.resume()
        self.assertEqual(starts, [auth, relay])

    def test_recovery_roots_exclude_recursive_backups_keys_caches_and_live_pgdata(self):
        self.assertTrue(self.backup.excluded(self.portal / "private/update-backups/old/storage.tar"))
        self.assertTrue(self.backup.excluded(self.portal / "private/updates/staging/release/file"))
        self.assertTrue(self.backup.excluded(self.portal / "source/.local/ACCOUNTS.txt"))
        self.assertTrue(self.backup.excluded(self.portal / "private/backups/recovery.agekey"))
        self.assertFalse(self.backup.excluded(self.portal / "data/storage/legitimate-document.zip"))
        self.assertFalse(self.backup.excluded(self.portal / "private/selfhost.env"))
        self.assertFalse(
            self.backup.excluded(
                self.portal / "private/selfhost.env.notification.env"
            )
        )

    def test_capture_plan_requires_exact_installed_bytes_before_maintenance(self):
        path = self.root / "database-queries.json"
        payload = json.dumps({key: key for key in ("clients", "configuration", "settings",
                                                   "databases", "tablespaces", "journal", "summary")}).encode()
        with (patch.object(b, "PLAN_PATH", path),
              patch.object(b, "PLAN_SHA256", hashlib.sha256(payload).hexdigest()),
              patch.object(self.backup, "quiesce") as quiesce):
            with self.assertRaisesRegex(b.BackupError, "capture_plan_unavailable"):
                self.backup.create()
            path.write_bytes(payload + b" ")
            with self.assertRaisesRegex(b.BackupError, "capture_plan_integrity_failed"):
                self.backup.create()
            path.write_bytes(payload)
            self.assertEqual(b.capture_plan(), json.loads(payload))
            target = path.rename(self.root / "other")
            path.symlink_to(target)
            with self.assertRaisesRegex(b.BackupError, "capture_plan_unavailable"):
                self.backup.create()
            quiesce.assert_not_called()

    def test_capture_rejects_bad_rows_and_unsafe_connection_names_before_dump(self):
        with patch.object(b, "run") as run:
            self.backup.queries = {"databases": "fixture"}
            with self.assertRaisesRegex(b.BackupError, "unknown_capture_operation"):
                self.backup.sql("unreviewed")
            for name in [None, "", "host=elsewhere", "postgresql://remote/db", "bad\nname", "ü" * 32]:
                with self.assertRaisesRegex(b.BackupError, "invalid_capture_database"):
                    self.backup.sql("databases", database=name)
            run.assert_not_called()
        for bad in ["null", "[]", "{", '{"sizeBytes":0}', '{"name":"postgres","sizeBytes":true}',
                    '{"name":"postgres","sizeBytes":-1}', '{"name":"postgres","sizeBytes":0}\n' * 2]:
            with patch.object(self.backup, "sql", return_value=bad.strip()), self.assertRaises(b.BackupError):
                self.backup.database_inventory()

    def test_failed_quiescence_resumes_and_preserves_existing_valid_backup(self):
        valid = synthetic_set(self.destination, 1)
        b.private_dir(self.backup.control)
        (self.backup.control / "recipient.txt").write_text("age1" + "a" * 58)
        (self.backup.control / "recipient.txt").chmod(0o600)
        resumed = []

        with (fixture_disk_headroom(self.destination),
              patch.object(b, "capture_plan", return_value={"summary":"s", "clients":"c", "configuration":"c", "settings":"s", "databases":"d", "tablespaces":"t", "journal":"j"}),
              patch.object(self.backup, "inspect", return_value=next(iter(b.LEGACY_IMAGES))),
              patch.object(self.backup, "paths", return_value=([], [], [])),
              patch.object(self.backup, "rows", side_effect=lambda op: [{"name": n, "sizeBytes": 0} for n in ["postgres", "_supabase", "template1"]] if op == "databases" else []),
              patch.object(self.backup, "quiesce", side_effect=b.BackupError("controlled_failure")),
              patch.object(self.backup, "resume", side_effect=lambda: resumed.append(True))):
            with self.assertRaisesRegex(b.BackupError, "controlled_failure"):
                self.backup.create()
        self.assertEqual(resumed, [True])
        self.assertTrue(valid.exists())
        self.assertFalse(any(p.name.endswith(".partial") for p in self.destination.iterdir()))
        self.assertEqual(json.loads(self.backup.status.read_text())["status"], "failed")


# Use real age with owned temporary data to verify authenticated decryption and file bytes.
@unittest.skipUnless(AGE and KEYGEN, "Native age/age-keygen required for authenticated encryption acceptance")
class NativeEncryptionTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        crate = HERE.resolve().parents[2] / "scripts/revamp/migration-history"
        target = crate / "target"
        subprocess.run(["cargo", "+1.100.1", "build", "--locked", "--offline", "--quiet",
                        "--manifest-path", str(crate / "Cargo.toml"), "--bin", "migration-history",
                        "--target-dir", str(target)], check=True,
                       env={**os.environ, "CARGO_PROFILE_DEV_DEBUG": "0", "CARGO_INCREMENTAL": "0", "CARGO_BUILD_JOBS": "1"})
        cls.planner = target / "debug/migration-history"

    def extract(self, backup, output, pin=None, *, reject=False):
        request = {"backup": str(backup), "identity": str(self.identity), "output": str(output),
                   "age": AGE, "manifestSha256": pin}
        process = subprocess.run([self.planner, "unpack-complete"], input=json.dumps(request),
                                 capture_output=True, text=True, timeout=60)
        self.assertNotIn("FICTIONAL_RECOVERY_SECRET", process.stdout + process.stderr)
        if reject:
            self.assertNotEqual(process.returncode, 0)
            self.assertFalse(output.exists())
            return
        self.assertEqual(process.returncode, 0, process.stderr)
        result = json.loads(process.stdout)
        self.assertEqual(result["inode"], str(output.stat().st_ino))
        self.assertEqual(result["device"], str(output.stat().st_dev))
        return result

    # Create owned temporary fixture paths without reusing existing operational data.
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="luminovia-age-test-")
        self.root = Path(self.temp.name)
        disk = fixture_disk_headroom(self.root)
        self.addCleanup(disk.stop)
        disk.start()
        self.identity = self.root / "test.agekey"
        subprocess.run([KEYGEN, *classic_keygen_options(KEYGEN), "-o", str(self.identity)], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.recipient = subprocess.check_output([KEYGEN, "-y", str(self.identity)], stderr=subprocess.DEVNULL).decode().strip()

    # Remove only temporary resources created by this case.
    def tearDown(self):
        self.temp.cleanup()

    # Create only this case's synthetic recovery data, encrypted with a real age identity.
    def recovery_set(self, *, unsafe_path=False, directory=None):
        directory = self.root / "complete-set" if directory is None else directory
        b.private_dir(directory)
        source = self.root / "source-config"
        source.mkdir()
        (source / "private.env").write_bytes(b"FICTIONAL_RECOVERY_SECRET=not-for-logs\n")
        (source / "private.env").chmod(0o600)
        (source / ("z" * 120)).hardlink_to(source / "private.env")
        (source / "pointer").symlink_to(source / "private.env")
        backup = b.CompleteBackup(self.root / "portal", directory, age=AGE, reserve=0, host_root=self.root / "host")
        metadata, inventory = backup.archive_files([source], directory / "files.tar.gz.age", self.recipient)
        parts = {"files.tar.gz.age": metadata}
        for name in ["globals.sql.age", "database-000.dump.age", "database-001.dump.age"]:
            part = b.EncryptedPart(directory / name, self.recipient, age=AGE, reserve=0)
            part.write(b"Fictional component bytes\n")
            parts[name] = part.finish()
        if unsafe_path:
            inventory[0]["path"] = "../outside-extraction"
        catalog = {"format": b.FORMAT, "image": "fictional-test-image", "parts": parts, "files": inventory, "databases": [{"name": "postgres", "part": "database-000.dump.age"}, {"name": "_supabase", "part": "database-001.dump.age"}]}
        part = b.EncryptedPart(directory / "catalog.json.age", self.recipient, age=AGE, reserve=0)
        part.write(json.dumps(catalog).encode())
        all_parts = {**parts, "catalog.json.age": part.finish()}
        captured = b.utc()
        b.write_json(directory / "manifest.json", {"format": b.FORMAT, "status": "complete", "databaseCount": 2, "startedAt": captured, "completedAt": captured, "parts": {name: {"sha256": item["sha256"], "bytes": item["bytes"]} for name, item in all_parts.items()}})
        return directory

    def test_real_complete_extraction_keeps_secrets_private_and_hashes_exact(self):
        directory = self.recovery_set()
        output = self.root / "restored"
        result = self.extract(directory, output, b.digest(directory / "manifest.json"))
        self.assertEqual(result["status"], "decrypted_and_files_verified")
        catalog = json.loads((output / "catalog.json").read_text())
        secret = next(item for item in catalog["files"] if item["type"] == "file")
        restored = output / "filesystem" / secret["path"]
        self.assertEqual(hashlib.sha256(restored.read_bytes()).hexdigest(), secret["sha256"])
        self.assertEqual(stat.S_IMODE(restored.stat().st_mode), 0o600)

        report = json.loads((output / "filesystem-verification.json").read_text())
        self.assertEqual(report["linksVerified"], 2)
        hardlink = next(item for item in catalog["files"] if item["type"] == "hardlink")
        copy = output / "filesystem" / hardlink["path"]
        self.assertEqual(copy.read_bytes(), restored.read_bytes())
        self.assertFalse(copy.samefile(restored))
        pointer = next(item for item in catalog["files"] if item["type"] == "symlink")
        self.assertFalse(os.path.lexists(output / "filesystem" / pointer["path"]))

    def test_pinned_replica_remains_decryptable_when_the_source_is_gone(self):
        import recovery_reader as reader

        source = self.root / "source"
        backup = self.recovery_set(directory=source / "20260101T000000Z-aabbccddee01")
        replicas = self.root / "replicas"
        b.private_dir(replicas)
        pin = self.root / "source-pin.json"
        b.write_json(pin, reader.emit_pin(backup))
        config = self.root / "reader.json"
        b.write_json(config, {"source": str(source), "replicas": str(replicas), "pin": str(pin)})
        verified = reader.replicate(reader.load_config(config))
        self.assertFalse(verified["decryptionPerformed"])
        shutil.rmtree(source)
        output = self.root / "recovered-replica"
        result = self.extract(replicas / backup.name, output)
        self.assertEqual(result["status"], "decrypted_and_files_verified")
        catalog = json.loads((output / "catalog.json").read_text())
        file_entry, = [item for item in catalog["files"] if item["type"] == "file"]
        secret = output / "filesystem" / file_entry["path"]
        self.assertEqual(secret.read_bytes(), b"FICTIONAL_RECOVERY_SECRET=not-for-logs\n")

    def test_restore_refuses_a_changed_pinned_manifest_before_decryption(self):
        directory = self.recovery_set()
        manifest_path = directory / "manifest.json"
        pin = b.digest(manifest_path)
        manifest = json.loads(manifest_path.read_text())
        manifest["completedAt"] = "2026-01-01T04:00:00+00:00"
        b.write_json(manifest_path, manifest)
        output = self.root / "restored"
        self.extract(directory, output, pin, reject=True)

    def test_authenticated_catalog_tamper_is_rejected_and_extraction_removed(self):
        directory = self.recovery_set()
        part = directory / "catalog.json.age"
        content = bytearray(part.read_bytes())
        content[-1] ^= 1
        part.write_bytes(content)
        manifest = json.loads((directory / "manifest.json").read_text())
        manifest["parts"][part.name]["sha256"] = b.digest(part)
        b.write_json(directory / "manifest.json", manifest)
        output = self.root / "restored"
        self.extract(directory, output, reject=True)

    def test_traversal_inventory_is_rejected_without_touching_outside(self):
        directory = self.recovery_set(unsafe_path=True)
        output = self.root / "restored"
        self.extract(directory, output, reject=True)
        self.assertFalse(output.exists() or (self.root / "outside-extraction").exists())

    def test_real_authenticated_roundtrip_and_no_plaintext_dump_file(self):
        path = self.root / "globals.sql.age"
        content = b"FICTIONAL-ROLE-PASSWORD-HASH-AND-PRIVATE-CONFIG\n"
        result = b.encrypt_command([sys.executable, "-c", "import sys;sys.stdout.buffer.write(" + repr(content) + ")"], path, self.recipient, age=AGE, reserve=0)
        self.assertEqual(result["plaintextSha256"], hashlib.sha256(content).hexdigest())
        self.assertNotIn(content, path.read_bytes())
        self.assertEqual(subprocess.check_output([AGE, "-d", "-i", str(self.identity), str(path)], stderr=subprocess.DEVNULL), content)
        self.assertEqual({p.name for p in self.root.iterdir()}, {"test.agekey", "globals.sql.age"})
        data = bytearray(path.read_bytes());
        data[-1] ^= 1;
        path.write_bytes(data)
        result = subprocess.run([AGE, "-d", "-i", str(self.identity), str(path)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.assertNotEqual(result.returncode, 0)

    def test_producer_failure_leaves_no_accepted_part(self):
        path = self.root / "failed.age"
        with self.assertRaises(b.BackupError):
            b.encrypt_command([sys.executable, "-c", "import sys;sys.stdout.write('partial');sys.exit(3)"], path, self.recipient, age=AGE, reserve=0)
        self.assertFalse(path.exists() or Path(str(path) + ".partial").exists())

    def test_file_archive_preserves_bytes_modes_links_and_secret_hashes(self):
        source = self.root / "files";
        source.mkdir()
        secret = source / "selfhost.env";
        secret.write_bytes(b"FICTIONAL_SECRET=never-print-this\n");
        secret.chmod(0o600)
        (source / "link").symlink_to("selfhost.env")
        os.link(secret, source / "hardlink")
        backup = b.CompleteBackup(self.root / "portal", self.root / "backups", age=AGE, reserve=0, host_root=self.root / "host")
        path = self.root / "files.tar.gz.age"
        metadata, inventory = backup.archive_files([source], path, self.recipient)
        decrypted = subprocess.check_output([AGE, "-d", "-i", str(self.identity), str(path)], stderr=subprocess.DEVNULL)
        with tarfile.open(fileobj=io.BytesIO(decrypted), mode="r:gz") as tar:
            entries = {member.name: member for member in tar}
            for item in inventory:
                member = entries[item["path"]]
                self.assertEqual(member.mode, item["mode"])
                if member.isfile():
                    self.assertEqual(hashlib.sha256(tar.extractfile(member).read()).hexdigest(), item["sha256"])
        self.assertEqual({item["type"] for item in inventory}, {"directory", "file", "symlink", "hardlink"})
        self.assertNotIn(b"FICTIONAL_SECRET", path.read_bytes())
        self.assertEqual(metadata["plaintextSha256"], hashlib.sha256(decrypted).hexdigest())


if __name__ == "__main__":
    unittest.main()
