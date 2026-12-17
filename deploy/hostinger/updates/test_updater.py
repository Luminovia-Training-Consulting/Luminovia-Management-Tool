# Isolated updater cases use fictional releases and temporary installations. FakeUpdater records external mutations while archive, filesystem, locking and state transitions remain real local operations.
"""Offline update-policy and real archive/filesystem/lock regression tests."""

import copy
import fcntl
import hashlib
from functools import cache
import io
import json
import os
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

import updater as u

COMMIT = "a" * 40
OLD = "b" * 40
PIN = "example/service:1.2.3@sha256:" + "c" * 64
KEY = "sb_publishable_" + "d" * 32


def fixture_disk_headroom(directory):
    """Keep simulated release admission independent of the test host's disk size."""
    gib = 1024**3
    usage = shutil.disk_usage(directory)._replace(total=128 * gib, used=64 * gib, free=64 * gib)
    return patch.object(u.shutil, "disk_usage", return_value=usage)


def sha(data):
    return hashlib.sha256(data).hexdigest()


# Build a synthetic release/archive whose bytes and manifest can be varied deliberately.
def fixture(directory, *, extra=None, members=None):
    files = {
        "site/index.html": b"<html>current CMS release</html>",
        "site/assets/app-abc123.js": b"console.log('immutable public code')",
        "deploy/hostinger/compose.yml": b"services: {}\n",
        "deploy/hostinger/Caddyfile": b"{$PORTAL_DOMAIN} { respond 200 }\n",
        "deploy/hostinger/selfhost/compose.yml": b"services: {}\n",
        "supabase/migrations/20261116120000_add_example.sql": b"BEGIN;\nCREATE TABLE public.example(id integer);\nCOMMIT;\n",
    }
    files.update(extra or {})
    manifest = {
        "schemaVersion": 1,
        "repository": u.REPOSITORY,
        "branch": "main",
        "commit": COMMIT,
        "archiveSha256": "0" * 64,
        "files": [{"path": name, "size": len(data), "sha256": sha(data)} for name, data in files.items()],
        "migrations": [{"version": name.rsplit("/", 1)[1][:14], "path": name, "sha256": sha(data)} for name, data in files.items() if name.startswith("supabase/migrations/")],
        "runtime": {"postgresMajor": 17, "reviewed": True, "images": [{"service": "db", "image": "supabase/postgres:17.12.0@sha256:" + "c" * 64}]},
        "publicBuild": {"apiUrl": "https://cms.luminovia.org/backend", "publishableKeySha256": sha(KEY.encode())},
    }
    archive = Path(directory) / "release.tar.gz"
    with tarfile.open(archive, "w:gz") as output:
        for name, data in files.items():
            info = tarfile.TarInfo(name)
            info.size = len(data)
            output.addfile(info, io.BytesIO(data))
        for info, data in members or []:
            output.addfile(info, io.BytesIO(data) if data is not None else None)
    manifest["archiveSha256"] = u.digest(archive)
    return archive, manifest, files


# Create only this case's temporary installation tree.
@cache
def plan_bytes():
    crate = Path(__file__).resolve().parents[3] / "scripts/revamp/migration-history"
    return subprocess.check_output(["cargo", "run", "--frozen", "--quiet", "--", "capture-plan"], cwd=crate)


def queries():
    return u.verified_queries(json.loads(plan_bytes())["updater"])


def instance(directory):
    root = Path(directory) / "instance"
    root.mkdir(mode=0o700)
    (root / "private").mkdir(mode=0o700)
    (root / "private/selfhost.env").write_text("SUPABASE_PUBLIC_URL='https://cms.luminovia.org/backend'\nSUPABASE_PUBLISHABLE_KEY='" + KEY + "'\nPORTAL_APP_ORIGIN='https://cms.luminovia.org'\n")
    (root / "source").mkdir()
    (root / "www/releases/bootstrap/assets").mkdir(parents=True)
    (root / "www/releases/bootstrap/index.html").write_text("old release")
    os.symlink("releases/bootstrap", root / "www/current")
    return root


# Populate the known old runtime inventory so byte comparisons can distinguish update modes.
def installed_runtime(root, files):
    for name, contents in files.items():
        if name.startswith("site/"):
            continue
        destination = root / "control/updater.py" if name == u.CONTROLLER else root / "source" / name
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_bytes(contents)


# Inject download responses without mutating an actual release or server.
def network_candidate(updater, archive, manifest):
    u.atomic_json(updater.state_file, {"bootstrapApproved": True})
    updater.candidate = lambda: {"status": "candidate", "commit": COMMIT, "assets": {"cms-release.json": "manifest", "cms-release.tar.gz": "archive"}}
    updater.main_commit = lambda: COMMIT

    def download(url, destination, limit):
        if url == "manifest":
            Path(destination).write_text(json.dumps(manifest))
        else:
            shutil.copy2(archive, destination)

    updater.download = download


# Record external system/Docker operations while keeping the real updater state machine active.
class FakeUpdater(u.Updater):
    def __init__(self, root):
        super().__init__(root)
        self._queries = queries()
        self.calls = []
        self.fail_health_once = False
        self.image_change = False
        self.busy = False
        self.collations = []
        self.pending = []
        self.fail_checkpoint_restore = False
        self.fail_public_health = False

    def os_updates_busy(self):
        return self.busy

    def plan_migrations(self, tree, manifest):
        self.calls.append("migration-plan")
        return self.pending

    def verify_runtime(self, tree, manifest):
        return self.image_change, self.image_change

    def preflight_space(self, tree):
        self.calls.append("space-check")

    def require_migration_headroom(self):
        self.calls.append("migration-headroom")

    def backup(self, commit):
        self.calls.append("backup")
        return self.root / "private/update-backups/fixture"

    def compose(self, kind, arguments, *, tree=None):
        self.calls.append((kind, tuple(arguments)))
        return b"{}"

    def sql(self, source, **kwargs):
        self.calls.append("sql")
        return ""

    def collation_guard(self, manifest):
        self.calls.append("collation-check")

    def create_checkpoint(self, tree):
        self.calls.append("checkpoint")
        self.assert_maintenance = self.maintenance.exists()
        return {"fixture": True}

    def restore_checkpoint(self, tree, checkpoint, *, public_unblocked, restart_old_runtime, verify_health):
        self.calls.append("restore-checkpoint")
        if public_unblocked or not self.maintenance.exists() or self.fail_checkpoint_restore:
            raise u.UpdateError("checkpoint_restore_failed")
        restart_old_runtime()
        verify_health()

    def verify_postgres_guard(self, tree, pin):
        self.calls.append("guard-review")

    def postgres_preflight(self, tree, manifest, pin):
        self.calls.append("postgres-preflight")
        return {"status": "passed"}

    def health(self, env, expected_index=None, *, private_api=False):
        self.calls.append("health")
        self.calls.append("private-health" if private_api else "public-health")
        if self.fail_public_health and not private_api:
            raise u.UpdateError("public_api_health_failed")
        if self.fail_health_once:
            self.fail_health_once = False
            raise u.UpdateError("static_release_health_failed")


# Archive cases exercise actual temporary bytes and dangerous entries before installation writes.
class NativeCheckpointTests(unittest.TestCase):
    def test_owner_requires_explicit_pin_and_rejects_downgrade(self):
        with tempfile.TemporaryDirectory() as root:
            host = u.Updater(root)
            self.assertIsNone(host.checkpoint_owner({}))
            host.state["checkpointOwner"] = "runtime-checkpoint-v3"
            with self.assertRaisesRegex(u.UpdateError, "unknown_checkpoint_owner"):
                host.checkpoint_owner({"PORTAL_RUST_CHECKPOINT_SHA256": "a" * 64})
            host.state["checkpointOwner"] = "runtime-checkpoint-v2"
            with self.assertRaises(u.UpdateError):
                host.checkpoint_owner({})
            with patch.object(u.NativeRelease, "database_guard", return_value="/guard"), patch.object(host, "command") as command:
                command.return_value = b"old"
                env = {"PORTAL_RUST_CHECKPOINT_SHA256": "a" * 64}
                with self.assertRaises(u.UpdateError):
                    host.checkpoint_owner(env)
                command.return_value = b"runtime-checkpoint-v2\n"
                with self.assertRaisesRegex(u.UpdateError, "native_update_backup_program_required"):
                    host.checkpoint_owner(env)
                command.side_effect = [b"runtime-checkpoint-v2\n", b"update-backup-v1\n"]
                self.assertEqual(host.checkpoint_owner(env), "a" * 64)
                command.assert_called_with(["/guard", "--update-backup-version"], timeout=15)

    def test_native_backup_constrains_receipt_and_never_retries_legacy(self):
        with tempfile.TemporaryDirectory() as root:
            host = u.Updater(root)
            host.checkpoint_pin = "a" * 64
            commit = "b" * 40
            directory = "20260810T121212Z-" + commit[:12] + "-12345678"
            receipt = {"directory": directory, "commit": commit, "status": "complete"}
            with patch.object(u.NativeRelease, "database_guard", return_value="/guard"), \
                    patch.object(host, "legacy_backup") as legacy, patch.object(host, "command") as command:
                command.return_value = json.dumps(receipt).encode()
                self.assertEqual(host.backup(commit), host.private / "update-backups" / directory)
                self.assertEqual(command.call_args.args[0], ["/guard", "--update-backup"])
                self.assertEqual(json.loads(command.call_args.kwargs["data"]), {"commit": commit, "no_edge": False})
                for change in ({"commit": "c" * 40}, {"directory": "../" + directory}, {"status": "partial"}):
                    command.return_value = json.dumps(receipt | change).encode()
                    with self.assertRaisesRegex(u.UpdateError, "invalid_native_backup_receipt"):
                        host.backup(commit)
                legacy.assert_not_called()

    def test_checkpoint_rejects_mismatched_receipt_without_loading_any_python_adapter(self):
        with tempfile.TemporaryDirectory() as root:
            host = u.Updater(root)
            host.checkpoint_pin = "a" * 64
            host.state["lastBackup"] = root
            with patch.object(u.NativeRelease, "database_guard", return_value="/guard"), patch.object(host, "command") as command, patch.object(host, "runtime_helper") as legacy:
                command.return_value = json.dumps({"id": "a" * 32, "status": "complete"})
                token = host.create_checkpoint(None)
                self.assertEqual(token, "a" * 32)
                self.assertEqual(command.call_args.args[0], ["/guard", "--runtime-checkpoint"])
                command.return_value = json.dumps({"id": "b" * 32, "status": "released"})
                with self.assertRaises(u.UpdateError):
                    host.checkpoint_step("release", "released", token)
                command.side_effect = u.UpdateError("failed")
                with self.assertRaises(u.UpdateError):
                    host.create_checkpoint(None)
                legacy.assert_not_called()

    def test_conditional_restore_waits_for_private_health_and_never_accepts_public_writes(self):
        with tempfile.TemporaryDirectory() as root:
            host = u.Updater(root)
            host.checkpoint_pin = "a" * 64
            for unblocked, healthy in [(True, True), (False, False), (False, True)]:
                calls = []
                def restore():
                    host.restore_checkpoint(None, "b" * 32, public_unblocked=unblocked,
                        restart_old_runtime=lambda: calls.append("start"),
                        verify_health=lambda: calls.append("health") or healthy)
                with patch.object(host, "compose", side_effect=lambda kind, args: calls.append(kind)), patch.object(
                    host, "checkpoint_step", side_effect=lambda action, *_: calls.append(action)):
                    if unblocked or not healthy:
                        with self.assertRaises(u.UpdateError):
                            restore()
                    else:
                        restore()
                expected = ["backend", "web", "restore", "start", "health"]
                self.assertEqual(calls, [] if unblocked else expected + (["confirm"] if healthy else []))


class NativeSocketTests(unittest.TestCase):
    def test_engine_change_uses_only_the_pinned_binary_and_private_input(self):
        image = "supabase/postgres:17.12@sha256:" + "a" * 64
        manifest = {"runtime": {"images": [{"service": "db", "image": image}]}}
        settings = {"image": image, "environment": {"POSTGRES_PASSWORD": "private-fixture"}}
        updater = object.__new__(u.Updater)
        updater.state = {"lastBackup": "/private/fixture"}
        updater.native_only = None
        with patch.object(u.NativeRelease, "database_guard", return_value="/approved") as guard, \
                patch.object(updater, "command") as command, patch.object(updater, "compose") as compose:
            compose.return_value = json.dumps({"services": {"db": settings}})
            command.return_value = b"unexpected"
            with self.assertRaises(u.UpdateError):
                updater.verify_postgres_guard("/stage", "pin")
            command.return_value = b"postgres-preflight-v1\n"
            updater.verify_postgres_guard("/stage", "pin")
            command.return_value = json.dumps({"status": "passed", "candidateImage": image})
            updater.postgres_preflight("/stage", manifest, "pin")
            guard.assert_called_with("pin")
            self.assertEqual(command.call_args.args[0], ["/approved", "--postgres-preflight"])
            self.assertEqual(json.loads(command.call_args.kwargs["data"])["settings"], settings)
            command.return_value = json.dumps({"status": "passed", "candidateImage": "other"})
            with self.assertRaises(u.UpdateError):
                updater.postgres_preflight("/stage", manifest, "pin")

    def test_operator_pin_and_guard_protocol(self):
        release = object.__new__(u.NativeRelease)
        release.socket_logins = ("luminovia_reader",)
        release.guard_digest = "a" * 64
        guard = SimpleNamespace(parents=[], lstat=lambda: SimpleNamespace(
            st_uid=0, st_nlink=1, st_mode=0o100700))
        with patch.object(u, "Path", return_value=guard), patch.object(u, "digest") as digest, patch.object(release, "host", create=True) as host:
            digest.return_value = "b" * 64
            with self.assertRaises(u.UpdateError):
                release.check_socket()
            host.command.assert_not_called()
            digest.return_value = release.guard_digest
            host.command.return_value = b""
            with self.assertRaises(u.UpdateError):
                release.check_socket()
            host.command.return_value = b"native-database-socket-v1\n"
            release.check_socket()
            host.command.assert_called_with(
                [str(guard), "--database-socket", "--check", "luminovia_reader"], timeout=120)


