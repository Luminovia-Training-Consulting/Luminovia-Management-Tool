# Probe a same-major PostgreSQL image against a private copy of the stopped cluster. Expose no candidate network ports and never mount active original data into the candidate.
"""Validate a same-major engine against a private, stopped-cluster copy.

The active source cluster is never mounted into the candidate. This hook runs
only while the caller holds the maintenance lock, has stopped the API writers,
and has created its fresh complete update backup. No network ports are opened.
See https://www.postgresql.org/docs/17/backup-file.html.
"""

from __future__ import annotations

import datetime as dt
import hashlib
import json
import os
import re
import shutil
import stat
import subprocess
import tempfile
import time
import uuid
from pathlib import Path

IMAGE = re.compile(r"supabase/postgres:17\.[A-Za-z0-9._-]+@sha256:[a-f0-9]{64}\Z")
DB = "luminovia-supabase-db-1"
LABEL = "org.luminovia.postgres-preflight"



class PreflightError(Exception):
    pass


PLAN_SHA256 = "504bfdedcc30464ade763cb6e68768cdb36237bec30ccd08df810b806551f87f"


def preflight_plan(tree):
    path = Path(tree) / "deploy/hostinger/backups/database-queries.json"
    try:
        fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
        with os.fdopen(fd, "rb") as stream:
            if not stat.S_ISREG(os.fstat(fd).st_mode):
                raise PreflightError("unsafe_postgres_preflight_plan")
            data = stream.read(1024 * 1024 + 1)
        if len(data) > 1024 * 1024 or hashlib.sha256(data).hexdigest() != PLAN_SHA256:
            raise PreflightError("unreviewed_postgres_preflight_plan")
        plan = json.loads(data)["preflight"]
        if (not isinstance(plan, dict) or set(plan) != {"version", "databases", "collations", "databaseCollations", "fingerprint"}
                or not all(isinstance(value, str) and value.strip() for value in plan.values())):
            raise PreflightError("invalid_postgres_preflight_plan")
        return plan
    except (OSError, ValueError, KeyError, TypeError):
        raise PreflightError("invalid_postgres_preflight_plan") from None


def records(output, fields):
    for line in output.split("\n") if output else ():
        try:
            row = json.loads(line)
        except ValueError:
            raise PreflightError("invalid_postgres_preflight_record") from None
        if not isinstance(row, dict) or set(row) != fields:
            raise PreflightError("invalid_postgres_preflight_record")
        yield row


def database_names(output):
    names = [row["name"] for row in records(output, {"name"})]
    if (not names or any(not isinstance(name, str) or not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]{0,62}", name)
                         for name in names) or len(set(names)) != len(names)):
        raise PreflightError("unsupported_postgres_database_name")
    return sorted(names)


def verify_collations(output):
    for row in records(output, {"stored", "actual"}):
        if not isinstance(row["stored"], str) or row["stored"] != row["actual"]:
            raise PreflightError("postgres_collation_migration_requires_review")


# Accept only an immutable PostgreSQL 17 pin; another major requires a separate migration.
def validate_image(image):
    if not isinstance(image, str) or not IMAGE.fullmatch(image):
        raise PreflightError("postgres_major_or_unpinned_image_requires_migration")


# Reject external tablespaces, symlinks and special files before copying the cluster.
def assert_plain_tree(path):
    path = Path(path)
    if path.is_symlink() or not path.is_dir() or any(p.is_symlink() for p in path.parents):
        raise PreflightError("unsafe_postgres_source_directory")
    for entry in path.rglob("*"):
        if entry.is_symlink() or not (entry.is_file() or entry.is_dir()):
            raise PreflightError("postgres_external_tablespace_or_special_file_requires_review")


