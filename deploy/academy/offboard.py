#!/usr/bin/env python3
"""Export a dedicated Academy's retained courses, learner records and files to an encrypted ZIP."""

import argparse
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import re
import select
import stat
import subprocess
import sys
import tempfile
import time
from uuid import UUID, uuid4

import recovery

FORMAT = "luminovia-academy-export/1"
OPERATOR = "/usr/local/libexec/luminovia/luminovia-academy"
STORAGE_BINARY = "/usr/local/libexec/luminovia/luminovia-storage-export"
BUFFER_SIZE = 64 * 1024
LINE_LIMIT = 16 * 1024 * 1024
REQUEST_LIMIT = 1024
PACK_TIMEOUT = 120
PACK_ERROR = "Academy export could not verify the private snapshot"
MAX_FILE_SIZE = 104_857_600
CONTAINER_ID = re.compile(r"[0-9a-f]{64}")


def require_storage_binary(record):
    """Accept only the dedicated read-only file bind, with no overlapping mounts."""
    binary = Path(STORAGE_BINARY)
    matches = []
    error = "a protected read-only Storage export mount is required"
    for mount in record["Mounts"]:
        target = Path(mount["Destination"])
        if not target.is_absolute() or ".." in target.parts:
            recovery.fail(error)
        if target.is_relative_to(binary) or binary.is_relative_to(target):
            matches.append(mount)
    if (len(matches) != 1 or matches[0].get("Type") != "bind"
            or matches[0].get("Source") != STORAGE_BINARY
            or matches[0]["Destination"] != STORAGE_BINARY
            or matches[0].get("RW") is not False):
        recovery.fail(error)
    protected_binary(STORAGE_BINARY)


class ExportDocker(recovery.Docker):
    def export_state(self, root):
        """Only the dedicated DB and Storage may be active on the backend."""
        services = {}
        for record in self.containers(project_only=False, include_stopped=False):
            labels = record["Config"]["Labels"] or {}
            service = labels.get("com.docker.compose.service")
            dedicated = labels.get("com.docker.compose.project") == self.project
            if dedicated:
                if service not in {"db", "storage"} or service in services:
                    recovery.fail("stop all dedicated services except database and Storage")
                services[service] = record
            elif self.project + "-backend" in record["NetworkSettings"]["Networks"]:
                recovery.fail("another container can access the dedicated export backend")
            for mount in record["Mounts"]:
                if not mount.get("RW") or not mount.get("Source"):
                    continue
                source = Path(mount["Source"]).resolve()
                # A second writable bind can otherwise modify the read-only helper.
                if Path(STORAGE_BINARY).is_relative_to(source):
                    recovery.fail("a protected read-only Storage export mount is required")
                if not dedicated and (source.is_relative_to(root) or root.is_relative_to(source)):
                    recovery.fail("another container can write academy export inputs")

        containers = {}
        for name, destination, directory in (
            ("db", "/var/lib/postgresql/data", "postgres"),
            ("storage", "/var/lib/storage", "storage"),
        ):
            record = services.get(name)
            if (record is None or record["State"]["Status"] != "running"
                    or recovery.DIGEST.fullmatch(record["Config"]["Image"]) is None
                    or any((record["NetworkSettings"].get("Ports") or {}).values())
                    or set(record["NetworkSettings"]["Networks"]) != {self.project + "-backend"}
                    or CONTAINER_ID.fullmatch(record["Id"]) is None):
                recovery.fail("export requires private, digest-pinned dedicated database and Storage containers")
            self.require_mount(record, "bind", destination, root / "data" / directory)
            if name == "storage":
                require_storage_binary(record)
            containers[name] = record["Id"]
        return containers

    @staticmethod
    @contextmanager
    def database(container):
        # One repeatable read and two pipes. Neither the private evidence
        # rows nor any intermediate export are written as plaintext files.
        binary = operator_binary()
        with operator_stream(binary, "--offboard-read") as script:
            with docker_stream([
                "exec", "-i", "--user", "postgres", container,
                "psql", "-wXqAt", "-U", "postgres", "-d", "postgres",
            ], stdin=script) as facts:
                with operator_stream(binary, "--offboard-filter", facts) as output:
                    yield output

    @staticmethod
    def file(container, name):
        # Only the canonical object path crosses the exec boundary. Storage
        # authentication stays inside the dedicated container.
        return docker_stream(["exec", container, STORAGE_BINARY, name])