class ArchiveTests(unittest.TestCase):
    def test_real_archive_verifies_every_byte_without_extractall(self):
        with tempfile.TemporaryDirectory() as directory:
            archive, manifest, files = fixture(directory)
            destination = Path(directory) / "extracted"
            u.unpack_verified(archive, manifest, destination)
            for name, data in files.items():
                self.assertEqual((destination / name).read_bytes(), data)
            self.assertEqual(destination.stat().st_mode & 0o777, 0o700)

    def test_traversal_symlink_hardlink_extra_and_duplicates_are_rejected(self):
        for name, kind, link in [("../escape", tarfile.REGTYPE, ""), ("site/link", tarfile.SYMTYPE, "/etc/passwd"), ("site/hard", tarfile.LNKTYPE, "site/index.html"), ("site/unlisted", tarfile.REGTYPE, ""), ("site/index.html", tarfile.REGTYPE, "")]:
            with self.subTest(name=name, kind=kind), tempfile.TemporaryDirectory() as directory:
                info = tarfile.TarInfo(name)
                info.type, info.linkname = kind, link
                data = b"malicious" if kind == tarfile.REGTYPE else None
                info.size = len(data) if data else 0
                archive, manifest, _ = fixture(directory, members=[(info, data)])
                with self.assertRaises(u.UpdateError):
                    u.unpack_verified(archive, manifest, Path(directory) / "out")
                self.assertFalse((Path(directory) / "escape").exists())

    def test_private_environment_and_manifest_hash_drift_fail_before_writes(self):
        with tempfile.TemporaryDirectory() as directory:
            archive, manifest, _ = fixture(directory)
            for path in ("site/.env", "deploy/hostinger/private/key", "/absolute", "site/../key", "site\\private"):
                bad = copy.deepcopy(manifest)
                bad["files"][0]["path"] = path
                with self.assertRaises(u.UpdateError):
                    u.validate_manifest(bad)
            bad = copy.deepcopy(manifest)
            bad["files"][0]["sha256"] = "e" * 64
            with self.assertRaisesRegex(u.UpdateError, "hash_mismatch"):
                u.unpack_verified(archive, bad, Path(directory) / "hash-out")
            bad = copy.deepcopy(manifest)
            bad["archiveSha256"] = "e" * 64
            with self.assertRaisesRegex(u.UpdateError, "archive_hash"):
                u.unpack_verified(archive, bad, Path(directory) / "archive-out")

    def test_manifest_paths_obey_the_package_builder_length_boundary(self):
        # The fixture isolates the updater parser; no archive extraction or installation writes occur.
        with tempfile.TemporaryDirectory() as directory:
            _, manifest, _ = fixture(directory)
            maximum = copy.deepcopy(manifest)
            valid_path = "site/" + "a" * (u.MAX_RELEASE_PATH - len("site/"))
            maximum["files"].append({"path": valid_path, "size": 0, "sha256": sha(b"")})
            u.validate_manifest(maximum)

            # Supplementary characters use two UTF-16 code units in the packager.
            unicode_boundary = "site/" + "a" * (u.MAX_RELEASE_PATH - len("site/") - 2) + "😀"
            self.assertTrue(u.allowed_path(unicode_boundary))
            self.assertFalse(u.allowed_path(unicode_boundary + "a"))

            for suffix in ("a", "a" * 64 * 1024):
                with self.subTest(extra_characters=len(suffix)):
                    oversized = copy.deepcopy(manifest)
                    oversized["files"][0]["path"] = (
                        "site/" + "a" * (u.MAX_RELEASE_PATH - len("site/")) + suffix
                    )
                    with self.assertRaisesRegex(u.UpdateError, "unsafe_release_path"):
                        u.validate_manifest(oversized)

    def test_package_binds_only_the_known_external_relay_source(self):
        with tempfile.TemporaryDirectory() as directory:
            extra = {"scripts/mail-relay.py": b"print('fictional relay fixture')"}
            archive, manifest, _ = fixture(directory, extra=extra)
            output = Path(directory) / "verified"
            u.unpack_verified(archive, manifest, output)
            self.assertEqual((output / "scripts/mail-relay.py").read_bytes(), extra["scripts/mail-relay.py"])
            self.assertFalse(u.allowed_path("scripts/another-relay.py"))

    def test_wrong_build_key_and_postgres_major_are_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            _, manifest, _ = fixture(directory)
            updater = u.Updater(instance(directory))
            updater.verify_public_build(manifest)
            manifest["publicBuild"]["publishableKeySha256"] = "f" * 64
            with self.assertRaisesRegex(u.UpdateError, "configuration_mismatch"):
                updater.verify_public_build(manifest)
            manifest["runtime"]["postgresMajor"] = 18
            with self.assertRaisesRegex(u.UpdateError, "major"):
                u.validate_manifest(manifest)

    def test_retired_antivirus_service_is_not_part_of_the_runtime_manifest(self):
        with tempfile.TemporaryDirectory() as directory:
            _, manifest, _ = fixture(directory)
            manifest["runtime"]["images"].append({"service": "clamav", "image": "clamav/clamav@sha256:" + "1" * 64})
            with self.assertRaisesRegex(u.UpdateError, "service"):
                u.validate_manifest(manifest)