def fingerprint(updater, verifier, script, container, database):
    # The signed DAO batch emits only section markers and sorted row digests.
    # Stream directly into the sandboxed verifier without buffering a database.
    options = (r"PGOPTIONS=-c default_transaction_read_only=on -c default_transaction_isolation=repeatable\ read "
               "-c search_path=pg_catalog,pg_temp -c timezone=UTC -c extra_float_digits=3")
    command = ["docker", "exec", "-i", "-e", options, container, "psql", "-X", "-qAt",
               "-U", "supabase_admin", "-d", database, "-v", "ON_ERROR_STOP=1", "-1", "-f", "-"]
    # A legacy release without any native binaries still uses the identical
    # digest stream. Never retry a failed native check via this profile.
    consumer = verifier if verifier is not None else ["/usr/bin/sha256sum"]
    try:
        with subprocess.Popen(consumer, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              stderr=subprocess.DEVNULL) as process:
            try:
                updater.command(command, data=script.encode(), output=process.stdin, timeout=150)
                output, _ = process.communicate(timeout=25)
            finally:
                if process.poll() is None:
                    process.kill()
    except (OSError, subprocess.SubprocessError):
        raise PreflightError("postgres_fingerprint_process_failed") from None
    if verifier is None:
        output = output.removesuffix(b"  -\n")
    else:
        output = output.removesuffix(b"\n")
    if (process.returncode or not re.fullmatch(rb"[0-9a-f]{64}", output)
            or output == hashlib.sha256(b"").hexdigest().encode()):
        raise PreflightError("invalid_postgres_fingerprint")
    return output.decode("ascii")


# Hash the canonically ordered check object for the result witness.
def canonical(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True, separators=(",", ":")).encode()).hexdigest()


