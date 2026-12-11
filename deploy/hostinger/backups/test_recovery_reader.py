"""Exercise reader paths and failure handling with disposably generated sets."""

import fcntl
import json
import os
import shutil
import subprocess
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

from test_complete_backup import fixture_disk_headroom, synthetic_set

import recovery_reader as reader
from complete_backup import BackupError, private_dir, write_json


class RecoveryReaderTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix="luminovia-reader-test-")
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        disk = fixture_disk_headroom(self.root)
        self.addCleanup(disk.stop)
        disk.start()
        self.source = self.root / "source"
        self.replicas = self.root / "replicas"
        self.pin = self.root / "authorised-pin.json"
        self.identity = self.root / "separate-fixture.agekey"
        self.identity.touch(mode=0o600)
        private_dir(self.source)
        private_dir(self.replicas)
        self.config_path = self.root / "reader.json"
        self.update_config()

    def update_config(self, **changes):
        values = {"source": str(self.source), "replicas": str(self.replicas), "pin": str(self.pin),
                  "identity": str(self.identity), **changes}
        write_json(self.config_path, values)

    def publish(self, ordinal, *, hours=0):
        backup = synthetic_set(self.source, ordinal, hours=hours)
        receipt = reader.emit_pin(backup)
        write_json(self.pin, receipt)
        return backup, receipt

    def operation(self, name):
        return reader.run_operation(reader.load_config(self.config_path), name, getattr(reader, name))

    def test_exact_purpose_limited_copy_and_idempotency_with_source_offline(self):
        source, receipt = self.publish(1)
        unrelated = source / "plaintext-is-not-an-artifact.txt"
        unrelated.touch(mode=0o600)
        self.identity.unlink()
        evidence = self.operation("replicate")
        self.assertEqual(evidence["manifestSha256"], receipt["manifestSha256"])
        self.assertFalse(evidence["decryptionPerformed"])
        replica = self.replicas / source.name
        self.assertEqual(replica.stat().st_mode & 0o777, 0o700)
        self.assertEqual({path.name for path in replica.iterdir()}, {path.name for path in source.iterdir()} - {unrelated.name})
        for path in replica.iterdir():
            self.assertEqual(path.stat().st_mode & 0o777, 0o600)
            self.assertEqual(path.read_bytes(), (source / path.name).read_bytes())
        original_inode = replica.stat().st_ino
        shutil.rmtree(self.source)
        self.assertEqual(self.operation("replicate")["backup"], source.name)
        self.assertEqual(replica.stat().st_ino, original_inode)

    def test_rejects_mismatched_pin_damaged_ciphertext_and_stale_sets(self):
        first, first_receipt = self.publish(1)
        self.operation("replicate")
        previous = (self.replicas / "verified-replica.json").read_bytes()
        second, second_receipt = self.publish(2)
        write_json(self.pin, {**second_receipt, "manifestSha256": first_receipt["manifestSha256"]})
        with self.assertRaisesRegex(BackupError, "manifest_pin_mismatch"):
            self.operation("replicate")
        write_json(self.pin, second_receipt)
        ciphertext = second / "files.tar.gz.age"
        ciphertext.write_bytes(ciphertext.read_bytes()[:-1] + b"X")
        with self.assertRaisesRegex(BackupError, "ciphertext_checksum_mismatch"):
            self.operation("replicate")
        stale, _ = self.publish(3, hours=30)
        with self.assertRaisesRegex(BackupError, "replica_backup_stale"):
            self.operation("replicate")
        self.assertEqual((self.replicas / "verified-replica.json").read_bytes(), previous)
        self.assertTrue((self.replicas / first.name).exists())
        self.assertFalse((self.replicas / second.name).exists())
        self.assertFalse((self.replicas / stale.name).exists())
        self.assertFalse(list(self.replicas.glob(".incoming-*")))
        self.assertEqual(json.loads((self.replicas / "last-replicate-attempt.json").read_text())["errorCode"], "replica_backup_stale")

    def test_pin_cannot_rewind_latest_and_replica_damage_never_overwrites(self):
        newer, newer_pin = self.publish(2)
        self.operation("replicate")
        older, _ = self.publish(1, hours=1)
        with self.assertRaisesRegex(BackupError, "reader_rejects_older_backup_pin"):
            self.operation("replicate")
        self.assertFalse((self.replicas / older.name).exists())
        write_json(self.pin, newer_pin)
        replica_part = self.replicas / newer.name / "catalog.json.age"
        replica_part.write_bytes(b"not a ciphertext archive")
        with self.assertRaisesRegex(BackupError, "invalid_ciphertext_header"):
            self.operation("replicate")
        self.assertEqual(replica_part.read_bytes(), b"not a ciphertext archive")

    def test_untrusted_paths_and_explicit_low_space_preserve_existing_sets(self):
        self.update_config(pin=str(self.source / "untrusted.json"))
        with self.assertRaisesRegex(BackupError, "must_be_separate"):
            reader.load_config(self.config_path)
        self.update_config()
        self.publish(1)
        self.operation("replicate")
        self.publish(2)
        with patch.object(reader.shutil, "disk_usage", return_value=SimpleNamespace(free=10)):
            with self.assertRaisesRegex(BackupError, "reader_insufficient_disk_replicas_preserved"):
                self.operation("replicate")
        self.pin.unlink()
        other = self.root / "untrusted-receipt.json"
        other.touch(mode=0o600)
        self.pin.symlink_to(other)
        with self.assertRaisesRegex(BackupError, "reader_path_cannot_be_a_symbolic_link"):
            reader.load_config(self.config_path)

    def test_lock_prevents_overlapping_attempts(self):
        self.publish(1)
        self.operation("replicate")
        attempt = self.replicas / "last-replicate-attempt.json"
        prior = attempt.read_bytes()
        with (self.replicas / "replicate.lock").open("rb+") as held:
            fcntl.flock(held, fcntl.LOCK_EX | fcntl.LOCK_NB)
            with self.assertRaisesRegex(BackupError, "reader_replicate_already_running"):
                self.operation("replicate")
        self.assertEqual(attempt.read_bytes(), prior)

    def test_drill_uses_pinned_replica_without_source_and_preserves_last_pass(self):
        source, _ = self.publish(1)
        verified = self.operation("replicate")
        self.pin.unlink()
        shutil.rmtree(self.source)

        def verify_native_runner(args, **kwargs):
            self.assertEqual(Path(args[3]), self.replicas / source.name)
            self.assertEqual(Path(args[5]), self.identity)
            self.assertEqual(args[6], "--report")
            self.assertEqual(args[-2:], ["--manifest-sha256", verified["manifestSha256"]])
            self.assertEqual(kwargs["stdout"], subprocess.DEVNULL)
            self.assertEqual(kwargs["stderr"], subprocess.DEVNULL)
            write_json(Path(args[7]), {"status": "passed", "databases": 2})
            return subprocess.CompletedProcess(args, 0)

        with (patch.object(reader.subprocess, "run", side_effect=verify_native_runner),
              patch.object(reader, "verify_replica", side_effect=AssertionError("native drill owns ciphertext verification"))):
            self.assertEqual(self.operation("drill")["manifestSha256"], verified["manifestSha256"])
        restored = self.replicas / "verified-restore.json"
        previous = restored.read_bytes()
        with patch.object(reader.subprocess, "run", return_value=subprocess.CompletedProcess([], 1)):
            with self.assertRaisesRegex(BackupError, "isolated_native_restore_failed"):
                self.operation("drill")
        self.assertEqual(restored.read_bytes(), previous)
        self.assertFalse(list(self.replicas.glob(".drill-*")))
        self.assertEqual(json.loads((self.replicas / "last-drill-attempt.json").read_text())["status"], "failed")

    def test_monitor_requires_verified_current_bytes_and_uses_safe_error_codes(self):
        stdout, stderr = StringIO(), StringIO()
        arguments = ["reader", "check-fresh", "--config", str(self.config_path)]
        previous_umask = os.umask(0o077)
        self.addCleanup(os.umask, previous_umask)
        with patch("sys.argv", arguments), redirect_stdout(stdout), redirect_stderr(stderr):
            self.assertEqual(reader.main(), 1)
        self.assertEqual(json.loads(stderr.getvalue()), {"status": "failed", "errorCode": "no_verified_replica"})
        source, _ = self.publish(1)
        self.operation("replicate")
        with patch("sys.argv", arguments), redirect_stdout(stdout), redirect_stderr(stderr):
            self.assertEqual(reader.main(), 0)
        self.assertEqual(json.loads(stdout.getvalue())["backup"], source.name)
        (self.replicas / source.name / "files.tar.gz.age").unlink()
        stderr = StringIO()
        with patch("sys.argv", arguments), redirect_stdout(stdout), redirect_stderr(stderr):
            self.assertEqual(reader.main(), 1)
        self.assertEqual(json.loads(stderr.getvalue())["errorCode"], "reader_io_or_metadata_failure")


if __name__ == "__main__":
    unittest.main()
