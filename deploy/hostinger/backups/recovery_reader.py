#!/usr/bin/env python3
"""Replicate pinned ciphertext and rehearse recovery on an independent reader."""

import argparse
import datetime as dt
import fcntl
import hashlib
import json
import os
import re
import shutil
import stat
import subprocess
import sys
import tempfile
from pathlib import Path

from complete_backup import (
    BackupError, MAX_MANIFEST_BYTES, open_private_file, read_backup_manifest,
    replica_freshness, verify_complete, verify_replica, utc, write_json,
)


MIN_FREE_AFTER_COPY = 1024 ** 3
SET_ID = re.compile(r"\d{8}T\d{6}Z-[0-9a-f]{12}", re.ASCII)
PIN = re.compile(r"[0-9a-f]{64}")
RESTORE = Path(__file__).with_name("restore_complete.mjs").resolve()


def configured_path(value):
    if not isinstance(value, str):
        raise BackupError("reader_configuration_requires_absolute_paths")
    path = Path(value)
    if not path.is_absolute() or path == path.parent or ".." in path.parts:
        raise BackupError("reader_configuration_requires_absolute_paths")
    if any(item.is_symlink() for item in (path, *path.parents)):
        raise BackupError("reader_path_cannot_be_a_symbolic_link")
    return path


def paths_overlap(first, second):
    return first == second or first in second.parents or second in first.parents


def read_private_json(path):
    with open_private_file(path) as stream:
        data = stream.read(1024 ** 2 + 1)
    if len(data) > 1024 ** 2:
        raise BackupError("reader_metadata_too_large")
    try:
        value = json.loads(data)
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise BackupError("invalid_reader_metadata") from error
    if not isinstance(value, dict):
        raise BackupError("invalid_reader_metadata")
    return value


def pin_fields(receipt):
    backup = receipt.get("backup")
    pin = receipt.get("manifestSha256")
    if not isinstance(backup, str) or not SET_ID.fullmatch(backup) or not isinstance(pin, str) or not PIN.fullmatch(pin):
        raise BackupError("invalid_reader_manifest_receipt")
    return backup, pin


def emit_pin(path):
    path = configured_path(str(path.absolute()))
    with open_private_file(path / "manifest.json") as stream:
        manifest_bytes = stream.read(MAX_MANIFEST_BYTES + 1)
    if len(manifest_bytes) > MAX_MANIFEST_BYTES:
        raise BackupError("backup_manifest_too_large")
    pin = hashlib.sha256(manifest_bytes).hexdigest()
    receipt = {"backup": path.name, "manifestSha256": pin}
    pin_fields(receipt)
    verify_complete(path, expected_manifest_sha256=pin)
    return receipt


def load_config(path):
    config = read_private_json(configured_path(str(path.absolute())))
    source = configured_path(config.get("source"))
    replicas = configured_path(config.get("replicas"))
    pin = configured_path(config.get("pin"))
    if paths_overlap(source, replicas) or paths_overlap(source, pin) or paths_overlap(replicas, pin):
        raise BackupError("replica_source_destination_and_pin_must_be_separate")
    directory = replicas.lstat()
    if not stat.S_ISDIR(directory.st_mode) or directory.st_uid != os.geteuid() or directory.st_mode & 0o077:
        raise BackupError("reader_requires_private_replica_directory")
    hours = config.get("maxAgeHours", 26)
    if type(hours) is not int or not 1 <= hours <= 48:
        raise BackupError("invalid_backup_freshness_limit")
    return {"source": source, "replicas": replicas, "pin": pin, "maxAgeHours": hours,
            "identity": config.get("identity"), "age": config.get("age")}