def operator_binary():
    """Resolve the protected release binary for the private export protocol."""
    return protected_binary(os.environ.get("PORTAL_ACADEMY_OPERATOR_BIN", OPERATOR))


def protected_binary(location):
    path = Path(location)
    if not path.is_absolute() or ".." in path.parts:
        recovery.fail("an absolute Academy executable path is required")
    for entry in (*reversed(path.parents), path):
        info = entry.lstat()
        regular = stat.S_ISREG(info.st_mode) if entry == path else stat.S_ISDIR(info.st_mode)
        if not regular or info.st_uid != 0 or info.st_mode & 0o022:
            recovery.fail("the Academy executable must be a protected root-owned release binary")
    if not os.access(path, os.X_OK):
        recovery.fail("the Academy binary is not executable")
    return path


@contextmanager
def operator_stream(binary, action, stdin=subprocess.DEVNULL):
    with subprocess.Popen(
        [binary, action], stdin=stdin, stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL, env=recovery.COMMAND_ENV,
    ) as process:
        try:
            yield process.stdout
            if process.wait(timeout=30) != 0:
                recovery.fail("Academy export could not verify the private snapshot")
        except BaseException:
            if process.poll() is None:
                process.kill()
            raise


@contextmanager
def docker_stream(args, stdin=subprocess.DEVNULL):
    with subprocess.Popen(
        ["docker", "--host=unix:///var/run/docker.sock", *args],
        stdin=stdin, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
        env=recovery.COMMAND_ENV,
    ) as process:
        try:
            yield process.stdout
            if process.wait(timeout=30) != 0:
                recovery.fail("private export source did not complete")
        except BaseException:
            if process.poll() is None:
                process.kill()
            raise


def read_line(source):
    line = source.readline(LINE_LIMIT + 1)
    if not line.endswith(b"\n") or len(line) > LINE_LIMIT:
        recovery.fail("incomplete or oversized export record")
    return line


def send(process, data):
    """Write all bytes without blocking on a failed or stalled packer."""
    pending = memoryview(data)
    while pending:
        try:
            written = process.stdin.write(pending)
        except BrokenPipeError:
            recovery.fail(PACK_ERROR)
        if written:
            pending = pending[written:]
            continue
        # The operator cannot request a file until this phase is sealed.
        readable, writable, _ = select.select([process.stderr], [process.stdin], [], PACK_TIMEOUT)
        if readable or not writable:
            recovery.fail(PACK_ERROR)


def request(process):
    """Read one bounded, private control line. Never surface child diagnostics."""
    line = bytearray()
    deadline = time.monotonic() + PACK_TIMEOUT
    while len(line) < REQUEST_LIMIT:
        remaining = deadline - time.monotonic()
        if remaining <= 0 or not select.select([process.stderr], [], [], remaining)[0]:
            recovery.fail(PACK_ERROR)
        block = process.stderr.read(REQUEST_LIMIT - len(line))
        if not block:
            recovery.fail(PACK_ERROR)
        line.extend(block)
        if b"\n" in line:
            if line.count(b"\n") != 1 or not line.endswith(b"\n"):
                recovery.fail(PACK_ERROR)
            return bytes(line)
    recovery.fail(PACK_ERROR)


def file_request(line):
    def fields(pairs):
        record = dict(pairs)
        if len(pairs) != 2 or record.keys() != {"object_path", "size_bytes"}:
            recovery.fail(PACK_ERROR)
        return record

    try:
        record = json.loads(line.decode("utf-8"), object_pairs_hook=fields)
        if not isinstance(record, dict):
            recovery.fail(PACK_ERROR)
        name, size = record["object_path"], record["size_bytes"]
        segments = name.split("/") if isinstance(name, str) else []
        if (len(segments) != 3 or any(str(UUID(part)) != part for part in segments)
                or type(size) is not int or not 0 < size <= MAX_FILE_SIZE):
            recovery.fail(PACK_ERROR)
    except (ValueError, RecursionError):
        recovery.fail(PACK_ERROR)
    return name, size