# Check exact historical source, SQL quoting and conservative automatic migration limits.
class MigrationTests(unittest.TestCase):
    def test_compatibility_probes_validate_complete_inventory(self):
        clean = '["postgres",true,false,null,"current"]'
        changed = '["cms",true,false,"previous",null]'
        self.assertEqual(u.compatibility_collations(clean), [])
        self.assertEqual(u.compatibility_collations(clean + "\n" + changed), ["cms"])
        for bad in ["", changed, clean + "\n" + clean, "[]", "{}", clean.replace("true", "1"),
                    clean + "\n" + changed.replace("cms", "host=elsewhere")]:
            with self.assertRaises(u.UpdateError):
                u.compatibility_collations(bad)

    def test_installed_probe_plan_is_pinned_before_execution(self):
        with tempfile.TemporaryDirectory() as directory:
            host = u.Updater(instance(directory))
            path = host.source / u.CAPTURE_PLAN
            path.parent.mkdir(parents=True)
            data = json.loads(plan_bytes())
            data["updater"]["history"] += " "
            path.write_text(json.dumps(data))
            with patch.object(host, "sql") as execute:
                for read in [host.current_history, host.database_bytes, host.collation_changes]:
                    with self.assertRaisesRegex(u.UpdateError, "unverified_updater_queries"):
                        read()
                path.unlink()
                path.symlink_to(host.root / "private/selfhost.env")
                with self.assertRaisesRegex(u.UpdateError, "invalid_updater_queries"):
                    host.current_history()
                execute.assert_not_called()

    def test_journal_rejects_untrusted_identity_and_changed_insert(self):
        source = "BEGIN;\nSELECT 1;\nCOMMIT;\n"
        for version, name in [("20261116120000", "x'"), ("2026111612000'", "x")]:
            with self.assertRaisesRegex(u.UpdateError, "invalid_migration_identity"):
                u.migration_sql(source, version, name, queries=queries())
        plan = queries()
        plan["record"][0] += " "
        with self.assertRaisesRegex(u.UpdateError, "unverified_updater_queries"):
            u.migration_sql(source, "20261116120000", "x", queries=plan)

    def test_native_probes_require_exact_batch_and_cannot_use_legacy_queries(self):
        release = SimpleNamespace(verification_stage="stage", verify_storage_facts=lambda *_: b"altered")
        with self.assertRaisesRegex(u.UpdateError, "unverified_database_probes"):
            u.DatabaseProbes(release)
        with tempfile.TemporaryDirectory() as directory:
            host = u.Updater(instance(directory))
            host.native_only = SimpleNamespace(storage_only=True)
            with patch.object(host, "sql") as sql:
                for check in [host.database_bytes, host.collation_changes]:
                    with self.assertRaisesRegex(u.UpdateError, "missing_database_probes"):
                        check()
                sql.assert_not_called()

    def test_collation_approval_and_recheck(self):
        runtime = {"collationReindexApproved": True, "collationDatabases": ["postgres"]}
        with tempfile.TemporaryDirectory() as directory:
            host = u.Updater(instance(directory))
            for bad in ["postgres://remote", "host=elsewhere", "wrong", "db\n"]:
                with patch.object(host, "collation_changes", return_value=[bad]), patch.object(host, "sql") as sql:
                    with self.assertRaisesRegex(u.UpdateError, "collation_rebuild_requires"):
                        host.collation_guard({"runtime": dict(runtime, collationDatabases=["postgres", bad] if bad != "wrong" else ["postgres"])})
                    sql.assert_not_called()
            for remaining in [[], ["postgres"]]:
                with patch.object(host, "collation_changes", side_effect=[["postgres"], remaining]), patch.object(host, "sql") as sql:
                    if remaining:
                        with self.assertRaisesRegex(u.UpdateError, "collation_rebuild_not_confirmed"):
                            host.collation_guard({"runtime": runtime})
                    else:
                        host.collation_guard({"runtime": runtime})
                    self.assertEqual(sql.call_count, 2)
                    first, second = sql.call_args_list
                    self.assertEqual(first.args, ('REINDEX DATABASE "postgres";',))
                    self.assertEqual(first.kwargs, {"database": "postgres", "user": "supabase_admin"})
                    self.assertEqual(second.args, ('ALTER DATABASE "postgres" REFRESH COLLATION VERSION;',))
                    self.assertEqual(second.kwargs, {"user": "supabase_admin"})

    def test_schedules_reject_unverified_queries_and_invalid_identity_before_database_access(self):
        installation = "76e94c94-b3fb-45b7-84c1-faf3ee7f52a1"
        candidate = SimpleNamespace(
            strict=SimpleNamespace(storage_only=True, installation=installation),
            identity_login="identity_fixture", verification_stage=Path("/fixture"),
            host=SimpleNamespace(command=lambda *_a, **_kw: self.fail("unexpected database access")),
            verify_storage_facts=lambda *_args: b"unreviewed")
        with self.assertRaisesRegex(u.UpdateError, "unverified_schedule_query"):
            u.NativeRelease.verify_schedules(candidate)
        candidate.identity_login = "not a login"
        with self.assertRaisesRegex(u.UpdateError, "invalid_native_identity_scope"):
            u.NativeRelease.verify_schedules(candidate)

    def test_storage_verifier_cannot_choose_the_database_command(self):
        with tempfile.TemporaryDirectory() as root:
            stage = Path(root)
            gateway = stage / "deploy/hostinger/Caddyfile"
            gateway.parent.mkdir(parents=True)
            gateway.write_text("fixture")
            manifest = {"files": [], "migrations": [], "installedMigrationPrefix": u.KVM_PREFIX}
            for unexpected in [b"", b"unexpected", None, b"\xff"]:
                def verify(_stage, payload, action):
                    if action == "--verify-storage-routes":
                        return b"native-ingress-v1"
                    self.assertEqual(action, "--emit-storage-history")
                    self.assertEqual(payload, "")
                    return unexpected
                candidate = SimpleNamespace(
                    strict=None, verify_storage_facts=verify,
                    host=SimpleNamespace(command=lambda *_a, **_kw: self.fail("unverified query executed")))
                with self.assertRaisesRegex(u.UpdateError, "unverified_storage_history_query"):
                    u.NativeRelease.verify_baseline(candidate, stage, manifest)

    @classmethod
    def setUpClass(cls):
        crate = Path(__file__).resolve().parents[3] / "scripts/revamp/migration-history"
        cls.sources = json.loads(subprocess.check_output([
            "cargo", "run", "--frozen", "--quiet", "--example", "archived_test_sources",
        ], cwd=crate))

    def test_history_retains_whole_sources_and_rejects_ambiguous_versions(self):
        version, source = "20261213161000", "line 1\r\nline 2\u2028line 3"
        row = json.dumps({"version": version, "statements": [source]})
        def read(raw):
            return u.Updater.current_history(SimpleNamespace(sql=lambda query: raw, updater_queries=queries()))
        self.assertEqual(read(""), {})
        self.assertEqual(read(row), {version: source})
        for raw in [row + "\n" + row, "invalid", "null", "{}"]:
            with self.assertRaisesRegex(u.UpdateError, "invalid_installed_migration_history"):
                read(raw)
        for values in [None, [], [None], [source, "extra"], [[source]], source]:
            with self.assertRaisesRegex(u.UpdateError, "invalid_installed_migration_history"):
                read(json.dumps({"version": version, "statements": values}))

    def test_forward_release_requires_every_exact_installed_source(self):
        history = {file[:14]: source for file, source in self.sources.items()}
        manifest = {"installedMigrationPrefix": dict(u.KVM_PREFIX), "migrations": []}
        with tempfile.TemporaryDirectory() as directory:
            updater = u.Updater(instance(directory))
            def plan(applied):
                return updater.migration_inventory(directory, manifest, applied)
            self.assertEqual(plan(history), [])
            later = "20261213170000"
            source = "BEGIN;\nCREATE TABLE example(id integer);\nCOMMIT;\n"
            path = f"{later}_example.sql"
            (Path(directory) / path).write_text(source)
            manifest["migrations"] = [{"version": later, "path": path}]
            self.assertEqual(plan(history), [(later, "example", source)])
            self.assertEqual(plan({**history, later: source}), [])
            with self.assertRaisesRegex(u.UpdateError, "applied_migration_source_drift"):
                plan({**history, later: source + " "})
            manifest["migrations"] = []
            version = next(iter(history))
            with self.assertRaisesRegex(u.UpdateError, "installed_migration_prefix_mismatch"):
                plan({**history, version: history[version] + " "})
            with self.assertRaisesRegex(u.UpdateError, "installed_migration_prefix_mismatch"):
                plan({})
            with self.assertRaisesRegex(u.UpdateError, "release_would_remove_applied_migration"):
                plan({**history, "20261213170000": "later"})
            with self.assertRaisesRegex(u.UpdateError, "invalid_installed_migration_prefix"):
                u.check_prefix(manifest, [version])
            manifest["installedMigrationPrefix"]["count"] -= 1
            with self.assertRaisesRegex(u.UpdateError, "invalid_installed_migration_prefix"):
                plan(history)

    def test_released_unwrapped_migrations_keep_exact_history(self):
        for version, name in (
            ("20261123021230", "job_material_archiving"),
            ("20261126205000", "lms_portfolio_lifecycle"),
            ("20261202120839", "delivery_details_for_standard_learners"),
            ("20261203143000", "english_default_profile_locale"),
            ("20261203143100", "exact_company_request_read"),
        ):
            with self.subTest(name=name):
                source = self.sources[f"{version}_{name}.sql"]
                command = u.migration_sql(source, version, name, operator_reviewed=True, queries=queries())
                self.assertTrue(command.startswith("BEGIN;\nSET LOCAL lock_timeout"))
                self.assertEqual(command.count(source), 1)
                self.assertEqual(command.count(source.encode().hex()), 1)
                self.assertTrue(command.endswith("COMMIT;\n"))
                with self.assertRaisesRegex(u.UpdateError, "migration_requires_single_transaction"):
                    u.migration_sql(source + "\n-- altered", version, name, operator_reviewed=True, queries=queries())
    def test_wrapping_keeps_required_operator_review(self):
        for name in (
            "20261202120839_delivery_details_for_standard_learners.sql",
            "20261203143000_english_default_profile_locale.sql",
        ):
            with self.subTest(name=name):
                with self.assertRaisesRegex(u.UpdateError, "migration_requires_operator_review"):
                    u.compatible_migration(self.sources[name])


    def test_sql_quoting_history_and_advisory_lock_preserve_exact_source(self):
        source = "-- begin; in a comment must not receive the lock\nBEGIN;\nCREATE FUNCTION public.example() RETURNS text LANGUAGE sql AS $$ SELECT 'regexp$' || 'delete from examples' $$;\nGRANT SELECT, UPDATE, DELETE ON public.example_table TO authenticated;\nCOMMIT;\n"
        command = u.migration_sql(source, "20261116120000", "example", queries=queries())
        self.assertTrue(command.startswith("-- begin; in a comment must not receive the lock\nBEGIN;\nSET LOCAL lock_timeout"))
        self.assertIn("SET LOCAL statement_timeout = 180000;", command)
        self.assertIn("SET LOCAL transaction_timeout = 240000;", command)
        self.assertLess(command.index("SET LOCAL lock_timeout"), command.index("SELECT pg_catalog.pg_advisory"))
        self.assertIn(source.encode().hex(), command)
        self.assertIn("regexp$'", command)
        self.assertTrue(command.endswith("COMMIT;\n"))

    def test_lexer_ignores_transaction_tokens_in_supported_quoted_regions(self):
        # Exercise PostgreSQL comments, escaped/doubled string delimiters,
        # quoted identifiers and tagged dollar bodies without hiding SQL outside them.
        source = r"""BEGIN;
-- COMMIT; inside a line comment is inert
/* outer comment /* nested ROLLBACK; comment */ still inert */
SELECT 'COMMIT;''still text', E'ROLLBACK;\'still text', "COMMIT;";
SELECT $body$COMMIT; $inner$ROLLBACK;$inner$ $body$;
COMMIT;
"""
        self.assertEqual(len(u.migration_statements(source)), 2)
        u.compatible_migration(source)
        u.reviewed_transaction(source)

    def test_identifier_suffix_cannot_open_a_dollar_quote_and_hide_commit(self):
        # PostgreSQL requires whitespace between an identifier and a dollar quote.
        # The classifier must see this actual COMMIT instead of masking it as a body.
        source = "BEGIN;\nSELECT 1 AS foo$tag$;\nCOMMIT;\nSELECT $tag$body$tag$;\nCOMMIT;\n"
        with self.assertRaisesRegex(u.UpdateError, "migration_requires_operator_review"):
            u.compatible_migration(source)
        with self.assertRaisesRegex(u.UpdateError, "reviewed_migration_transaction_escape"):
            u.reviewed_transaction(source)

    def test_transaction_control_corpus_covers_start_and_prepared_controls(self):
        # Prepared transaction controls are transaction escapes even when their
        # optional PREPARED clause follows the control keyword.
        commands = ["START TRANSACTION", "COMMIT PREPARED 'x'", "ROLLBACK PREPARED 'x'"]
        for command in commands:
            with self.subTest(command=command), self.assertRaises(u.UpdateError):
                u.compatible_migration("BEGIN;\n" + command + ";\nCOMMIT;\n")
            with self.subTest(reviewed_command=command), self.assertRaises(u.UpdateError):
                u.reviewed_transaction("BEGIN;\n" + command + ";\nCOMMIT;\n")

    def test_reviewed_and_automatic_paths_preserve_the_same_transaction_envelope(self):
        opening = "-- Fictional migration\nbegin transaction;"
        source = opening + "\nselect ';';\ncommit;\n"
        for operator_reviewed in (False, True):
            with self.subTest(operator_reviewed=operator_reviewed):
                command = u.migration_sql(source, "20261116120000", "example", operator_reviewed=operator_reviewed, queries=queries())
                self.assertTrue(command.startswith(opening + "\nSET LOCAL lock_timeout"))
                self.assertIn("SELECT pg_catalog.pg_advisory_xact_lock", command)
                self.assertIn(source.encode().hex(), command)
                self.assertTrue(command.endswith("COMMIT;\n"))
                with self.assertRaisesRegex(u.UpdateError, "migration_transaction_delimiters_require_own_lines"):
                    u.migration_sql("BEGIN; SELECT 1; COMMIT;", "20261116120000", "example", operator_reviewed=operator_reviewed, queries=queries())

    def test_short_remaining_batch_budget_caps_statement_and_transaction(self):
        source = "BEGIN;\nSELECT 1;\nCOMMIT;\n"
        command = u.migration_sql(source, "20261116120000", "example", transaction_timeout_ms=500, queries=queries())
        self.assertIn("SET LOCAL statement_timeout = 500;", command)
        self.assertIn("SET LOCAL transaction_timeout = 500;", command)
        self.assertIn(source.encode().hex(), command)
        for invalid in (0, -1, 240001, "0"):
            with self.subTest(invalid=invalid), self.assertRaisesRegex(u.UpdateError, "invalid_migration_transaction_budget"):
                u.migration_sql(source, "20261116120000", "example", transaction_timeout_ms=invalid, queries=queries())

    def test_destructive_and_multi_transaction_sql_requires_review(self):
        commands = ["DELETE FROM profiles", "UPDATE profiles SET active=false", "TRUNCATE profiles", "DROP TABLE profiles", "ALTER TABLE profiles DROP COLUMN id", "ALTER TABLE profiles ALTER COLUMN id TYPE text", "DO $$ BEGIN DELETE FROM profiles; END $$", "WITH removed AS (DELETE FROM profiles RETURNING id) SELECT * FROM removed", "COMMIT; BEGIN", "SET standard_conforming_strings=off"]
        for command in commands:
            with self.subTest(command=command), self.assertRaises(u.UpdateError):
                u.compatible_migration("BEGIN;\n" + command + ";\nCOMMIT;\n")
        u.compatible_migration("BEGIN;\nCREATE TABLE example(id text CHECK(id <> 'DROP TABLE example'));\nCREATE POLICY own_delete ON example FOR DELETE USING(true);\nCOMMIT;\n")
        u.compatible_migration("BEGIN;\nALTER TABLE example ADD COLUMN description text;\nCOMMIT;\n")

    def test_applied_sources_must_exist_unchanged_and_no_quota_reset(self):
        with tempfile.TemporaryDirectory() as directory:
            archive, manifest, files = fixture(directory)
            target = Path(directory) / "unpacked"
            u.unpack_verified(archive, manifest, target)
            updater = u.Updater(instance(directory))
            version = manifest["migrations"][0]["version"]
            source = files[manifest["migrations"][0]["path"]].decode()
            updater.current_history = lambda: {version: source}
            self.assertEqual(updater.plan_migrations(target, manifest), [])
            updater.current_history = lambda: {version: source + "-- changed"}
            with self.assertRaisesRegex(u.UpdateError, "source_drift"):
                updater.plan_migrations(target, manifest)
            updater.current_history = lambda: {"20261116130000": source}
            with self.assertRaisesRegex(u.UpdateError, "remove_applied"):
                updater.plan_migrations(target, manifest)


# GitHub fixtures prove exact current main and immutable release identity; CI status is deliberately not consulted.
class ReleaseTests(unittest.TestCase):
    def test_release_redirects_reject_downgrades_and_untrusted_hosts(self):
        # Exercise the redirect policy directly without making external requests.
        handler = u.SafeRedirect()
        request = u.urllib.request.Request(
            "https://github.com/" + u.REPOSITORY + "/releases/download/fixture/archive"
        )
        for target in (
            "http://github.com/" + u.REPOSITORY + "/releases/download/fixture/archive",
            "https://attacker.example.invalid/releases/download/fixture/archive",
        ):
            with self.subTest(target=target), self.assertRaisesRegex(
                u.UpdateError, "unsafe_release_redirect"
            ):
                handler.redirect_request(request, None, 302, "Found", {}, target)

    def test_release_redirects_allow_the_https_asset_cdn(self):
        # A real GitHub download may leave github.com for its approved asset CDN.
        handler = u.SafeRedirect()
        target = "https://release-assets.githubusercontent.com/fixture/archive"
        request = u.urllib.request.Request(
            "https://github.com/" + u.REPOSITORY + "/releases/download/fixture/archive"
        )

        redirected = handler.redirect_request(
            request, None, 302, "Found", {}, target
        )

        self.assertEqual(redirected.full_url, target)

    def test_release_asset_urls_reject_http_and_cross_host_variants(self):
        # The candidate must use the exact HTTPS repository/tag/asset URL before download.
        with tempfile.TemporaryDirectory() as directory:
            updater = u.Updater(instance(directory))
            tag = "cms-dev-" + COMMIT
            expected = (
                "https://github.com/"
                + u.REPOSITORY
                + "/releases/download/"
                + tag
                + "/cms-release.tar.gz"
            )
            release = {
                "tag_name": tag,
                "immutable": True,
                "assets": [
                    {
                        "name": name,
                        "state": "uploaded",
                        "browser_download_url": (
                            "https://github.com/"
                            + u.REPOSITORY
                            + "/releases/download/"
                            + tag
                            + "/"
                            + name
                        ),
                    }
                    for name in ("cms-release.tar.gz", "cms-release.json")
                ],
            }

            def api(path, *, missing_ok=False):
                if path == "/branches/main":
                    return {"commit": {"sha": COMMIT}}
                if path == "/releases/tags/" + tag:
                    return release
                if path == "/git/ref/tags/" + tag:
                    return {"object": {"type": "commit", "sha": COMMIT}}
                raise AssertionError("Unexpected GitHub API path: " + path)

            updater.api = api
            for unsafe in (
                expected.replace("https://", "http://", 1),
                expected.replace("github.com", "attacker.example.invalid", 1),
            ):
                with self.subTest(asset_url=unsafe):
                    release["assets"][0]["browser_download_url"] = unsafe
                    with self.assertRaisesRegex(
                        u.UpdateError, "missing_or_unsafe_release_asset"
                    ):
                        updater.candidate()

    def test_immutable_current_main_release_is_eligible_without_ci_results(self):
        with tempfile.TemporaryDirectory() as directory:
            updater = u.Updater(instance(directory))
            tag = "cms-dev-" + COMMIT
            release = {"tag_name": tag, "immutable": True, "assets": [{"name": name, "state": "uploaded", "browser_download_url": "https://github.com/" + u.REPOSITORY + "/releases/download/" + tag + "/" + name} for name in ("cms-release.tar.gz", "cms-release.json")]}
            run = {"head_sha": COMMIT, "head_branch": "main", "event": "push", "status": "completed", "conclusion": "success", "path": ".github/workflows/ci.yml"}
            calls = []

            def api(path, *, missing_ok=False):
                calls.append(path)
                if path.startswith("/releases/tags/"):
                    return release
                if path == "/branches/main":
                    return {"commit": {"sha": COMMIT}}
                if path.startswith("/git/ref"):
                    return {"object": {"type": "commit", "sha": COMMIT}}
                if path.startswith("/actions/"):
                    raise AssertionError("The automatic updater must ignore CI status.")
                raise AssertionError("Unexpected GitHub API path: " + path)

            updater.api = api
            self.assertEqual(updater.candidate()["status"], "candidate")
            self.assertEqual(calls, ["/branches/main", "/releases/tags/" + tag, "/git/ref/tags/" + tag])
            release["immutable"] = False
            with self.assertRaisesRegex(u.UpdateError, "immutable"):
                updater.candidate()

    def test_current_and_failed_sha_use_only_one_api_poll(self):
        with tempfile.TemporaryDirectory() as directory:
            updater = u.Updater(instance(directory))
            calls = []
            updater.api = lambda path: calls.append(path) or {"commit": {"sha": COMMIT}}
            updater.state = {"currentCommit": COMMIT}
            self.assertEqual(updater.candidate()["status"], "current")
            updater.state = {"failedCommit": COMMIT}
            self.assertEqual(updater.candidate()["status"], "failed_release_suppressed")
            self.assertEqual(len(calls), 2)
            self.assertEqual(calls, ["/branches/main", "/branches/main"])

    def test_reordered_release_list_cannot_hide_exact_current_main_release(self):
        with tempfile.TemporaryDirectory() as directory:
            updater = u.Updater(instance(directory))
            releases = [{"tag_name": "cms-dev-" + OLD, "immutable": True}, {"tag_name": "cms-dev-" + COMMIT, "immutable": True}]
            current = releases[1]
            current["assets"] = [{"name": name, "state": "uploaded", "browser_download_url": "https://github.com/" + u.REPOSITORY + "/releases/download/" + current["tag_name"] + "/" + name} for name in ("cms-release.tar.gz", "cms-release.json")]
            calls = []

            def api(path, *, missing_ok=False):
                calls.append(path)
                if path == "/branches/main":
                    return {"commit": {"sha": COMMIT}}
                if path == "/releases?per_page=5":
                    return releases  # The live failure's older-first ordering.
                if path.startswith("/releases/tags/"):
                    return next((item for item in releases if path.endswith(item["tag_name"])), None)
                if path.startswith("/git/ref"):
                    return {"object": {"type": "commit", "sha": COMMIT}}
                raise AssertionError("Unexpected GitHub API path: " + path)

            updater.api = api
            self.assertEqual(updater.candidate()["commit"], COMMIT)
            self.assertNotIn("/releases?per_page=5", calls)
            self.assertEqual(len(calls), 3)

    def test_missing_exact_release_404_is_normal_waiting_but_other_errors_fail(self):
        with tempfile.TemporaryDirectory() as directory:
            updater = u.Updater(instance(directory))
            missing = u.urllib.error.HTTPError(u.API + "/releases/tags/cms-dev-" + COMMIT, 404, "Not Found", {}, None)
            main = io.BytesIO(json.dumps({"commit": {"sha": COMMIT}}).encode())
            with patch.object(updater.opener, "open", side_effect=[main, missing]):
                self.assertEqual(updater.candidate(), {"status": "waiting_for_main_release", "commit": COMMIT})
            forbidden = u.urllib.error.HTTPError(u.API + "/releases/tags/cms-dev-" + COMMIT, 403, "Forbidden", {}, None)
            with patch.object(updater.opener, "open", side_effect=forbidden):
                with self.assertRaisesRegex(u.UpdateError, "github_request_failed"):
                    updater.api("/releases/tags/cms-dev-" + COMMIT, missing_ok=True)
            with patch.object(updater.opener, "open", side_effect=missing):
                with self.assertRaisesRegex(u.UpdateError, "github_request_failed"):
                    updater.api("/branches/main")