def sync_directory(path):
    descriptor = os.open(path, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        os.fsync(descriptor)
    finally:
        os.close(descriptor)


def copy_part(source, destination, *, maximum, exact=None):
    with open_private_file(source) as incoming:
        size = os.fstat(incoming.fileno()).st_size
        if size > maximum or (exact is not None and size != exact):
            raise BackupError("source_backup_part_length_changed")
        descriptor = os.open(destination, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(descriptor, "wb") as outgoing:
            remaining = size
            while remaining:
                chunk = incoming.read(min(remaining, 1024 ** 2))
                if not chunk:
                    raise BackupError("source_backup_part_length_changed")
                outgoing.write(chunk)
                remaining -= len(chunk)
            if incoming.read(1):
                raise BackupError("source_backup_part_length_changed")
            outgoing.flush()
            os.fsync(outgoing.fileno())


def checked_replica(config, receipt):
    backup, pin = pin_fields(receipt)
    return {"backup": backup, **verify_replica(config["replicas"] / backup,
                                               manifest_sha256=pin, max_age_hours=config["maxAgeHours"])}


def previous_replica(replicas):
    path = replicas / "verified-replica.json"
    try:
        return read_private_json(path)
    except FileNotFoundError as error:
        raise BackupError("no_verified_replica") from error


def prevent_rollback(replicas, candidate):
    try:
        previous = read_private_json(replicas / "verified-replica.json")
    except FileNotFoundError:
        return
    former_backup, former_pin = pin_fields(previous)
    if (former_backup, former_pin) == pin_fields(candidate):
        return
    if former_backup == candidate["backup"]:
        raise BackupError("reader_rejects_replaced_backup_pin")
    if dt.datetime.fromisoformat(candidate["backupCompletedAt"]) <= dt.datetime.fromisoformat(previous["backupCompletedAt"]):
        raise BackupError("reader_rejects_older_backup_pin")


def replicate(config):
    replicas = config["replicas"]
    backup, pin = pin_fields(read_private_json(config["pin"]))
    receipt = {"backup": backup, "manifestSha256": pin}
    destination = replicas / backup
    if os.path.lexists(destination):
        verified = checked_replica(config, receipt)
        prevent_rollback(replicas, verified)
    else:
        source = config["source"] / backup
        manifest = read_backup_manifest(source, expected_manifest_sha256=pin)
        freshness = replica_freshness(manifest, max_age_hours=config["maxAgeHours"])
        prevent_rollback(replicas, {**receipt, **freshness})
        required = sum(part["bytes"] for part in manifest["parts"].values()) + MAX_MANIFEST_BYTES
        if shutil.disk_usage(replicas).free < required + MIN_FREE_AFTER_COPY:
            raise BackupError("reader_insufficient_disk_replicas_preserved")
        with tempfile.TemporaryDirectory(prefix=".incoming-", dir=replicas) as temporary:
            candidate = Path(temporary) / backup
            candidate.mkdir(mode=0o700)
            copy_part(source / "manifest.json", candidate / "manifest.json", maximum=MAX_MANIFEST_BYTES)
            read_backup_manifest(candidate, expected_manifest_sha256=pin)
            for name, metadata in manifest["parts"].items():
                size = metadata["bytes"]
                copy_part(source / name, candidate / name, maximum=size, exact=size)
            staged = {**config, "replicas": Path(temporary)}
            verified = checked_replica(staged, receipt)
            sync_directory(candidate)
            candidate.rename(destination)
            sync_directory(replicas)
    write_json(replicas / "verified-replica.json", verified)
    return verified


def drill(config):
    replicas = config["replicas"]
    backup, pin = pin_fields(previous_replica(replicas))
    source = replicas / backup
    manifest = read_backup_manifest(source, expected_manifest_sha256=pin)
    replica_freshness(manifest, max_age_hours=config["maxAgeHours"])
    identity = configured_path(config["identity"])
    age = str(configured_path(config["age"])) if config["age"] is not None else "age"
    if any(paths_overlap(identity, path) for path in (replicas, config["source"], config["pin"])):
        raise BackupError("recovery_key_must_be_kept_separately")
    with open_private_file(identity):
        pass  # The existing native restore CLI consumes the private identity directly.
    with tempfile.TemporaryDirectory(prefix=".drill-", dir=replicas) as temporary:
        report = Path(temporary) / "native-report.json"
        result = subprocess.run(["node", str(RESTORE), "--backup", str(source),
                                 "--identity", str(identity), "--report", str(report),
                                 "--age", age, "--manifest-sha256", pin],
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        if result.returncode:
            raise BackupError("isolated_native_restore_failed")
        native_report = read_private_json(report)
        if native_report.get("status") != "passed":
            raise BackupError("isolated_native_restore_evidence_missing")
        receipt = {"status": "isolated_restore_verified", "backup": backup,
                   "manifestSha256": pin, "checkedAt": utc(), "native": native_report}
        write_json(replicas / "verified-restore.json", receipt)
        return {key: receipt[key] for key in ("status", "backup", "manifestSha256", "checkedAt")}


def error_code(error):
    return str(error) if isinstance(error, BackupError) else "reader_io_or_metadata_failure"


def run_operation(config, name, operation):
    # Separate locks allow a new encrypted set to arrive while the prior immutable set is being drilled.
    replicas = config["replicas"]
    path = replicas / f"{name}.lock"
    descriptor = os.open(path, os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW | os.O_NONBLOCK, 0o600)
    with os.fdopen(descriptor, "rb+") as lock:
        info = os.fstat(lock.fileno())
        if not stat.S_ISREG(info.st_mode) or info.st_uid != os.geteuid() or info.st_mode & 0o077:
            raise BackupError("unsafe_reader_lock")
        try:
            fcntl.flock(lock.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError as error:
            raise BackupError(f"reader_{name}_already_running") from error
        attempt = replicas / f"last-{name}-attempt.json"
        started = utc()
        write_json(attempt, {"status": "running", "startedAt": started})
        try:
            result = operation(config)
        except (BackupError, OSError, ValueError, KeyError) as error:
            write_json(attempt, {"status": "failed", "startedAt": started, "finishedAt": utc(), "errorCode": error_code(error)})
            raise
        write_json(attempt, {**result, "startedAt": started, "finishedAt": utc()})
        return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("pin").add_argument("--backup", type=Path, required=True)
    for action in ("replicate", "drill", "check-fresh"):
        commands.add_parser(action).add_argument("--config", type=Path, required=True)
    args = parser.parse_args()
    os.umask(0o077)
    try:
        if args.command == "pin":
            result = emit_pin(args.backup)
        else:
            config = load_config(args.config)
            operations = {"replicate": replicate, "drill": drill}
            if args.command == "check-fresh":
                result = checked_replica(config, previous_replica(config["replicas"]))
            else:
                result = run_operation(config, args.command, operations[args.command])
        print(json.dumps(result, sort_keys=True))
    except (BackupError, OSError, ValueError, KeyError) as error:
        print(json.dumps({"status": "failed", "errorCode": error_code(error)}, sort_keys=True), file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