def transfer(process, expected, edition, docker, containers):
    header = {"installation_id": expected["installation_id"], "edition": edition,
              "release": expected["source_revision"]}
    send(process, json.dumps(header).encode("ascii") + b"\n")
    with docker.database(containers["db"]) as source:
        while True:
            line = read_line(source)
            if line in (b"@sealed\n", b"@ok\n"):
                recovery.fail(PACK_ERROR)
            send(process, line)
            if line == b"@complete\n":
                if source.read(1):
                    recovery.fail("incomplete export transaction")
                break
    # A complete marker alone is insufficient. Every upstream process must
    # exit successfully before the packer can issue the first Storage request.
    send(process, b"@sealed\n")
    process.stdin.flush()
    while (line := request(process)) != b"@done\n":
        name, remaining = file_request(line)
        with docker.file(containers["storage"], name) as source:
            while remaining:
                block = source.read(min(BUFFER_SIZE, remaining))
                if not block or len(block) > remaining:
                    recovery.fail("retained file bytes differ from the approved version")
                send(process, block)
                remaining -= len(block)
            if source.read(1):
                recovery.fail("retained file bytes differ from the approved version")
        send(process, b"@ok\n")
        process.stdin.flush()
    process.stdin.close()
    if process.wait(timeout=30) != 0 or process.stderr.read(1):
        recovery.fail(PACK_ERROR)


def pack(output, expected, edition, recipient, docker, containers):
    binary = operator_binary()
    with recovery.encrypt_archive(output, recipient, "data export encryption failed") as encrypted:
        with subprocess.Popen(
            [binary, "--offboard-pack"], stdin=subprocess.PIPE, stdout=encrypted,
            stderr=subprocess.PIPE, bufsize=0, env=recovery.COMMAND_ENV,
        ) as process:
            try:
                os.set_blocking(process.stdin.fileno(), False)
                transfer(process, expected, edition, docker, containers)
            except BaseException:
                if process.poll() is None:
                    process.kill()
                raise


def export(root, expected, recipient, docker):
    if not re.fullmatch(r"age1[02-9ac-hj-np-z]{58}", recipient):
        recovery.fail("give the customer's X25519 age public recipient")
    backup_root = root / "backups"
    recovery.plain(backup_root, stat.S_ISDIR, private=True)
    with recovery.operator_lock(root, ".recovery.lock"):
        edition = recovery.runtime_configuration(root, expected, database_stopped=False)
        containers = docker.export_state(root)
        with tempfile.TemporaryDirectory(prefix=".partial-export-", dir=backup_root) as staging:
            output = Path(staging) / "export.zip.age"
            pack(output, expected, edition, recipient, docker, containers)
            if (recovery.runtime_configuration(root, expected, database_stopped=False) != edition
                    or docker.export_state(root) != containers):
                recovery.fail("export sources changed during encryption")
            with output.open("rb") as encrypted:
                checksum = hashlib.file_digest(encrypted, "sha256").hexdigest()
            final = backup_root / ("offboarding-" + uuid4().hex + ".zip.age")
            recovery.publish_encrypted_archive(output, final)
        return {
            "installation_id": expected["installation_id"], "release": expected["source_revision"],
            "format": FORMAT, "export": str(final), "sha256": checksum,
        }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("runtime_root")
    parser.add_argument("installation_id")
    parser.add_argument("release")
    parser.add_argument("--recipient", required=True)
    args = parser.parse_args()
    try:
        if sys.platform != "linux" or os.geteuid() != 0:
            recovery.fail("run export as the Linux installation operator with sudo")
        root = recovery.root_directory(args.runtime_root, existing=True)
        expected = recovery.identity_for(root, args.installation_id, args.release)
        print(json.dumps(export(root, expected, args.recipient, ExportDocker(expected["compose_project"]))))
    except recovery.RecoveryError as error:
        print("Academy export rejected: " + str(error), file=sys.stderr)
        return 1
    except (OSError, subprocess.SubprocessError, ValueError, KeyError, TypeError):
        print("Academy export rejected: the private runtime, records or encrypted output could not be verified.",
              file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