# Verify the actual operator CLI against temporary on-disk records and an active release link.
class InstalledReleaseTests(unittest.TestCase):
    def inspect(self, root, *options):
        return subprocess.run(
            [sys.executable, u.__file__, "--installed", "--root", str(root), *options],
            capture_output=True, text=True, timeout=5,
        )

    def assert_refused(self, root, code):
        result = self.inspect(root)
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertEqual(json.loads(result.stdout), {"status": "failed", "failureCode": code})

    def test_reports_only_the_installed_version_and_sha_without_changing_files(self):
        with tempfile.TemporaryDirectory() as directory:
            root = instance(directory)
            updater = u.Updater(root)
            u.atomic_json(updater.state_file, {"currentCommit": OLD, "failedCommit": COMMIT, "status": "failed", "lastBackup": "private fixture path"})
            lock = updater.control / "updater.lock"
            lock.touch(mode=0o600)
            (root / "www/releases/bootstrap/index.html").parent.rename(root / "www/releases" / OLD)
            updater.promote("releases/" + OLD)
            state_before = updater.state_file.read_bytes()
            result = self.inspect(root)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(json.loads(result.stdout), {"status": "installed", "version": "cms-dev-" + OLD, "commit": OLD})
            self.assertEqual(updater.state_file.read_bytes(), state_before)
            self.assertEqual(lock.read_bytes(), b"")
            self.assertEqual(os.readlink(root / "www/current"), "releases/" + OLD)
            incompatible = self.inspect(root, "--once")
            self.assertEqual(incompatible.returncode, 2)

    def test_refuses_to_guess_when_installation_changes_or_evidence_is_unavailable(self):
        with tempfile.TemporaryDirectory() as directory:
            root = instance(directory)
            updater = u.Updater(root)
            self.assert_refused(root, "installation_not_initialized")
            self.assertFalse(updater.control.exists())
            u.atomic_json(updater.state_file, {"currentCommit": COMMIT})
            lock = updater.control / "updater.lock"
            lock.touch(mode=0o600)
            with lock.open("rb+") as stream:
                fcntl.flock(stream, fcntl.LOCK_EX)
                self.assert_refused(root, "installation_update_running")
            self.assert_refused(root, "installation_release_mismatch")
            updater.promote("releases/" + COMMIT)
            self.assert_refused(root, "installation_release_missing")
            release = root / "www/releases" / COMMIT
            release.mkdir()
            (release / "index.html").symlink_to("../bootstrap/index.html")
            self.assert_refused(root, "installation_release_missing")
            updater.maintenance.touch()
            self.assert_refused(root, "installation_maintenance_active")
            updater.maintenance.unlink()
            u.atomic_json(updater.state_file, {"currentCommit": COMMIT, "manualRecoveryRequired": True})
            self.assert_refused(root, "installation_recovery_required")
            u.atomic_json(updater.state_file, {"currentCommit": COMMIT.upper()})
            self.assert_refused(root, "installation_state_invalid")

    def test_never_reads_a_symlinked_or_nonprivate_state_file(self):
        with tempfile.TemporaryDirectory() as directory:
            root = instance(directory)
            updater = u.Updater(root)
            u.atomic_json(updater.state_file, {"currentCommit": COMMIT})
            lock = updater.control / "updater.lock"
            lock.touch(mode=0o600)
            updater.state_file.chmod(0o644)
            self.assert_refused(root, "installation_evidence_not_private")
            target = updater.control / "other.json"
            updater.state_file.rename(target)
            updater.state_file.symlink_to(target)
            self.assert_refused(root, "installation_evidence_unavailable")


