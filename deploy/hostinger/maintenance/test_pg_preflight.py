# Controlled process/Compose fixtures check prerequisites and private-cluster probe ordering. These unit cases do not replace the separate native image/data test.
import datetime as dt
import json
import hashlib
from unittest.mock import patch
import shutil
import tempfile
import unittest
from pathlib import Path

import pg_preflight as pg
from test_atomic_recovery import fixture_disk_headroom

QUERIES = {key: key for key in ("databases", "version", "collations", "databaseCollations", "fingerprint")}
BUNDLE = json.dumps({"preflight": QUERIES}).encode()
DATABASES = "\n".join(json.dumps({"name": name}) for name in ["_supabase", "postgres", "template1"])
PLAN_PATH = "deploy/hostinger/backups/database-queries.json"
PIN = "supabase/postgres:17.12.0.000@sha256:" + "a" * 64



# Controlled cluster/Compose inventory records start/stop/copy ordering without accessing real data.
class Fixture:
    def __init__(self, root):
        self.root = Path(root)
        for tree in (self.root, self.root / "candidate"):
            plan = tree / PLAN_PATH
            plan.parent.mkdir(parents=True)
            plan.write_bytes(BUNDLE)
        self.edge = True
        self.orphan = False
        self.candidate_databases = DATABASES
        self.data = self.root / "data/postgres"
        self.config = self.root / "docker-config"
        self.data.mkdir(parents=True)
        self.config.mkdir()
        (self.data / "PG_VERSION").write_text("17\n")
        (self.data / "fixture").write_bytes(b"original private data")
        (self.config / "key").write_bytes(b"fixture encryption key")
        (self.root / "www").mkdir()
        (self.root / "www/maintenance.enabled").write_text("maintenance")
        backup = self.root / "private/update-backups/fresh"
        backup.mkdir(parents=True)
        (backup / "manifest.json").write_text(json.dumps({"status": "complete", "createdAt": dt.datetime.now(dt.timezone.utc).isoformat()}))
        self.state = {"lastBackup": str(backup)}
        self.calls = []
        self.changed = False
        self.copy_fails = False
        self.collation_mismatch = False
        self.created_name = None
        self.environment_file = None
        self.deleted_before_files = False

    def writers(self):
        return ["auth", "rest", "realtime", "storage", "api-gw"] + (["functions"] if self.edge else [])

    def sql(self, sql, **kwargs):
        self.calls.append(("sql", kwargs.get("database", "postgres")))
        assert sql == "databases"
        return DATABASES

    def compose(self, kind, args, **kwargs):
        self.calls.append(("compose", tuple(args)))
        if args[0] == "config":
            return json.dumps({"services": {"db": {"image": PIN, "environment": {"POSTGRES_PASSWORD": "fixture-private-password"}, "command": ["postgres", "-c", "shared_buffers=128MB"]}}}).encode()
        return b""

    # Run the supplied process without a shell and preserve a real failure status.
    def command(self, args, **kwargs):
        self.calls.append(tuple(args))
        if args[:2] == ["docker", "ps"]:
            return b"fixture" if self.orphan else b""
        if args[:2] == ["docker", "inspect"]:
            assert self.edge or args[-1] != "luminovia-supabase-functions-1"
            if args[3] == "{{.State.Running}}":
                return b"false\n"
            if args[3] == "{{json .Mounts}}":
                return json.dumps([{"Destination": "/var/lib/postgresql/data", "Source": str(self.data)}, {"Destination": "/etc/postgresql-custom", "Source": str(self.config)}]).encode()
            return self.created_name.encode()
        if args[0] == "cp":
            if self.copy_fails:
                raise RuntimeError("private command failed")
            shutil.copytree(Path(args[-2]), Path(args[-1]), dirs_exist_ok=True)
        if args[:2] == ["docker", "create"]:
            self.created_name = args[args.index("--name") + 1]
            self.environment_file = Path(args[args.index("--env-file") + 1])
            assert self.environment_file.stat().st_mode & 0o777 == 0o600
            assert "fixture-private-password" not in " ".join(args)
            assert args[args.index("--network") + 1] == "none"
            assert all(str(self.data) not in args[i + 1] for i, value in enumerate(args[:-1]) if value == "--mount")
        if args[:2] == ["docker", "exec"] and "psql" in args:
            sql = kwargs["data"].decode()
            if sql == "databases":
                return self.candidate_databases.encode()
            if sql == "version":
                return b"170012\n"
            if sql == "fingerprint":
                assert "-1" in args and "default_transaction_read_only=on" in args[4]
                changed = self.changed and self.created_name is not None
                row = ("a" if changed else "b") * 64
                kwargs["output"].write(f"roles\n{row}\nroleSettings\nmemberships\npolicies\nfunctions\ntables\nend\n".encode())
                return b""
            assert sql in ("collations", "databaseCollations")
            return json.dumps({"stored": "v1", "actual": None if self.collation_mismatch else "v1"}).encode()
        if args[:2] == ["docker", "rm"]:
            self.deleted_before_files = self.environment_file.exists()
        return b""