# Probe an owned networkless cluster copy after quiescence and a fresh backup; resume the old database before starting the candidate.
def run_preflight(updater, tree, candidate_image, native=None):
    validate_image(candidate_image)
    root = Path(updater.root).resolve()
    maintenance = root / "www/maintenance.enabled"
    if not maintenance.is_file():
        raise PreflightError("postgres_preflight_requires_maintenance")
    writers = updater.writers()
    if "functions" not in writers:
        # A retired container may still exist after switching profiles.
        for selector in (["--filter", "name=^/luminovia-supabase-functions-1$"],
                         ["--filter", "label=com.docker.compose.project=luminovia-supabase",
                          "--filter", "label=com.docker.compose.service=functions"]):
            if updater.command(["docker", "ps", *selector, "--format", "{{.ID}}"]).strip():
                raise PreflightError("postgres_preflight_requires_stopped_writers")
    for service in writers:
        running = updater.command(["docker", "inspect", "--format", "{{.State.Running}}", "luminovia-supabase-" + service + "-1"]).decode().strip()
        if running != "false":
            raise PreflightError("postgres_preflight_requires_stopped_writers")
    backup = Path(updater.state.get("lastBackup", ""))
    if not backup.is_relative_to(root / "private/update-backups") or not (backup / "manifest.json").is_file():
        raise PreflightError("postgres_preflight_requires_fresh_update_backup")
    metadata = json.loads((backup / "manifest.json").read_text())
    stamp = dt.datetime.fromisoformat(metadata.get("createdAt", ""))
    if metadata.get("status") != "complete" or stamp.tzinfo is None or not 0 <= (dt.datetime.now(dt.timezone.utc) - stamp).total_seconds() < 1200:
        raise PreflightError("postgres_preflight_requires_fresh_update_backup")

    mounts = json.loads(updater.command(["docker", "inspect", "--format", "{{json .Mounts}}", DB]))
    by_destination = {row["Destination"]: row for row in mounts}
    data = Path(by_destination["/var/lib/postgresql/data"]["Source"])
    config = Path(by_destination["/etc/postgresql-custom"]["Source"])
    if data.resolve() != root / "data/postgres":
        raise PreflightError("unexpected_postgres_data_directory")
    assert_plain_tree(data)
    assert_plain_tree(config)
    size = sum(p.stat().st_size for p in data.rglob("*") if p.is_file())
    if size > 1024 ** 3:
        raise PreflightError("postgres_preflight_development_size_limit")
    if shutil.disk_usage(root).free < 2 * size + 2 * 1024 ** 3:
        raise PreflightError("insufficient_space_for_postgres_preflight")

    plan = preflight_plan(tree)
    databases = database_names(updater.sql(plan["databases"], user="supabase_admin"))
    verifier = native.verifier_command(tree, "--fingerprint-preflight") if native is not None else None
    baseline = {name: fingerprint(updater, verifier, plan["fingerprint"], DB, name) for name in databases}
    settings = json.loads(updater.compose("backend", ["config", "--format", "json"], tree=tree))["services"]["db"]
    if settings["image"] != candidate_image:
        raise PreflightError("postgres_candidate_configuration_mismatch")
    # A rehearsal uses only the candidate's internal socket. Never forward
    # the extra host directory or create it inside the networkless clone.
    command = list(settings.get("command", []))
    extra = "/run/luminovia-postgres"
    mounts = [v for v in settings.get("volumes", []) if v.get("target") == extra
              or v.get("source") == extra + "/socket"]
    if mounts or any(extra in arg for arg in command):
        if (len(mounts) != 1 or mounts[0].get("type") != "bind"
                or mounts[0].get("source") != extra + "/socket" or mounts[0].get("target") != extra
                or command[-2:] != ["-c", "unix_socket_directories=/var/run/postgresql," + extra]
                or any(extra in arg or "unix_socket_directories" in arg for arg in command[:-2])):
            raise PreflightError("postgres_candidate_socket_configuration_mismatch")
        command = command[:-2]
    environment = settings["environment"]
    if any(not re.fullmatch(r"[A-Z_][A-Z0-9_]*", key) or "\n" in str(value) or "\r" in str(value) for key, value in environment.items()):
        raise PreflightError("unsafe_postgres_candidate_environment")

    private = root / "private/postgres-preflight"
    private.mkdir(mode=0o700, parents=True, exist_ok=True)
    private.chmod(0o700)
    name = "luminovia-pg-preflight-" + uuid.uuid4().hex
    created = False
    old_stopped = False
    temporary = Path(tempfile.mkdtemp(prefix="candidate-", dir=private))
    try:
        clone_data, clone_config = temporary / "data", temporary / "config"
        clone_data.mkdir(mode=0o700);
        clone_config.mkdir(mode=0o700)
        try:
            old_stopped = True
            updater.compose("backend", ["stop", "db"])
            updater.command(["cp", "-a", "--reflink=auto", str(data) + "/.", str(clone_data)], timeout=600)
            updater.command(["cp", "-a", "--reflink=auto", str(config) + "/.", str(clone_config)], timeout=120)
        finally:
            updater.compose("backend", ["up", "-d", "--wait", "db"])
            old_stopped = False

        env_file = temporary / "candidate.env"
        fd = os.open(env_file, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(fd, "w") as stream:
            stream.write("".join(key + "=" + str(value) + "\n" for key, value in environment.items()))
        updater.command(["docker", "create", "--name", name, "--label", LABEL + "=" + name,
                         "--network", "none", "--log-driver", "none", "--memory", "384m", "--pids-limit", "256",
                         "--security-opt", "no-new-privileges:true", "--env-file", str(env_file),
                         "--mount", "type=bind,source=" + str(clone_data) + ",target=/var/lib/postgresql/data",
                         "--mount", "type=bind,source=" + str(clone_config) + ",target=/etc/postgresql-custom",
                         candidate_image, *command], timeout=120)
        created = True
        updater.command(["docker", "start", name])
        ready = False
        for _ in range(120):
            try:
                updater.command(["docker", "exec", name, "pg_isready", "-U", "postgres"], timeout=5)
                ready = True
                break
            except Exception:
                time.sleep(1)
        if not ready:
            raise PreflightError("postgres_candidate_not_ready")

        # Query only the owned candidate container with a timeout and ON_ERROR_STOP.
        def sql(query, database="postgres"):
            raw = updater.command(["docker", "exec", "-i", name, "psql", "-U", "supabase_admin", "-d", database,
                                   "-X", "-qAt", "-v", "ON_ERROR_STOP=1"], data=query.encode(), timeout=120).decode().strip()
            return raw

        version = sql(plan["version"])
        if not version.isdigit() or int(version) // 10000 != 17:
            raise PreflightError("postgres_candidate_wrong_major")
        if database_names(sql(plan["databases"])) != databases:
            raise PreflightError("postgres_candidate_database_inventory_changed")
        for database in databases:
            if fingerprint(updater, verifier, plan["fingerprint"], name, database) != baseline[database]:
                raise PreflightError("postgres_candidate_data_or_permissions_changed")
            verify_collations(sql(plan["collations"], database))
        verify_collations(sql(plan["databaseCollations"]))
        return {"status": "passed", "candidateImage": candidate_image, "major": 17,
                "databasesChecked": len(databases), "baselineDigest": canonical(baseline),
                "dataAndPermissionsExact": True, "network": "none", "sourceClusterNeverMounted": True}
    finally:
        if old_stopped:
            updater.compose("backend", ["up", "-d", "--wait", "db"])
        if created:
            owner = updater.command(["docker", "inspect", "--format", '{{index .Config.Labels "' + LABEL + '"}}', name]).decode().strip()
            if owner != name:
                raise PreflightError("postgres_preflight_cleanup_ownership_mismatch")
            updater.command(["docker", "rm", "--force", name])
        shutil.rmtree(temporary)