# Exercise ordering, rollback and mutation fences of the real updater state machine in owned local file trees.
class InstallationTests(unittest.TestCase):
    def setUp(self):
        disk = fixture_disk_headroom(tempfile.gettempdir())
        self.addCleanup(disk.stop)
        disk.start()

    def test_activation_inventory_excludes_omitted_workers_and_rejects_duplicate_history(self):
        with tempfile.TemporaryDirectory() as directory:
            host = FakeUpdater(instance(directory))
            host.native_only = SimpleNamespace(storage_only=True, no_edge=True)
            excluded = "scripts/mail-relay.py"
            kept = "supabase/functions/accounts/index.ts"
            files = [{"path": name, "size": 0, "sha256": "0"*64} for name in (kept, excluded)]
            facts, _ = host.release_facts({"files": files}, {excluded})

            def verify(stage, payload, command):
                self.assertEqual(command, "--plan-activation-v2")
                self.assertEqual(json.loads(payload)["files"], [[kept, False]])
                return b'{"delivery":[],"edge":["supabase/functions/accounts/index.ts"],"plan":"activation-v1 full 0 0"}'

            native = SimpleNamespace(verify_storage_facts=verify)
            result = host.activation_plan("stage", native, facts, False, [], False, "old")
            self.assertEqual(result, ("full", False, False, [kept], {"delivery": [], "edge": [kept]}))
            host.state["installedRuntimeFiles"] = [kept, kept]
            with self.assertRaisesRegex(u.UpdateError, "invalid_installed_runtime_inventory"):
                host.release_facts({"files": files}, {excluded})

    def test_controller_rejects_forged_or_incomplete_ownership(self):
        relay = "scripts/mail-relay.py"
        edge = "supabase/functions/files/index.ts"
        files = [relay, edge]
        valid = {"delivery": [relay], "edge": [edge], "plan": "activation-v1 full 1 0"}
        wire = lambda value: json.dumps(value, separators=(",", ":"), sort_keys=True).encode()
        self.assertEqual(u.Updater.activation_inventory(wire(valid), files)[:3], ("full", True, False))
        for bad in [wire(dict(valid, edge=[])), wire(dict(valid, delivery=[edge])),
                    wire(dict(valid, edge=[edge, edge])), wire(dict(valid, edge=["../private/key"])),
                    wire(dict(valid, plan="activation-v1 full 1 0\n")), wire(dict(valid, extra=True)),
                    b'{"edge":[],' + wire(valid)[1:], b"activation-v1 full 1 0\n"]:
            with self.assertRaisesRegex(u.UpdateError, "invalid_native_activation_plan"):
                u.Updater.activation_inventory(bad, files)

    def test_capture_upgrade_requires_recorded_unchanged_source_and_replacement(self):
        for owned, unchanged, replacing in [(True, True, True), (False, True, True),
                                             (True, False, True), (True, True, False)]:
            with self.subTest(case=(owned, unchanged, replacing)), tempfile.TemporaryDirectory() as directory:
                host = FakeUpdater(instance(directory))
                host.native_only = SimpleNamespace(storage_only=True, no_edge=True)
                host.state["installedRuntimeFiles"] = [u.OLD_SUMMARY] if owned else []
                old = host.source / u.OLD_SUMMARY
                old.parent.mkdir(parents=True, exist_ok=True)
                old.write_bytes(b"original")
                tree = Path(directory) / "release"
                new = tree / u.CAPTURE_PLAN
                new.parent.mkdir(parents=True)
                new.write_bytes(b"fixture")
                files = [{"path": u.CAPTURE_PLAN, "sha256": u.digest(new)}] if replacing else []
                rollback = Path(directory) / "old"
                original = {}
                with patch.object(u, "OLD_SUMMARY_HASH", u.digest(old)):
                    if not unchanged:
                        old.write_bytes(b"operator change")
                    host.copy_runtime(tree, {"files": files}, rollback, original, omitted=set(), deferred={})
                self.assertEqual(old.exists(), not (owned and unchanged and replacing))
                host.rollback_runtime(original, rollback)
                self.assertEqual(old.read_bytes(), b"original" if unchanged else b"operator change")
                self.assertFalse((host.source / u.CAPTURE_PLAN).exists())

    def test_native_compose_retires_only_recorded_unmodified_initializer(self):
        db = "deploy/hostinger/supabase/upstream/volumes/db/"
        names = [db + file for file in ("webhooks.sql", "logs.sql", "pooler.sql")]
        root = Path(__file__).resolve().parents[3]
        for name in names:
            self.assertEqual(u.digest(root / name), u.NATIVE_COMPOSE_RETIREMENTS[name])
        for schema, installed, edited in [(5, True, False), (4, True, False),
                                           (5, False, False), (5, True, True)]:
            with self.subTest(schema=schema, installed=installed, edited=edited), tempfile.TemporaryDirectory() as directory:
                host = FakeUpdater(instance(directory))
                host.native_only = SimpleNamespace(storage_only=True, no_edge=True)
                release = Path(directory) / "release"
                build = release / u.NativeRelease.PREFIX / "build.json"
                build.parent.mkdir(parents=True)
                profile = {"schemaVersion": schema}
                if schema == 5:
                    profile["composeOwner"] = "native-compose-v1"
                build.write_text(json.dumps(profile))
                # _supabase must still be retained even if absent from the incoming set.
                retained = db + "_supabase.sql"
                host.state["installedRuntimeFiles"] = [retained] + (names if installed else [])
                (host.source / db).mkdir(parents=True, exist_ok=True)
                for name in names + [retained]:
                    data = (root / name).read_bytes() + (b"-- local change" if edited and name != retained else b"")
                    (host.source / name).write_bytes(data)
                original = {}
                host.copy_runtime(release, {"files": []}, Path(directory) / "old",
                                  original, omitted=set(), deferred={})
                self.assertEqual((host.source / retained).read_bytes(), (root / retained).read_bytes())
                if schema == 5 and installed and not edited:
                    self.assertEqual(original, dict.fromkeys(names, True))
                    for name in names:
                        self.assertFalse((host.source / name).exists())
                        self.assertEqual((Path(directory) / "old" / name).read_bytes(), (root / name).read_bytes())
                else:
                    self.assertEqual(original, {})
                    for name in names:
                        self.assertEqual((host.source / name).read_bytes(),
                                         (root / name).read_bytes() + (b"-- local change" if edited else b""))

    def test_compose_edits_remain_deferred_until_original_bytes_return(self):
        with tempfile.TemporaryDirectory() as directory:
            host = FakeUpdater(instance(directory))
            host.native_only = SimpleNamespace(storage_only=True, no_edge=True)
            name = "deploy/hostinger/supabase/upstream/volumes/db/logs.sql"
            original = (Path(__file__).resolve().parents[3] / name).read_bytes()
            target = host.source / name
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(original + b"-- local")
            host.state["installedRuntimeFiles"] = [name]
            deferred = {}
            with patch.object(host, "native_compose_tree", return_value=True):
                host.copy_runtime(directory, {"files": []}, Path(directory) / "old",
                                  {}, omitted=set(), deferred=deferred)
            self.assertEqual(deferred, {name: u.NATIVE_COMPOSE_RETIREMENTS[name]})
            host.state = {"installedRuntimeFiles": [], "deferredEdgeHashes": deferred}
            self.assertEqual(host.deferred_edge_files(set(), set(), False), ({}, []))
            self.assertEqual(host.deferred_edge_files(set(), {name}, True), ({}, []))
            self.assertEqual(host.deferred_edge_files(set(), set(), True), (deferred, [(name, False)]))
            item = {"path": name, "size": len(original), "sha256": u.NATIVE_COMPOSE_RETIREMENTS[name]}
            with self.assertRaisesRegex(u.UpdateError, "reintroduced_runtime_file_locally_modified"):
                host.release_facts({"files": [item]}, set())
            self.assertEqual(target.read_bytes(), original + b"-- local")
            target.write_bytes(original)
            host.guard_reintroduced_file(item)
            retry, observations = host.deferred_edge_files(set(), set(), True)
            self.assertEqual(observations, [(name, True)])
            with patch.object(host, "native_compose_tree", return_value=True):
                host.copy_runtime(directory, {"files": []}, Path(directory) / "retry",
                                  {}, omitted=set(), deferred=retry)
            self.assertFalse(target.exists())
            self.assertEqual(retry, {})
            self.assertEqual((Path(directory) / "retry" / name).read_bytes(), original)
            host.state["deferredEdgeHashes"] = {name: "0" * 64}
            with self.assertRaisesRegex(u.UpdateError, "invalid_installed_edge_inventory"):
                host.deferred_edge_files(set(), set(), True)

    def test_restored_file_cannot_be_ignored_by_candidate(self):
        with tempfile.TemporaryDirectory() as directory:
            host = FakeUpdater(instance(directory))
            host.native_only = SimpleNamespace(storage_only=True, no_edge=True)
            path = next(iter(u.NATIVE_COMPOSE_RETIREMENTS))
            def verify(stage, payload, command):
                self.assertEqual(json.loads(payload)["deferred"], [[path, True]])
                return b'{"delivery":[],"edge":[],"plan":"activation-v1 site_controller 0 0"}'
            native = SimpleNamespace(verify_storage_facts=verify)
            facts = ({"deploy/hostinger/Caddyfile": True}, [], [(path, True)])
            with self.assertRaisesRegex(u.UpdateError, "inconsistent_native_activation_plan"):
                host.activation_plan("stage", native, facts, False, [], False, "old")

    def test_monitor_retirement_requires_unit_review_inventory_and_exact_launcher(self):
        for recorded, edited, allowed in ((True, False, True), (False, False, True),
                                          (True, True, True), (True, False, False)):
            with self.subTest(recorded=recorded, edited=edited, allowed=allowed), tempfile.TemporaryDirectory() as directory:
                host = FakeUpdater(instance(directory))
                host.native_only = SimpleNamespace(storage_only=True, no_edge=True)
                host.state["installedRuntimeFiles"] = [u.MONITOR_SCRIPT] if recorded else []
                tree = Path(directory) / "incoming"
                service = tree / u.MONITOR_SERVICE
                service.parent.mkdir(parents=True)
                service.write_bytes(b"unit")
                script = host.source / u.MONITOR_SCRIPT
                script.parent.mkdir(parents=True, exist_ok=True)
                script.write_bytes(b"edited" if edited else b"fixture")
                saved = Path(directory) / "old"
                def review(stage):
                    self.assertEqual(stage, tree)
                    if not allowed:
                        raise u.UpdateError("unit review failed")
                with patch.object(u, "MONITOR_LAUNCHER_HASH", hashlib.sha256(b"fixture").hexdigest()):
                    def activate():
                        host.copy_runtime(tree, {"files": [{"path": u.MONITOR_SERVICE}]}, saved, {},
                                          omitted=set(), deferred={}, native=SimpleNamespace(verify_monitor_unit=review))
                    if allowed:
                        activate()
                    else:
                        with self.assertRaisesRegex(u.UpdateError, "unit review failed"):
                            activate()
                if recorded and allowed and not edited:
                    self.assertFalse(script.exists())
                    self.assertEqual((saved / u.MONITOR_SCRIPT).read_bytes(), b"fixture")
                else:
                    self.assertEqual(script.read_bytes(), b"edited" if edited else b"fixture")

    def test_older_native_compose_manifest_can_still_ship_its_initializers(self):
        with tempfile.TemporaryDirectory() as directory:
            host = FakeUpdater(instance(directory))
            host.native_only = SimpleNamespace(storage_only=True, no_edge=True)
            tree = Path(directory) / "incoming"
            files = []
            for file in ("logs.sql", "pooler.sql"):
                name = "deploy/hostinger/supabase/upstream/volumes/db/" + file
                source = Path(__file__).resolve().parents[3] / name
                for folder in (tree, host.source):
                    (folder / name).parent.mkdir(parents=True, exist_ok=True)
                    shutil.copyfile(source, folder / name)
                files.append({"path": name})
            host.state["installedRuntimeFiles"] = [item["path"] for item in files]
            with patch.object(host, "native_compose_tree", return_value=True), \
                    patch.object(host, "retirement_target", wraps=host.retirement_target) as retire:
                host.copy_runtime(tree, {"files": files}, Path(directory) / "old",
                                  {}, omitted=set(), deferred={})
                retire.assert_not_called()
            for item in files:
                self.assertEqual(u.digest(host.source / item["path"]), u.NATIVE_COMPOSE_RETIREMENTS[item["path"]])

    def test_registry_pull_outage_backs_off_before_mutation_then_installs_after_deadline(self):
        for failed_kind in ("backend", "web"):
            with self.subTest(failed_kind=failed_kind), tempfile.TemporaryDirectory() as directory:
                archive, manifest, _ = fixture(directory)
                updater = FakeUpdater(instance(directory))
                network_candidate(updater, archive, manifest)
                original_compose = updater.compose
                unavailable = True

                def compose(kind, arguments, *, tree=None):
                    nonlocal unavailable
                    result = original_compose(kind, arguments, tree=tree)
                    if unavailable and kind == failed_kind and arguments[0] == "pull":
                        unavailable = False
                        raise u.UpdateError("subprocess_docker_failed")
                    return result

                updater.compose = compose
                with patch.object(updater, "prepare_site", wraps=updater.prepare_site) as prepare:
                    self.assertEqual(updater.once()["status"], "waiting_for_network_retry")
                    state = json.loads(updater.state_file.read_text())
                    self.assertIsNone(state.get("failedCommit"))
                    self.assertFalse(state["manualRecoveryRequired"])
                    self.assertEqual(state["lastTransientFailureCode"], "runtime_image_pull_failed")
                    self.assertEqual(state["networkRetryAttempts"], 1)
                    self.assertNotIn("backup", updater.calls)
                    self.assertNotIn("checkpoint", updater.calls)
                    self.assertFalse(any(isinstance(call, tuple) and call[1][0] != "pull" for call in updater.calls))
                    prepare.assert_not_called()
                    self.assertFalse(updater.maintenance.exists())
                    self.assertEqual(os.readlink(updater.www / "current"), "releases/bootstrap")
                    self.assertFalse((updater.www / "releases" / COMMIT).exists())
                    self.assertEqual(list((updater.control / "staging").iterdir()), [])
                    count = len(updater.calls)
                    self.assertEqual(updater.once()["status"], "waiting_for_network_retry")
                    self.assertEqual(len(updater.calls), count)
                    state["nextNetworkRetryAt"] = "2000-01-01T00:00:00+00:00"
                    u.atomic_json(updater.state_file, state)
                    self.assertEqual(updater.once()["status"], "updated")
                    prepare.assert_called_once()
                state = json.loads(updater.state_file.read_text())
                self.assertEqual(state["currentCommit"], COMMIT)
                self.assertEqual(state["networkRetryAttempts"], 0)
                self.assertIsNone(state["nextNetworkRetryAt"])

    def test_config_failure_and_post_mutation_pull_error_never_become_registry_retries(self):
        for failure in ("config", "after_mutation"):
            with self.subTest(failure=failure), tempfile.TemporaryDirectory() as directory:
                archive, manifest, _ = fixture(directory)
                updater = FakeUpdater(instance(directory))
                network_candidate(updater, archive, manifest)
                if failure == "config":
                    def bad_config(tree, candidate):
                        raise u.UpdateError("subprocess_docker_failed")

                    updater.verify_runtime = bad_config
                else:
                    original_health = updater.health
                    unavailable = True

                    def late_failure(env, expected_index=None, *, private_api=False):
                        nonlocal unavailable
                        if unavailable:
                            unavailable = False
                            raise u.RuntimeImagePullError("runtime_image_pull_failed")
                        return original_health(env, expected_index, private_api=private_api)

                    updater.health = late_failure
                with self.assertRaises(u.UpdateError) as error:
                    updater.once()
                self.assertNotIsInstance(error.exception, u.RuntimeImagePullError)
                state = json.loads(updater.state_file.read_text())
                self.assertEqual(state["failedCommit"], COMMIT)
                self.assertFalse(state.get("nextNetworkRetryAt"))
                self.assertFalse(state.get("networkRetryAttempts"))
                if failure == "config":
                    self.assertNotIn("backup", updater.calls)
                    self.assertFalse(any(isinstance(call, tuple) for call in updater.calls))
                else:
                    self.assertIn("restore-checkpoint", updater.calls)
                    self.assertFalse(state["manualRecoveryRequired"])

    def test_transient_network_failure_backs_off_then_recovers_without_suppressing_commit(self):
        with tempfile.TemporaryDirectory() as directory:
            archive, manifest, _ = fixture(directory)
            updater = FakeUpdater(instance(directory))
            u.atomic_json(updater.state_file, {"bootstrapApproved": True})
            updater.candidate = lambda: {"status": "candidate", "commit": COMMIT, "assets": {"cms-release.json": "manifest", "cms-release.tar.gz": "archive"}}
            updater.main_commit = lambda: COMMIT
            downloads = []

            def unavailable(url, destination, limit):
                downloads.append(url)
                raise u.UpdateError("release_download_failed")

            updater.download = unavailable
            self.assertEqual(updater.once()["status"], "waiting_for_network_retry")
            self.assertIsNone(json.loads(updater.state_file.read_text()).get("failedCommit"))
            self.assertEqual(updater.once()["status"], "waiting_for_network_retry")
            self.assertEqual(len(downloads), 1)
            state = json.loads(updater.state_file.read_text())
            state["nextNetworkRetryAt"] = "2000-01-01T00:00:00+00:00"
            u.atomic_json(updater.state_file, state)

            def available(url, destination, limit):
                if url == "manifest":
                    Path(destination).write_text(json.dumps(manifest))
                else:
                    shutil.copy2(archive, destination)

            updater.download = available
            self.assertEqual(updater.once()["status"], "updated")
            state = json.loads(updater.state_file.read_text())
            self.assertEqual(state["currentCommit"], COMMIT)
            self.assertEqual(state["networkRetryAttempts"], 0)
            self.assertIsNone(state["nextNetworkRetryAt"])

    def test_github_outage_and_corrupt_archive_retry_before_any_backend_mutation(self):
        for failure in ("github", "corrupt_download"):
            with self.subTest(failure=failure), tempfile.TemporaryDirectory() as directory:
                _, manifest, _ = fixture(directory)
                updater = FakeUpdater(instance(directory))
                u.atomic_json(updater.state_file, {"bootstrapApproved": True})
                if failure == "github":
                    def unavailable():
                        raise u.UpdateError("github_request_failed")

                    updater.candidate = unavailable
                else:
                    updater.candidate = lambda: {"status": "candidate", "commit": COMMIT, "assets": {"cms-release.json": "manifest", "cms-release.tar.gz": "archive"}}
                    updater.main_commit = lambda: COMMIT

                    def corrupted(url, destination, limit):
                        Path(destination).write_text(json.dumps(manifest) if url == "manifest" else "truncated archive")

                    updater.download = corrupted
                self.assertEqual(updater.once()["status"], "waiting_for_network_retry")
                state = json.loads(updater.state_file.read_text())
                self.assertIsNone(state.get("failedCommit"))
                self.assertNotIn("backup", updater.calls)
                self.assertFalse(any(isinstance(call, tuple) for call in updater.calls))
                self.assertEqual(os.readlink(updater.www / "current"), "releases/bootstrap")

    def test_site_and_controller_only_update_has_no_container_or_backup_mutation(self):
        with tempfile.TemporaryDirectory() as directory:
            archive, manifest, files = fixture(directory, extra={u.CONTROLLER: b"# reviewed new controller\n"})
            root = instance(directory)
            installed_runtime(root, files)
            (root / "control/updater.py").write_bytes(b"# previous actual controller\n")
            # The source copy is deliberately already current: classification
            # must compare the executable in control/, not this inactive copy.
            source_copy = root / "source" / u.CONTROLLER
            source_copy.parent.mkdir(parents=True, exist_ok=True)
            source_copy.write_bytes(files[u.CONTROLLER])
            original_env = (root / "private/selfhost.env").read_bytes()
            updater = FakeUpdater(root)
            updater.state = {"currentCommit": OLD, "lastBackup": "previous-private-backup"}
            # Real runtime consistency checks remain enabled on the fast path.
            image = manifest["runtime"]["images"][0]["image"]

            def images(tree):
                updater.calls.append(("backend", ("config", "--format", "json")))
                return {"db": image}

            updater.rendered_images = images
            updater.verify_runtime = lambda tree, value: u.Updater.verify_runtime(updater, tree, value)
            result = updater.apply(archive, manifest)
            self.assertEqual(result["mode"], "site_controller")
            self.assertEqual((root / "control/updater.py").read_bytes(), files[u.CONTROLLER])
            self.assertEqual((root / "control/updater.py").stat().st_mode & 0o777, 0o700)
            self.assertEqual((root / "private/selfhost.env").read_bytes(), original_env)
            self.assertEqual((root / "www/current/index.html").read_bytes(), files["site/index.html"])
            self.assertTrue(all(call[1][0] == "config" for call in updater.calls if isinstance(call, tuple)))
            self.assertFalse(any(call in updater.calls for call in ("backup", "space-check", "sql", "collation-check")))
            self.assertFalse(updater.maintenance.exists())
            state = json.loads(updater.state_file.read_text())
            self.assertEqual(state["lastUpdateMode"], "site_controller")
            self.assertFalse(state["backupCreatedForCurrentUpdate"])
            self.assertEqual(state["lastBackup"], "previous-private-backup")

    def test_fast_path_still_rejects_wrong_declared_runtime_images(self):
        with tempfile.TemporaryDirectory() as directory:
            archive, manifest, files = fixture(directory)
            root = instance(directory)
            installed_runtime(root, files)
            updater = FakeUpdater(root)
            updater.rendered_images = lambda tree: {"db": "supabase/postgres:17.12.0@sha256:" + "e" * 64}
            updater.verify_runtime = lambda tree, value: u.Updater.verify_runtime(updater, tree, value)
            with self.assertRaisesRegex(u.UpdateError, "runtime_image_manifest_mismatch"):
                updater.apply(archive, manifest)
            self.assertEqual(os.readlink(root / "www/current"), "releases/bootstrap")
            self.assertNotIn("backup", updater.calls)

    def test_site_only_health_failure_rolls_back_without_touching_backend_or_controller(self):
        with tempfile.TemporaryDirectory() as directory:
            archive, manifest, files = fixture(directory, extra={u.CONTROLLER: b"# new controller\n"})
            root = instance(directory)
            installed_runtime(root, files)
            previous_controller = b"# keep previous controller\n"
            (root / "control/updater.py").write_bytes(previous_controller)
            updater = FakeUpdater(root)
            updater.fail_health_once = True
            with self.assertRaisesRegex(u.UpdateError, "health_failed"):
                updater.apply(archive, manifest)
            self.assertEqual(os.readlink(root / "www/current"), "releases/bootstrap")
            self.assertEqual((root / "control/updater.py").read_bytes(), previous_controller)
            self.assertFalse(any(isinstance(call, tuple) for call in updater.calls))
            self.assertNotIn("backup", updater.calls)
            self.assertFalse(updater.maintenance.exists())
            state = json.loads(updater.state_file.read_text())
            self.assertEqual(state["lastAttemptMode"], "site_controller")
            self.assertFalse(state["manualRecoveryRequired"])

    def test_corrupt_shared_asset_blocks_site_only_promotion_without_backend_changes(self):
        with tempfile.TemporaryDirectory() as directory:
            archive, manifest, files = fixture(directory)
            root = instance(directory)
            installed_runtime(root, files)
            asset = root / "www/assets/app-abc123.js"
            asset.parent.mkdir()
            asset.write_bytes(b"older incompatible bytes")
            updater = FakeUpdater(root)
            with self.assertRaisesRegex(u.UpdateError, "immutable_asset_collision"):
                updater.apply(archive, manifest)
            self.assertEqual(os.readlink(root / "www/current"), "releases/bootstrap")
            self.assertEqual(asset.read_bytes(), b"older incompatible bytes")
            self.assertFalse(any(isinstance(call, tuple) for call in updater.calls))
            self.assertNotIn("backup", updater.calls)

    def test_changed_missing_or_removed_runtime_and_pending_sql_require_full_update(self):
        for reason in ("changed", "missing", "removed", "pending"):
            with self.subTest(reason=reason), tempfile.TemporaryDirectory() as directory:
                archive, manifest, files = fixture(directory)
                root = instance(directory)
                installed_runtime(root, files)
                updater = FakeUpdater(root)
                if reason == "changed":
                    (root / "source/deploy/hostinger/Caddyfile").write_bytes(b"old Caddy configuration")
                elif reason == "missing":
                    (root / "source/deploy/hostinger/selfhost/compose.yml").unlink()
                elif reason == "removed":
                    updater.state = {"installedRuntimeFiles": ["supabase/functions/legacy/index.ts"]}
                else:
                    item = manifest["migrations"][0]
                    updater.pending = [(item["version"], "add_example", files[item["path"]].decode())]
                result = updater.apply(archive, manifest)
                self.assertEqual(result["mode"], "full")
                self.assertIn("backup", updater.calls)
                self.assertIn(("backend", ("stop", *u.WRITERS)), updater.calls)
                self.assertTrue(json.loads(updater.state_file.read_text())["backupCreatedForCurrentUpdate"])
                web_calls = [call[1] for call in updater.calls if isinstance(call, tuple) and call[0] == "web"]
                if reason == "changed":
                    self.assertTrue(any("--force-recreate" in args and args[-1] == "web" for args in web_calls))

    def test_existing_runtime_symlink_cannot_qualify_for_site_only_update(self):
        with tempfile.TemporaryDirectory() as directory:
            archive, manifest, files = fixture(directory)
            root = instance(directory)
            installed_runtime(root, files)
            target = root / "source/deploy/hostinger/Caddyfile"
            target.unlink()
            external = Path(directory) / "outside-Caddyfile"
            external.write_bytes(files["deploy/hostinger/Caddyfile"])
            target.symlink_to(external)
            updater = FakeUpdater(root)
            with self.assertRaisesRegex(u.UpdateError, "unsafe_existing_source_path"):
                updater.apply(archive, manifest)
            self.assertEqual(os.readlink(root / "www/current"), "releases/bootstrap")
            self.assertNotIn("backup", updater.calls)

    def test_success_promotes_complete_site_and_preserves_private_configuration(self):
        with tempfile.TemporaryDirectory() as directory:
            archive, manifest, files = fixture(directory, extra={"site/workbox-abc123.js": b"old service worker imports remain reachable"})
            root = instance(directory)
            original_env = (root / "private/selfhost.env").read_bytes()
            updater = FakeUpdater(root)
            result = updater.apply(archive, manifest)
            self.assertEqual(result["status"], "updated")
            self.assertEqual(os.readlink(root / "www/current"), "releases/" + COMMIT)
            self.assertEqual((root / "www/current/index.html").read_bytes(), files["site/index.html"])
            self.assertEqual((root / "www/assets/app-abc123.js").read_bytes(), files["site/assets/app-abc123.js"])
            self.assertEqual((root / "www/workbox-abc123.js").read_bytes(), files["site/workbox-abc123.js"])
            self.assertEqual((root / "private/selfhost.env").read_bytes(), original_env)
            self.assertFalse((root / "www/maintenance.enabled").exists())
            state = json.loads(updater.state_file.read_text())
            self.assertEqual(state["currentCommit"], COMMIT)
            self.assertLess(updater.calls.index("backup"), updater.calls.index("sql"))
            reconcile_mailpit = ("backend", ("up", "-d", "--wait", "db", "mailpit"))
            restart_writers = ("backend", ("up", "-d", "--wait", "--force-recreate", "--no-deps", *u.WRITERS))
            self.assertLess(updater.calls.index(reconcile_mailpit), updater.calls.index(restart_writers))

    def test_first_automatic_install_requires_explicit_private_bootstrap_approval(self):
        with tempfile.TemporaryDirectory() as directory:
            archive, manifest, _ = fixture(directory)
            root = instance(directory)
            updater = FakeUpdater(root)
            self.assertEqual(updater.once()["status"], "not_initialized")
            updater.main_commit = lambda: COMMIT
            u.atomic_json(updater.state_file, {"bootstrapApproved": True})
            updater.candidate = lambda: {"status": "candidate", "commit": COMMIT, "assets": {"cms-release.json": "manifest", "cms-release.tar.gz": "archive"}}

            def download(url, destination, limit):
                if url == "manifest":
                    Path(destination).write_text(json.dumps(manifest))
                else:
                    shutil.copy2(archive, destination)

            updater.download = download
            self.assertEqual(updater.once()["status"], "updated")
            self.assertFalse(json.loads(updater.state_file.read_text())["bootstrapApproved"])
            # Inspect the real receipt and symlink written by the update, not a GitHub candidate.
            self.assertEqual(u.installed_release(root), {"status": "installed", "version": "cms-dev-" + COMMIT, "commit": COMMIT})

    def test_new_main_head_during_download_leaves_runtime_and_retry_state_unchanged(self):
        with tempfile.TemporaryDirectory() as directory:
            archive, manifest, _ = fixture(directory)
            updater = FakeUpdater(instance(directory))
            network_candidate(updater, archive, manifest)
            latest = "b" * 40 if COMMIT != "b" * 40 else "c" * 40
            updater.main_commit = lambda: latest
            previous = updater.state_file.read_bytes()
            self.assertEqual(updater.once(), {"status": "main_advanced_during_download", "commit": latest})
            self.assertEqual(updater.state_file.read_bytes(), previous)
            self.assertEqual(updater.calls, [])

    def test_other_operator_maintenance_and_manual_recovery_block_automatic_install(self):
        with tempfile.TemporaryDirectory() as directory:
            root = instance(directory)
            updater = FakeUpdater(root)
            updater.maintenance.write_text("operator maintenance")
            self.assertEqual(updater.once()["status"], "maintenance_already_active")
            u.atomic_json(updater.state_file, {"manualRecoveryRequired": True, "failedCommit": COMMIT})
            self.assertEqual(updater.once()["status"], "operator_recovery_required")

    def test_failed_health_restores_static_and_config_without_database_restore(self):
        with tempfile.TemporaryDirectory() as directory:
            archive, manifest, _ = fixture(directory)
            root = instance(directory)
            old = root / "source/deploy/hostinger/Caddyfile"
            old.parent.mkdir(parents=True)
            old.write_text("old configuration")
            updater = FakeUpdater(root)
            updater.fail_health_once = True
            with self.assertRaisesRegex(u.UpdateError, "health_failed"):
                updater.apply(archive, manifest)
            self.assertEqual(os.readlink(root / "www/current"), "releases/bootstrap")
            self.assertEqual(old.read_text(), "old configuration")
            state = json.loads(updater.state_file.read_text())
            self.assertEqual(state["failedCommit"], COMMIT)
            self.assertFalse(state["manualRecoveryRequired"])
            self.assertFalse((root / "www/maintenance.enabled").exists())
            self.assertFalse(any("pg_restore" in str(call) for call in updater.calls))

    def test_migration_headroom_checks_the_database_mount_and_requires_the_operating_reserve(self):
        with tempfile.TemporaryDirectory() as directory:
            updater = u.Updater(instance(directory))
            updater._queries = queries()
            data = updater.root / "data/postgres"
            data.mkdir(parents=True)
            with patch.object(updater, "sql", return_value="1048576"), patch.object(
                u.shutil, "disk_usage", return_value=SimpleNamespace(free=u.MIN_FREE + 1048575)
            ) as disk, self.assertRaisesRegex(u.UpdateError, "insufficient_database_migration_headroom"):
                updater.require_migration_headroom()
            disk.assert_called_once_with(data)
            with patch.object(updater, "sql", return_value="1048576"), patch.object(
                u.shutil, "disk_usage", return_value=SimpleNamespace(free=u.MIN_FREE + 1048576)
            ):
                updater.require_migration_headroom()
            with patch.object(updater, "sql", return_value=""), self.assertRaisesRegex(u.UpdateError, "migration_database_size_unavailable"):
                updater.require_migration_headroom()

    def test_batch_does_not_start_another_migration_after_the_deadline(self):
        with tempfile.TemporaryDirectory() as directory:
            updater = FakeUpdater(instance(directory))
            pending = [
                ("20261116120000", "first", "BEGIN;\nSELECT 1;\nCOMMIT;\n"),
                ("20261116120001", "second", "BEGIN;\nSELECT 2;\nCOMMIT;\n"),
            ]
            with patch.object(updater, "sql") as execute, patch.object(
                u.time, "monotonic", side_effect=[0, u.MIGRATION_BATCH_TIMEOUT_SECONDS - 0.5, u.MIGRATION_BATCH_TIMEOUT_SECONDS + 1]
            ), self.assertRaisesRegex(u.UpdateError, "migration_batch_timeout"):
                updater.apply_pending_migrations(pending)
            execute.assert_called_once()
            self.assertIn("SET LOCAL transaction_timeout = 500;", execute.call_args.args[0])

    def test_migration_headroom_failure_uses_checkpoint_before_external_writes_resume(self):
        with tempfile.TemporaryDirectory() as directory:
            archive, manifest, _ = fixture(directory)
            updater = FakeUpdater(instance(directory))
            updater.pending = [
                ("20261116120000", "first", "BEGIN;\nSELECT 1;\nCOMMIT;\n"),
                ("20261116120001", "second", "BEGIN;\nSELECT 2;\nCOMMIT;\n"),
            ]
            with patch.object(updater, "require_migration_headroom", side_effect=[
                None, None, u.UpdateError("insufficient_database_migration_headroom"),
            ]), self.assertRaisesRegex(u.UpdateError, "insufficient_database_migration_headroom"):
                updater.apply(archive, manifest)
            self.assertEqual(updater.calls.count("sql"), 1)
            self.assertLess(updater.calls.index("sql"), updater.calls.index("restore-checkpoint"))
            state = json.loads(updater.state_file.read_text())
            self.assertTrue(state["automaticRollbackCompleted"])
            self.assertFalse(state["forwardRetryAvailable"])
            self.assertFalse(updater.maintenance.exists())

    def test_runtime_failure_restores_checkpoint_before_external_writes_resume(self):
        with tempfile.TemporaryDirectory() as directory:
            archive, manifest, _ = fixture(directory)
            root = instance(directory)
            old = root / "source/deploy/hostinger/Caddyfile"
            old.parent.mkdir(parents=True)
            old.write_bytes(b"old recoverable configuration")
            updater = FakeUpdater(root)
            updater.image_change = True
            updater.fail_health_once = True
            with self.assertRaises(u.UpdateError):
                updater.apply(archive, manifest)
            self.assertFalse((root / "www/maintenance.enabled").exists())
            state = json.loads(updater.state_file.read_text())
            self.assertFalse(state["manualRecoveryRequired"])
            self.assertTrue(state["automaticRollbackCompleted"])
            self.assertIn("restore-checkpoint", updater.calls)
            backup = Path(state["lastBackup"])
            self.assertEqual((backup / "runtime-before/deploy/hostinger/Caddyfile").read_bytes(), b"old recoverable configuration")
            recovery = json.loads((backup / "runtime-original-map.json").read_text())
            self.assertTrue(recovery["files"]["deploy/hostinger/Caddyfile"])
            self.assertFalse(recovery["files"]["deploy/hostinger/compose.yml"])
            self.assertEqual((backup / "runtime-original-map.json").stat().st_mode & 0o777, 0o600)
            self.assertEqual(list((updater.control / "staging").iterdir()), [])
            self.assertIn("collation-check", updater.calls)

    def test_no_database_rollback_after_external_writes_have_been_unblocked(self):
        with tempfile.TemporaryDirectory() as directory:
            archive, manifest, _ = fixture(directory)
            updater = FakeUpdater(instance(directory))
            updater.image_change = True
            updater.fail_public_health = True
            gate_during_static_rollback = []
            promote = updater.promote

            def observed_promotion(target):
                if target == "releases/bootstrap":
                    gate_during_static_rollback.append(updater.maintenance.exists())
                promote(target)

            updater.promote = observed_promotion
            with self.assertRaisesRegex(u.UpdateError, "public_api_health_failed"):
                updater.apply(archive, manifest)
            self.assertNotIn("restore-checkpoint", updater.calls)
            self.assertTrue(updater.maintenance.exists())
            self.assertTrue(json.loads(updater.state_file.read_text())["manualRecoveryRequired"])
            self.assertTrue(json.loads(updater.state_file.read_text())["forwardRetryAvailable"])
            self.assertEqual(gate_during_static_rollback, [True])

    def test_forward_retry_rechecks_the_failed_release_after_main_advances(self):
        with tempfile.TemporaryDirectory() as directory:
            archive, manifest, files = fixture(directory)
            updater = FakeUpdater(instance(directory))
            manifest_path = Path(directory) / "manifest.json"
            alternate = {**manifest, "commit": "c" * 40}
            manifest_path.write_text(json.dumps(alternate))
            installed_runtime(updater.root, files)
            updater.state = {"currentCommit": OLD, "failedCommit": COMMIT, "manualRecoveryRequired": True, "forwardRetryAvailable": True}
            u.atomic_json(updater.state_file, updater.state)
            updater.maintenance.write_text("Operator recovery required.\n")
            tag = u.CMS_RELEASE_PREFIX + COMMIT
            release_path = "/releases/tags/" + tag
            reference_path = "/git/ref/tags/" + tag
            release = {
                "tag_name": tag, "immutable": True, "prerelease": True, "draft": False,
                "assets": [
                    {"name": name, "state": "uploaded", "browser_download_url": f"https://github.com/{u.REPOSITORY}/releases/download/{tag}/{name}"}
                    for name in ("cms-release.tar.gz", "cms-release.json")
                ],
            }
            reference = {"object": {"type": "commit", "sha": COMMIT}}
            api_calls = []

            def api(path, *, missing_ok=False):
                api_calls.append(path)
                return {
                    "/branches/main": {"commit": {"sha": "c" * 40}},
                    release_path: release,
                    reference_path: reference,
                }[path]

            updater.api = api
            updater.download = lambda url, path, limit: path.write_text(json.dumps(manifest))
            lock = Path(directory) / "maintenance.lock"
            with patch.object(u, "REBOOT_PENDING", Path(directory) / "no-reboot"), patch.object(u, "REVIEWED_ROOT_UID", os.geteuid()), patch.object(u, "MAINTENANCE_LOCK", lock):
                self.assertEqual(updater.once(retry_failed=True)["status"], "operator_recovery_required")
                arguments = {"package": archive, "manifest_path": manifest_path, "retry_failed": True}
                with self.assertRaisesRegex(u.UpdateError, "exact_failed_commit"):
                    updater.once(**arguments)
                self.assertEqual(api_calls, [])
                manifest_path.write_text(json.dumps(manifest))
                for field, rejected, error in (
                    ("draft", True, "forward_recovery_requires_published_failed_release"),
                    ("prerelease", False, "forward_recovery_requires_release_prerelease"),
                    ("immutable", False, "automatic_release_must_be_immutable"),
                ):
                    with self.subTest(field=field), patch.dict(release, {field: rejected}), self.assertRaisesRegex(u.UpdateError, error):
                        updater.once(**arguments)
                with patch.dict(reference["object"], {"sha": "c" * 40}), self.assertRaisesRegex(u.UpdateError, "release_tag_commit_mismatch"):
                    updater.once(**arguments)
                manifest_path.write_text(json.dumps({**manifest, "archiveSha256": "9" * 64}))
                with self.assertRaisesRegex(u.UpdateError, "local_manifest_differs"):
                    updater.once(**arguments)
                self.assertEqual(updater.calls, [])
                manifest_path.write_text(json.dumps(manifest))
                corrupt_archive = Path(directory) / "corrupt-recovery.tar.gz"
                corrupt_archive.write_bytes(b"fictional altered archive")
                with self.assertRaisesRegex(u.UpdateError, "archive_hash_or_size_mismatch"):
                    updater.once(**{**arguments, "package": corrupt_archive})
                self.assertTrue(json.loads(updater.state_file.read_text())["forwardRetryAvailable"])
                self.assertNotIn("checkpoint", updater.calls)
                source = files[manifest["migrations"][0]["path"]].decode()
                updater.pending = [(manifest["migrations"][0]["version"], "add_example", source)]
                with self.assertRaisesRegex(u.UpdateError, "forward_recovery_requires_applied_migrations"):
                    updater.once(**arguments)
                updater.pending = []
                self.assertTrue(updater.maintenance.exists())
                self.assertNotIn("backup", updater.calls)
                self.assertEqual(updater.once(**arguments), {"status": "updated", "commit": COMMIT, "mode": "full"})
            self.assertNotIn("/branches/main", api_calls)
            self.assertEqual(api_calls[-2:], [release_path, reference_path])
            self.assertIn("checkpoint", updater.calls)
            self.assertNotIn("restore-checkpoint", updater.calls)
            self.assertFalse(updater.maintenance.exists())
            self.assertFalse(updater.state["manualRecoveryRequired"])
            self.assertEqual(updater.state["appliedMigrationVersions"], [])

    def test_failed_forward_retry_keeps_maintenance_and_uses_only_fresh_checkpoint(self):
        for rollback_fails in (False, True):
            with self.subTest(rollback_fails=rollback_fails), tempfile.TemporaryDirectory() as directory:
                archive, manifest, _ = fixture(directory)
                updater = FakeUpdater(instance(directory))
                updater.maintenance.write_text("Operator recovery required.\n")
                updater.state = {"manualRecoveryRequired": True, "forwardRetryAvailable": True}
                updater.fail_health_once = True
                updater.fail_checkpoint_restore = rollback_fails
                with self.assertRaisesRegex(u.UpdateError, "static_release_health_failed"):
                    updater.apply(archive, manifest)
                self.assertLess(updater.calls.index("checkpoint"), updater.calls.index("restore-checkpoint"))
                self.assertTrue(updater.maintenance.exists())
                self.assertTrue(updater.state["manualRecoveryRequired"])
                self.assertEqual(updater.state["forwardRetryAvailable"], not rollback_fails)

    def test_checkpoint_resume_failure_reconciles_db_mailpit_and_paused_web_before_unblocking(self):
        with tempfile.TemporaryDirectory() as directory:
            archive, manifest, files = fixture(directory)
            root = instance(directory)
            installed_runtime(root, files)
            (root / "source/deploy/hostinger/selfhost/compose.yml").write_bytes(b"older backend config")
            updater = FakeUpdater(root)

            def failed_checkpoint(tree):
                raise u.UpdateError("recovery_original_services_resume_failed")

            updater.create_checkpoint = failed_checkpoint
            with self.assertRaisesRegex(u.UpdateError, "original_services_resume_failed"):
                updater.apply(archive, manifest)
            database = ("backend", ("up", "-d", "--wait", "db", "mailpit"))
            writers = ("backend", ("up", "-d", "--wait", "--force-recreate", "--no-deps", *u.WRITERS))
            web = ("web", ("up", "-d", "--wait", "--force-recreate", "--no-deps", "web"))
            self.assertLess(updater.calls.index(database), updater.calls.index(writers))
            self.assertIn(web, updater.calls)
            self.assertIn("private-health", updater.calls)
            self.assertFalse(updater.maintenance.exists())
            self.assertFalse(json.loads(updater.state_file.read_text())["manualRecoveryRequired"])

    def test_pending_os_reboot_blocks_all_deployment_modes_before_network_or_mutation(self):
        with tempfile.TemporaryDirectory() as directory:
            updater = FakeUpdater(instance(directory))
            marker = Path(directory) / "reboot-pending"
            marker.touch()
            with patch.object(u, "REBOOT_PENDING", marker):
                self.assertEqual(updater.once()["status"], "operating_system_reboot_pending")
                self.assertEqual(updater.once(retry_failed=True)["status"], "operating_system_reboot_pending")
            self.assertEqual(updater.calls, [])

    def test_failed_checkpoint_restore_keeps_maintenance_and_recovery_evidence(self):
        with tempfile.TemporaryDirectory() as directory:
            archive, manifest, _ = fixture(directory)
            updater = FakeUpdater(instance(directory))
            updater.image_change = True
            updater.fail_health_once = True
            updater.fail_checkpoint_restore = True
            with self.assertRaises(u.UpdateError):
                updater.apply(archive, manifest)
            self.assertTrue(updater.maintenance.exists())
            self.assertTrue(json.loads(updater.state_file.read_text())["manualRecoveryRequired"])

    def test_private_health_and_database_gate_precede_public_access(self):
        with tempfile.TemporaryDirectory() as directory:
            archive, manifest, _ = fixture(directory)
            updater = FakeUpdater(instance(directory))
            updater.image_change = True
            updater.apply(archive, manifest)
            self.assertTrue(updater.assert_maintenance)
            self.assertLess(updater.calls.index("backup"), updater.calls.index("checkpoint"))
            self.assertLess(updater.calls.index("guard-review"), updater.calls.index("backup"))
            self.assertLess(updater.calls.index("checkpoint"), updater.calls.index("postgres-preflight"))
            self.assertLess(updater.calls.index("postgres-preflight"), updater.calls.index("sql"))
            self.assertLess(updater.calls.index("private-health"), updater.calls.index("public-health"))

    def test_native_health_batches_inspection_and_binds_the_staged_verdict(self):
        with tempfile.TemporaryDirectory() as directory:
            host = u.Updater(instance(directory))
            host.native_only = SimpleNamespace(storage_only=True, no_edge=True)
            env = {"SUPABASE_PUBLIC_URL": "https://cms.luminovia.org/backend", "SUPABASE_PUBLISHABLE_KEY": KEY}
            verdict = b"native-health-v1"
            jwks = b'{"keys":[{"kty":"EC"}]}'

            def inspect(args):
                self.assertEqual(args[:5], ["docker", "inspect", "--type", "container", "--format"])
                self.assertNotIn(".Log", args[5])
                self.assertEqual(len(args[6:]), 8)
                self.assertNotIn("luminovia-supabase-functions-1", args)
                return b"\n".join(json.dumps(dict(name="/" + name, running=True, paused=False,
                    oom=False, restarting=False, health="healthy")).encode() for name in args[6:])

            def request(value, timeout):
                body = b"healthy"
                if value.full_url.endswith("jwks.json"):
                    body = jwks
                if value.full_url.endswith("installation_capabilities"):
                    body = b'{"edition":"internal","licence_status":"not-required"}'
                response = io.BytesIO(body)
                response.status = 200
                return response

            def verify(stage, facts, command):
                self.assertEqual((stage, command), ("stage", "--check-release-health"))
                self.assertNotIn(KEY, facts)
                evidence = json.loads(facts)
                self.assertFalse(evidence["edge"])
                self.assertFalse(evidence["relay"])
                self.assertEqual(evidence["jwks"], jwks.decode())
                self.assertEqual(len(evidence["containers"]), 8)
                return verdict

            candidate = SimpleNamespace(verification_stage="stage", verify_storage_facts=verify)
            with patch.object(host, "command", side_effect=inspect) as docker, patch.object(
                    u.urllib.request, "build_opener", return_value=SimpleNamespace(open=request)):
                host.health(env, candidate=candidate)
                docker.assert_called_once()
                verdict = b"unknown"
                with self.assertRaisesRegex(u.UpdateError, "invalid_native_health_verdict"):
                    host.health(env, candidate=candidate)
                verdict = b"runtime_container_health_failed"
                with self.assertRaisesRegex(u.UpdateError, "runtime_container_health_failed"):
                    host.health(env, candidate=candidate)
                jwks += b" " * (2 * 1024 * 1024)
                with self.assertRaisesRegex(u.UpdateError, "public_api_health_failed"):
                    host.health(env, candidate=candidate)

    def test_private_health_uses_only_owned_gateway_ip_for_api_and_checks_exact_public_index(self):
        with tempfile.TemporaryDirectory() as directory:
            updater = u.Updater(instance(directory))
            env = {"SUPABASE_PUBLIC_URL": "https://cms.luminovia.org/backend", "SUPABASE_PUBLISHABLE_KEY": KEY, "PORTAL_APP_ORIGIN": "https://cms.luminovia.org"}
            address = "172.19.0.5"

            # Run the supplied process without a shell and preserve a real failure status.
            def command(arguments):
                if arguments[-2] == "{{json .State}}":
                    return json.dumps({"Running": True, "Paused": False, "OOMKilled": False, "Health": {"Status": "healthy"}}).encode()
                self.assertEqual(arguments[-1], "luminovia-supabase-api-gw-1")
                return json.dumps({"luminovia-portal-backend": {"IPAddress": address}}).encode()

            updater.command = command
            urls = []

            def request(value, timeout):
                urls.append(value.full_url)
                if value.full_url.endswith("jwks.json"):
                    response = io.BytesIO(json.dumps({"keys": [{"kty": "EC", "x": "fictional-public-x", "y": "fictional-public-y"}]}).encode())
                elif value.full_url.endswith("/rest/v1/rpc/installation_capabilities"):
                    response = io.BytesIO(b'{"edition":"internal","licence_status":"not-required"}')
                elif value.full_url == env["PORTAL_APP_ORIGIN"]:
                    response = io.BytesIO(b"exact candidate index")
                else:
                    response = io.BytesIO(b"healthy")
                response.status = 200
                return response

            with patch.object(u.urllib.request, "urlopen", side_effect=request):
                updater.health(env, b"exact candidate index", private_api=True)
            self.assertEqual(urls, ["http://172.19.0.5:8000/auth/v1/health", "http://172.19.0.5:8000/auth/v1/.well-known/jwks.json", "http://172.19.0.5:8000/rest/v1/rpc/installation_capabilities", "https://cms.luminovia.org"])
            address = "8.8.8.8"
            with self.assertRaisesRegex(u.UpdateError, "unsafe_private_gateway_address"):
                updater.health(env, private_api=True)

    def test_each_required_health_facet_fails_closed_independently(self):
        # Keep each health boundary distinguishable so a partial runtime or failed probe cannot be hidden by a later success.
        cases = [
            ("container", "runtime_container_health_failed", False),
            ("private-address", "unsafe_private_gateway_address", True),
            ("private-api-timeout", "public_api_health_failed", True),
            ("private-jwks-key", "private_signing_material_in_public_jwks", True),
            ("rest-wrong-content", "public_rest_health_failed", True),
            ("rest-unavailable", "public_rest_health_failed", False),
            ("release-index", "static_release_health_failed", False),
        ]
        for facet, expected, private_api in cases:
            with self.subTest(facet=facet), tempfile.TemporaryDirectory() as directory:
                updater = u.Updater(instance(directory))
                env = {
                    "SUPABASE_PUBLIC_URL": "https://cms.luminovia.org/backend",
                    "SUPABASE_PUBLISHABLE_KEY": KEY,
                    "PORTAL_APP_ORIGIN": "https://cms.luminovia.org",
                }
                address = "8.8.8.8" if facet == "private-address" else "172.19.0.5"

                # Emulate Docker's health inspection while leaving every unrelated service healthy.
                def command(arguments):
                    if arguments[-2] == "{{json .State}}":
                        service = arguments[-1]
                        running = not (facet == "container" and service == "luminovia-supabase-rest-1")
                        return json.dumps({"Running": running, "Paused": False, "OOMKilled": False, "Health": {"Status": "healthy"}}).encode()
                    return json.dumps({"luminovia-portal-backend": {"IPAddress": address}}).encode()

                updater.command = command

                # Return healthy endpoints except for the one selected failure boundary.
                def request(value, timeout):
                    if facet == "private-api-timeout" and value.full_url.endswith("/auth/v1/health"):
                        raise TimeoutError("fictional health probe timeout")
                    if value.full_url.endswith("jwks.json"):
                        keys = [{"kty": "RSA", "x": "fictional-public-x", "y": "fictional-public-y"}]
                        if facet == "private-jwks-key":
                            keys[0]["d"] = "fictional-private-key-material"
                        response = io.BytesIO(json.dumps({"keys": keys}).encode())
                    elif value.full_url.endswith("/rest/v1/rpc/installation_capabilities"):
                        if facet == "rest-unavailable":
                            raise TimeoutError("fictional REST timeout")
                        response = io.BytesIO(b"<html>wrong route</html>" if facet == "rest-wrong-content"
                                              else b'{"edition":"internal","licence_status":"not-required"}')
                    elif value.full_url == env["PORTAL_APP_ORIGIN"]:
                        response = io.BytesIO(b"different public index" if facet == "release-index" else b"exact candidate index")
                    else:
                        response = io.BytesIO(b"healthy")
                    response.status = 200
                    return response

                with patch.object(u.urllib.request, "urlopen", side_effect=request), self.assertRaisesRegex(u.UpdateError, expected):
                    updater.health(env, b"exact candidate index", private_api=private_api)

    def test_partial_writer_stop_failure_restarts_existing_runtime(self):
        with tempfile.TemporaryDirectory() as directory:
            archive, manifest, _ = fixture(directory)
            root = instance(directory)
            updater = FakeUpdater(root)
            updater.image_change = True
            compose = updater.compose

            def partial_stop(kind, arguments, *, tree=None):
                result = compose(kind, arguments, tree=tree)
                if arguments[0] == "stop":
                    raise u.UpdateError("partial_writer_stop_failed")
                return result

            updater.compose = partial_stop
            with self.assertRaisesRegex(u.UpdateError, "partial_writer_stop_failed"):
                updater.apply(archive, manifest)
            self.assertIn(("backend", ("up", "-d", "--wait", "--force-recreate", "--no-deps", *u.WRITERS)), updater.calls)
            self.assertNotIn("backup", updater.calls)
            self.assertFalse(updater.maintenance.exists())
            self.assertFalse(json.loads(updater.state_file.read_text())["manualRecoveryRequired"])

    def test_flock_and_apt_state_prevent_parallel_mutation(self):
        with tempfile.TemporaryDirectory() as directory:
            root = instance(directory)
            first, second = FakeUpdater(root), FakeUpdater(root)
            u.private_directory(first.control)
            descriptor = os.open(first.control / "updater.lock", os.O_WRONLY | os.O_CREAT, 0o600)
            try:
                u.fcntl.flock(descriptor, u.fcntl.LOCK_EX | u.fcntl.LOCK_NB)
                self.assertEqual(second.once()["status"], "another_update_running")
            finally:
                os.close(descriptor)
            second.busy = True
            self.assertEqual(second.once()["status"], "operating_system_security_update_running")
            for state in ("active", "activating", "reloading", "deactivating", "inactive"):
                updater = u.Updater(root)
                updater.command = lambda *args, value=state, **kwargs: value.encode()
                self.assertEqual(updater.os_updates_busy(), state != "inactive")

    def test_shared_asset_collision_and_active_release_cannot_be_overwritten(self):
        with tempfile.TemporaryDirectory() as directory:
            archive, manifest, _ = fixture(directory)
            root = instance(directory)
            stage = Path(directory) / "stage"
            u.unpack_verified(archive, manifest, stage)
            updater = u.Updater(root)
            shared = root / "www/assets/app-abc123.js"
            shared.parent.mkdir()
            shared.write_bytes(b"different old bytes")
            with self.assertRaisesRegex(u.UpdateError, "collision"):
                updater.prepare_site(stage, COMMIT)
            active = root / "www/releases" / COMMIT
            updater.promote("releases/" + COMMIT)
            with self.assertRaisesRegex(u.UpdateError, "active_release"):
                updater.prepare_site(stage, COMMIT)
            self.assertTrue(active.exists())

    def test_collation_mismatch_never_implicitly_reindexes(self):
        with tempfile.TemporaryDirectory() as directory:
            updater = u.Updater(instance(directory))
            updater._queries = queries()
            commands = []

            def sql(command, **kwargs):
                commands.append(command)
                return json.dumps(["postgres", True, False, "old", "new"])

            updater.sql = sql
            with self.assertRaisesRegex(u.UpdateError, "collation_rebuild_requires"):
                updater.collation_guard({"runtime": {"postgresMajor": 17, "reviewed": True}})
            self.assertEqual(len(commands), 1)