# Exercise prerequisites and failure paths of the private same-major preflight.
class PreflightTests(unittest.TestCase):
    def setUp(self):
        digest = patch.object(pg, "PLAN_SHA256", hashlib.sha256(BUNDLE).hexdigest())
        digest.start()
        self.addCleanup(digest.stop)
        disk = fixture_disk_headroom(tempfile.gettempdir())
        self.addCleanup(disk.stop)
        disk.start()

    def test_no_edge_requires_no_running_legacy_writer(self):
        for orphan in (False, True):
            with self.subTest(orphan=orphan), tempfile.TemporaryDirectory() as directory:
                f = Fixture(directory)
                f.edge = False
                f.orphan = orphan
                if orphan:
                    with self.assertRaisesRegex(pg.PreflightError, "requires_stopped_writers"):
                        pg.run_preflight(f, f.root, PIN)
                    self.assertIsNone(f.created_name)
                else:
                    self.assertEqual(pg.run_preflight(f, f.root, PIN)["status"], "passed")

    def test_modified_or_linked_plan_stops_before_database_access(self):
        with tempfile.TemporaryDirectory() as directory:
            f = Fixture(directory)
            path = f.root / PLAN_PATH
            path.write_bytes(BUNDLE + b" ")
            for linked in (False, True):
                if linked:
                    path.unlink()
                    path.symlink_to(f.root / "candidate" / PLAN_PATH)
                with self.assertRaises(pg.PreflightError):
                    pg.run_preflight(f, f.root, PIN)
                self.assertNotIn(("sql", "postgres"), f.calls)
                self.assertNotIn(("compose", ("stop", "db")), f.calls)

    def test_different_candidate_inventory_is_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            f = Fixture(directory)
            f.candidate_databases = '{"name":"postgres"}'
            with self.assertRaisesRegex(pg.PreflightError, "candidate_database_inventory_changed"):
                pg.run_preflight(f, f.root, PIN)
            self.assertTrue(f.deleted_before_files)

    def test_catalogue_data_fails_closed(self):
        for output in ["", "null", "{}", '{"name":"host=foo"}', DATABASES + "\n" + DATABASES]:
            with self.assertRaises(pg.PreflightError):
                pg.database_names(output)
        for output in ['{"stored":null,"actual":null}', '{"stored":"x"}', "invalid"]:
            with self.assertRaises(pg.PreflightError):
                pg.verify_collations(output)

    def test_rejected_native_stream_cannot_retry_with_legacy_consumer(self):
        with tempfile.TemporaryDirectory() as directory:
            f = Fixture(directory)
            with self.assertRaises(pg.PreflightError):
                pg.fingerprint(f, ["/usr/bin/false"], "fingerprint", pg.DB, "postgres")
            self.assertEqual(len([args for args in f.calls if "psql" in args]), 1)

    def test_major_and_mutable_images_refused(self):
        for image in ["supabase/postgres:latest", PIN.replace(":17.", ":18.")]:
            with self.assertRaises(pg.PreflightError):
                pg.validate_image(image)

    def test_actual_private_copy_is_isolated_and_original_database_resumed_first(self):
        with tempfile.TemporaryDirectory() as directory:
            f = Fixture(directory)
            proof = pg.run_preflight(f, f.root / "candidate", PIN)
            self.assertEqual(proof["status"], "passed")
            self.assertEqual(proof["databasesChecked"], 3)
            self.assertTrue(proof["sourceClusterNeverMounted"])
            self.assertEqual((f.data / "fixture").read_bytes(), b"original private data")
            self.assertTrue(f.deleted_before_files)
            self.assertFalse(f.environment_file.exists())
            self.assertLess(f.calls.index(("compose", ("up", "-d", "--wait", "db"))), next(i for i, item in enumerate(f.calls) if item[:2] == ("docker", "create")))

    def test_changed_roles_or_collations_refuse_candidate_and_cleanup(self):
        for attribute in ["changed", "collation_mismatch"]:
            with self.subTest(attribute=attribute), tempfile.TemporaryDirectory() as directory:
                f = Fixture(directory)
                setattr(f, attribute, True)
                with self.assertRaises(pg.PreflightError):
                    pg.run_preflight(f, f.root, PIN)
                self.assertTrue(f.deleted_before_files)
                self.assertFalse(f.environment_file.exists())
                self.assertEqual((f.data / "fixture").read_bytes(), b"original private data")

    def test_copy_failure_always_restarts_old_database(self):
        with tempfile.TemporaryDirectory() as directory:
            f = Fixture(directory)
            f.copy_fails = True
            with self.assertRaises(RuntimeError):
                pg.run_preflight(f, f.root, PIN)
            self.assertIn(("compose", ("up", "-d", "--wait", "db")), f.calls)
            self.assertIsNone(f.created_name)

    def test_external_tablespace_is_refused_before_database_stop(self):
        with tempfile.TemporaryDirectory() as directory:
            f = Fixture(directory)
            (f.data / "external").symlink_to("/outside")
            with self.assertRaises(pg.PreflightError):
                pg.run_preflight(f, f.root, PIN)
            self.assertNotIn(("compose", ("stop", "db")), f.calls)

    def test_maintenance_and_fresh_backup_are_mandatory(self):
        for missing in ["maintenance", "backup"]:
            with self.subTest(missing=missing), tempfile.TemporaryDirectory() as directory:
                f = Fixture(directory)
                if missing == "maintenance":
                    (f.root / "www/maintenance.enabled").unlink()
                else:
                    f.state["lastBackup"] = str(f.root / "outside")
                with self.assertRaises(pg.PreflightError):
                    pg.run_preflight(f, f.root, PIN)
                self.assertNotIn(("compose", ("stop", "db")), f.calls)


if __name__ == "__main__":
    unittest.main()