class NativeWebsiteEnquiryTests(unittest.TestCase):
    @staticmethod
    def native_fixture(directory, *, enquiry=False):
        root = Path(directory)
        stage = root / "stage"
        stage.mkdir()
        paths = [u.NativeRelease.PREFIX + "luminovia-" + name for name in u.NativeRelease.BINS]
        elf = bytearray(64)
        elf[:7] = b"\x7fELF\x02\x01\x01"
        elf[16:20] = b"\x03\x00\x3e\x00"
        files = {}
        for path in paths:
            files[path] = bytes(elf)
        if enquiry:
            files[u.NativeRelease.WEBSITE_ENQUIRY] = bytes(elf)
        for path, data in files.items():
            destination = stage / path
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.write_bytes(data)
        manifest_files = [{"path": path, "size": len(data), "sha256": sha(data)} for path, data in files.items()]
        build = {
            "schemaVersion": 1, "commit": COMMIT, "toolchain": "1.100.1",
            "target": "x86_64-unknown-linux-gnu", "profile": "release",
            "features": ["calendar-api", "finance-db"],
            "binaries": [{key: entry[key] for key in ("path", "size", "sha256")} for entry in manifest_files if entry["path"] in paths],
            "sourceTree": "e" * 40, "cargoLockSha256": "f" * 64,
        }
        if enquiry:
            entry = next(item for item in manifest_files if item["path"] == u.NativeRelease.WEBSITE_ENQUIRY)
            build["websiteEnquiry"] = {key: entry[key] for key in ("path", "size", "sha256")}
        meta = u.NativeRelease.PREFIX + "build.json"
        build_bytes = json.dumps(build).encode()
        (stage / meta).parent.mkdir(parents=True, exist_ok=True)
        (stage / meta).write_bytes(build_bytes)
        manifest_files.append({"path": meta, "size": len(build_bytes), "sha256": sha(build_bytes)})
        return stage, {"commit": COMMIT, "files": manifest_files}, build

    def inventory(self, directory, *, enquiry=False):
        stage, manifest, build = self.native_fixture(directory, enquiry=enquiry)
        host = u.Updater(instance(directory))
        release = u.NativeRelease(host, {"PORTAL_RUST_RUNTIME": "1", "PORTAL_RUST_READER_LOGIN": "native_reader"})
        release.inventory(stage, manifest)
        return stage, manifest, build, release

    def test_optional_website_enquiry_is_verified_but_not_installed(self):
        with tempfile.TemporaryDirectory() as directory:
            _, _, _, release = self.inventory(directory, enquiry=True)
            self.assertNotIn(u.NativeRelease.WEBSITE_ENQUIRY, [item["path"] for item in release.binaries])
        with tempfile.TemporaryDirectory() as directory:
            self.inventory(directory, enquiry=False)

    def test_website_enquiry_manifest_and_record_must_be_a_typed_exact_pair(self):
        cases = ("missing_record", "missing_file", "wrong_path", "wrong_size", "boolean_size", "wrong_hash", "extra_key", "invalid_elf")
        for case in cases:
            with self.subTest(case=case), tempfile.TemporaryDirectory() as directory:
                stage, manifest, build = self.native_fixture(directory, enquiry=True)
                if case == "missing_record":
                    build.pop("websiteEnquiry")
                elif case == "missing_file":
                    manifest["files"] = [item for item in manifest["files"] if item["path"] != u.NativeRelease.WEBSITE_ENQUIRY]
                elif case == "wrong_path":
                    build["websiteEnquiry"]["path"] = "deploy/hostinger/finance/other"
                elif case == "wrong_size":
                    build["websiteEnquiry"]["size"] += 1
                elif case == "boolean_size":
                    build["websiteEnquiry"]["size"] = True
                elif case == "wrong_hash":
                    build["websiteEnquiry"]["sha256"] = "0" * 64
                elif case == "extra_key":
                    build["websiteEnquiry"]["extra"] = True
                elif case == "invalid_elf":
                    artifact = stage / u.NativeRelease.WEBSITE_ENQUIRY
                    artifact.write_bytes(b"not an ELF executable".ljust(64, b"!"))
                    entry = next(item for item in manifest["files"] if item["path"] == u.NativeRelease.WEBSITE_ENQUIRY)
                    data = artifact.read_bytes()
                    entry.update(size=len(data), sha256=sha(data))
                    build["websiteEnquiry"].update(size=len(data), sha256=sha(data))
                meta = u.NativeRelease.PREFIX + "build.json"
                build_bytes = json.dumps(build).encode()
                (stage / meta).write_bytes(build_bytes)
                meta_entry = next(item for item in manifest["files"] if item["path"] == meta)
                meta_entry.update(size=len(build_bytes), sha256=sha(build_bytes))
                host = u.Updater(instance(directory))
                release = u.NativeRelease(host, {"PORTAL_RUST_RUNTIME": "1", "PORTAL_RUST_READER_LOGIN": "native_reader"})
                expected_error = "invalid_native_binary" if case == "invalid_elf" else "website_enquiry"
                with self.assertRaisesRegex(u.UpdateError, expected_error):
                    release.inventory(stage, manifest)


if __name__ == "__main__":
    unittest.main()
