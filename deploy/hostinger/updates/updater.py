#!/usr/bin/env python3
# CMS development updater bound to exact main/release identity. Fence public writers, back up data and retain recovery state before runtime changes; never automatically rewind data after the API reopens.
"""Pull verified public main releases; keep all credentials and data on this VM."""

from __future__ import annotations

import argparse
import contextlib
import datetime as dt
import fcntl
import grp
import hashlib
import http.client
import importlib.util
import ipaddress
import json
import os
import pwd
import re
import shutil
import socket
import stat
import struct
import subprocess
import sys
import tarfile
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid
from pathlib import Path, PurePosixPath

REPOSITORY = "Luminovia-Training-Consulting/Luminovia-Management-Tool"
BRANCH = "main"
CMS_RELEASE_PREFIX = "cms-dev-"
API = "https://api.github.com/repos/" + REPOSITORY
DB = "luminovia-supabase-db-1"
SHA = re.compile(r"[a-f0-9]{40}\Z")
HASH = re.compile(r"[a-f0-9]{64}\Z")
IMAGE = re.compile(r"[A-Za-z0-9./_-]+(?::[A-Za-z0-9._-]+)?@sha256:[a-f0-9]{64}\Z")
EDGE_RUNTIME = frozenset("deploy/hostinger/selfhost/runtime/" + name for name in (
    "edge-runtime.d.ts", "index.ts", "memory-pressure.ts", "safe-log.ts", "worker-dispatch.mjs",
)) | frozenset({
    "deploy/hostinger/supabase/upstream/volumes/functions/deno.jsonc",
    "supabase/functions/_shared/deno.lock",
    "supabase/functions/course-documents/deno.lock",
})
# SHA-256 of sorted ASCII paths, LF-separated without a trailing newline.
# Bind sandbox output to the controller's reviewed handoffs before use.
EDGE_GROUP_DIGESTS = {
    "all_edge_handlers_native": "62b6f72b36af4d7fc1173c8c56d1dc1a05b239df5470c041a198893ef1706b9a",
    "branding": "abfde9427edf364db0e5b14ae44d3cd855ff4ea5717fe57e8be198bc12348e57",
    "direct_accounts": "d56398fa3d7c43cc989c56609ce56eb938d34a0707a1fe34538a95790425fb3b",
    "documents": "ac1a23301b20aecdc2c71aee8e9b23d2c8ada6190cfb607b52e1f75334a06554",
    "integration": "6c0c11c6b7db0ade3e287a4520a9e26da1101b7deab001d4abff95c0a9cdb4bd",
    "invite": "1a3b74e6cb6270aaa10d9fefb2d6d0bccf7689ac09c528fa4a6684663c7f38a7",
    "login": "7d0d2ac1e4b529a0a49ae479bc05365796e9438d42aae4a5f3896a1f8b7d6c8d",
    "lti": "2fd6aac6f417d94a12b79a255e014bd1a88593aea3876dbed09c344f458d6cf7",
    "lti_full": "bba9fe5334bb671e3cffb9fb64b6737bdb825f154ced758f7ccf85ee27052bf8",
    "mail_admin": "f5db10fe9457ea057170b719c9a45b01b0355989683d492802a0c1392b53015d",
    "no_edge": "ca5f423335ffc4e1a5ea0c3d34e476edea2a898bd1646b5ac90ac7fa8b59cc5f",
    "portal": "3f9e4a9f22b585d6b474b4ad1e43ed204e84841927a758be81d7789f59732ae2",
    "website": "d30eefafb50c3dcc80c98887d20be46b75eb05589493cca76447fbc09a26f950",
}
WRITERS = ["auth", "rest", "realtime", "storage", "api-gw", "functions"]
MAX_ARCHIVE = 64 * 1024 * 1024
MAX_UNPACKED = 512 * 1024 * 1024
MAX_FILE = 64 * 1024 * 1024
# Match the UTF-16 string length used by package.mjs.
MAX_RELEASE_PATH = 250
MIN_FREE = 2 * 1024 * 1024 * 1024
# Fenced migrations should not wait for contended locks or rely on killing
# the Docker client to cancel an active PostgreSQL transaction.
MIGRATION_LOCK_TIMEOUT_MS = 5_000
MIGRATION_STATEMENT_TIMEOUT_MS = 180_000
MIGRATION_TRANSACTION_TIMEOUT_MS = 240_000
MIGRATION_BATCH_TIMEOUT_SECONDS = 900
CAPTURE_PLAN = "deploy/hostinger/backups/database-queries.json"
RETIRED_DATABASE_HELPERS = {
    "deploy/hostinger/maintenance/pg_preflight.py": "e6e7b7ff3b1eb939fdbffd069ed1e77ed5a983dbf390abc5a453803b7548cfcd",
    "deploy/hostinger/finance/native-database.py": "1d418244f20fd794186ddc79e4bbf297ce12c190fe18d8f8e286b1acca8d7262",
}
MONITOR_SCRIPT = "deploy/hostinger/maintenance/deployment_monitor.py"
MONITOR_SERVICE = "deploy/hostinger/maintenance/luminovia-deployment-monitor.service"
MONITOR_LAUNCHER_HASH = "93c1adfd6b26b41faeeba123454dbd332bf6b78653ef75857a514e98bd066a66"
OLD_SUMMARY = "deploy/hostinger/backups/database-summary.sql"
OLD_SUMMARY_HASH = "3d61275808ecf0a67d10887f7a1435aa75603a4c8f0e597728b8966c31ba109b"
NATIVE_COMPOSE_RETIREMENTS = {
    "deploy/hostinger/finance/native-compose.yml": "c733fa40d88cbfa56b33d2d847d592ac08d57f2ead098750a418bf05e3bcbd9e",
    # Schema 5 does not run Logflare or Supavisor. These are source mounts,
    # never the databases or schemas already present in an installation.
    "deploy/hostinger/supabase/upstream/volumes/db/logs.sql": "f0463ce5030907acef49326d2bffd36002df0718035071be7c99bd7fc897c63d",
    "deploy/hostinger/supabase/upstream/volumes/db/pooler.sql": "df97ebe148d94cfb92a5e37ebf972dfd496be195f0915ecf14396b2cf50efecb",
    "deploy/hostinger/supabase/upstream/volumes/db/webhooks.sql": "05a61316b899374253891cbba66ce073d9273f33983c3f47961eda3aa26c2823",
}

# The offline Rust release planner reads this as a JSON list. Keep historical
# names for digest-checked cleanup even after deleting a source module.
RETIRED_EDGE_MODULES = frozenset([
    "supabase/functions/_shared/invitation-rejection-legacy.ts",
    "supabase/functions/_shared/portal-http-methods.ts",
    "supabase/functions/_shared/rpc-client-legacy.ts",
    "supabase/functions/accounts/invitation-legacy.ts",
    "supabase/functions/accounts/deletion-legacy.ts",
    "supabase/functions/accounts/deletion-worker.ts",
    "supabase/functions/accounts/roles-legacy.ts",
    "supabase/functions/calendar-feed/handler.ts",
    "supabase/functions/calendar-feed/index.ts",
    "supabase/functions/calendar-feed/legacy.ts",
    "supabase/functions/company-integration/handler.ts",
    "supabase/functions/company-integration/legacy.ts",
    "supabase/functions/course-documents/attendance-csv.ts",
    "supabase/functions/course-documents/legacy.ts",
    "supabase/functions/course-documents/passport.ts",
    "supabase/functions/course-documents/pdf.ts",
    "supabase/functions/course-documents/pdf-render.ts",
    "supabase/functions/course-documents/vendor/pdf-runtime.js",
    "supabase/functions/course-documents/vendor/pdf-runtime.d.ts",
    "supabase/functions/files/evidence-legacy.ts",
    "supabase/functions/files/avatar.ts",
    "supabase/functions/files/academy-pwa-assets.ts",
    "supabase/functions/files/asset-gateway-legacy.ts",
    "supabase/functions/files/asset-query-legacy.ts",
    "supabase/functions/files/academy-material.ts",
    "supabase/functions/files/pwa-legacy.ts",
    "supabase/functions/files/qualification-download.ts",
    "supabase/functions/files/format-legacy.ts",
    "supabase/functions/files/upload-legacy.ts",
    "supabase/functions/files/scanner-legacy.ts",
    "supabase/functions/files/upload-modes.ts",
    "supabase/functions/human-login/legacy.ts",
    "supabase/functions/human-recovery/index.ts",
    "supabase/functions/invite-lecturer/invitation-legacy.ts",
    "supabase/functions/learning-lti/advantage-legacy.ts",
    "supabase/functions/learning-lti/ags-legacy.ts",
    "supabase/functions/learning-lti/tool-jwt-legacy.ts",
    "supabase/functions/learning-lti/authorization-legacy.ts",
    "supabase/functions/learning-lti/deep-link-legacy.ts",
    "supabase/functions/learning-lti/message-legacy.ts",
    "supabase/functions/learning-lti/registration-legacy.ts",
    "supabase/functions/portal-api/legacy-route.ts",
    "supabase/functions/website-enquiries/legacy.ts"
])
# Earlier controllers recorded these asset paths without individual digests.
# Both known provenance documents were distributed with the same font.
PDF_NOTICES = "deploy/hostinger/licenses/DejaVu/"
PDF_LICENSE_HASH = "7a083b136e64d064794c3419751e5c7dd10d2f64c108fe5ba161eae5e5958a93"
LEGACY_PDF_ASSETS = {
    "supabase/functions/course-documents/assets/DejaVuSans.ttf": {
        "6038a160b491e121c1f12c7bccb4a9c8730296e3adc1086a059404ed84b7451c"},
    "supabase/functions/course-documents/assets/LICENSE-DejaVu.txt": {PDF_LICENSE_HASH},
    "supabase/functions/course-documents/assets/README.md": {
        "2cb3545d91179ff310c9c27e105bc449869dc3c4aae160df5339f6f7f8b0d6f0",
        "e16b53da19e49441f0cf3246dde06819ce9dc8e7279a433e48a75f673fda29f4"},
}
LEGACY_DELIVERY_ENTRYPOINTS = frozenset({
    "deploy/hostinger/notification-mail/worker.py",
    "deploy/hostinger/notification-push/worker.mjs",
    "deploy/hostinger/company-course-webhook/worker.mjs",
})
LEGACY_DELIVERY_FILES = LEGACY_DELIVERY_ENTRYPOINTS | {
    "deploy/hostinger/notification-push/provenance.json",
    *(f"deploy/hostinger/notification-{family}/{filename}"
      for family in ("mail", "push")
      for filename in (f"luminovia-notification-{family}.service",
                       f"luminovia-notification-{family}.timer", "worker.env.example")),
}
# Retire only files previously installed and fingerprinted by this updater.
LEGACY_RELAY_INPUTS = frozenset({
    "scripts/mail-relay.py",
    "deploy/hostinger/selfhost/migrate-mail-relay-env.mjs",
})
CONTROLLER = "deploy/hostinger/updates/updater.py"
REBOOT_PENDING = Path("/run/luminovia-reboot-pending")
MAINTENANCE_LOCK = Path("/run/lock/luminovia-maintenance.lock")
REVIEWED_ROOT_UID = 0
REVIEWED_PLAN_FORMAT = "luminovia-reviewed-migration-plan-v1"
REVIEWED_PLAN_MAX_TTL = 7200
MIGRATION_BEGIN = re.compile(r"\s*(?:--[^\n]*\n\s*)*begin(?:\s+transaction)?\s*;", re.I)
MIGRATION_COMMIT = re.compile(r"^\s*commit;\s*\Z", re.I | re.M)
TRANSACTION_COMMANDS = {"BEGIN", "START", "COMMIT", "END", "ROLLBACK", "ABORT", "SAVEPOINT", "RELEASE", "PREPARE"}


# Stable operator error; keep internal output and secrets out of the public reason.
class UpdateError(Exception):
    """A stable, non-sensitive operator reason code."""


# Identify only transient image-pull failures before any runtime/data mutation.
class RuntimeImagePullError(UpdateError):
    """A registry pull failed before application or persistent-data mutation."""


# Return a timezone-aware UTC timestamp for persistent operational state.
def now():
    return dt.datetime.now(dt.timezone.utc).isoformat()


# Hash the complete file incrementally rather than loading large artifacts into memory.
def digest(path):
    value = hashlib.sha256()
    with Path(path).open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            value.update(chunk)
    return value.hexdigest()


# Enforce 0700 on the private target directory and reject a symlink at that target.
def private_directory(path):
    path = Path(path)
    path.mkdir(parents=True, exist_ok=True, mode=0o700)
    if path.is_symlink() or not path.is_dir():
        raise UpdateError("unsafe_private_directory")
    path.chmod(0o700)


# Write state to an exclusive private temporary file before atomically replacing the previous document.
def atomic_json(path, value):
    path = Path(path)
    private_directory(path.parent)
    temporary = path.with_name(path.name + "." + uuid.uuid4().hex + ".tmp")
    descriptor = os.open(temporary, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(descriptor, "w", encoding="utf-8") as stream:
        json.dump(value, stream, sort_keys=True, indent=2)
        stream.write("\n")
        stream.flush()
        os.fsync(stream.fileno())
    os.replace(temporary, path)


# Read simple environment assignments as data without evaluating shell expressions.
def read_environment(path, *, unique=()):
    result = {}
    for raw in Path(path).read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        match = re.fullmatch(r"([A-Z][A-Z0-9_]*)=(.*)", line)
        if not match:
            raise UpdateError("invalid_private_environment")
        key, value = match.groups()
        if key in result and key.startswith(unique):
            raise UpdateError("duplicate_native_setting")
        if len(value) >= 2 and value[0] == value[-1] and value[0] in "\"'":
            value = value[1:-1]
        if any(ord(character) < 32 for character in value):
            raise UpdateError("invalid_private_environment")
        result[key] = value
    return result


# Limit archive targets to the known app tree; reject private paths and traversal.
def allowed_path(name):
    if (
        not isinstance(name, str)
        or not name
        or len(name) > MAX_RELEASE_PATH
        or len(name.encode("utf-16-le", errors="surrogatepass")) > 2 * MAX_RELEASE_PATH
        or "\\" in name
        or "\x00" in name
    ):
        return False
    path = PurePosixPath(name)
    if path.is_absolute() or any(part in ("", ".", "..") for part in name.split("/")):
        return False
    if name != path.as_posix() or any(part in ("private", ".local", ".git", "node_modules") for part in path.parts):
        return False
    if any(part.startswith(".env") and part != ".env.example" for part in path.parts):
        return False
    if name.startswith("site/"):
        return not any(part.startswith(".env") for part in path.parts)
    return name == "scripts/mail-relay.py" or name.startswith(("supabase/functions/", "supabase/migrations/", "deploy/hostinger/"))


# Pin the Rust storage journal DAO output before crossing the sandbox boundary.
DATABASE_PROBES_SHA256 = "c51a919c05470702089d193dbbe8c450810d1f6002eea536d0faf88abc4a055d"
SCHEDULE_QUERY_SHA256 = "c3022275025ec656c57c6943bd4cdebfe8e2462781a12e32cb10876253e55319"
STORAGE_HISTORY_QUERY_SHA256 = "f9a603ae3c4789f6b0a55fc871d821553ba909c0949c865e4207b2a9263266cd"

KVM_PREFIX = {
    "count": 784,
    "through": "20261213161000",
    "sha256": "c2024add8f4ad4d00782487dba8aa62aadd6a9ec53df74dedc50f05004b71110",
}


def check_prefix(manifest, versions):
    if "installedMigrationPrefix" not in manifest:
        return False
    if manifest["installedMigrationPrefix"] != KVM_PREFIX or any(v <= KVM_PREFIX["through"] for v in versions):
        raise UpdateError("invalid_installed_migration_prefix")
    return True


def validate_manifest(value):
    if not isinstance(value, dict) or value.get("schemaVersion") != 1:
        raise UpdateError("invalid_release_manifest")
    if value.get("repository") != REPOSITORY or value.get("branch") != BRANCH:
        raise UpdateError("wrong_release_repository_or_branch")
    if not SHA.fullmatch(str(value.get("commit", ""))) or not HASH.fullmatch(str(value.get("archiveSha256", ""))):
        raise UpdateError("invalid_release_identity")
    files = value.get("files")
    if not isinstance(files, list) or not 1 <= len(files) <= 4096:
        raise UpdateError("invalid_release_file_list")
    by_path = {}
    total = 0
    for item in files:
        if not isinstance(item, dict) or not allowed_path(item.get("path")):
            raise UpdateError("unsafe_release_path")
        name, size = item["path"], item.get("size")
        if name in by_path or isinstance(size, bool) or not isinstance(size, int) or not 0 <= size <= MAX_FILE:
            raise UpdateError("invalid_release_file_size_or_duplicate")
        if not HASH.fullmatch(str(item.get("sha256", ""))):
            raise UpdateError("invalid_release_file_hash")
        total += size
        by_path[name] = item
    if total > MAX_UNPACKED or "site/index.html" not in by_path:
        raise UpdateError("invalid_release_total_size_or_entrypoint")
    for required in ("deploy/hostinger/compose.yml", "deploy/hostinger/selfhost/compose.yml", "deploy/hostinger/Caddyfile"):
        if required not in by_path:
            raise UpdateError("missing_runtime_configuration")
    runtime = value.get("runtime")
    if not isinstance(runtime, dict) or runtime.get("postgresMajor") != 17:
        raise UpdateError("postgres_major_requires_manual_migration")
    images = runtime.get("images")
    if not isinstance(images, list) or not images:
        raise UpdateError("missing_reviewed_image_inventory")
    seen = set()
    for item in images:
        if not isinstance(item, dict) or not re.fullmatch(r"[a-z][a-z0-9-]*", str(item.get("service", ""))):
            raise UpdateError("invalid_image_inventory")
        if item["service"] == "clamav":
            raise UpdateError("retired_runtime_service")
        if item["service"] in seen or not IMAGE.fullmatch(str(item.get("image", ""))):
            raise UpdateError("unpinned_or_duplicate_runtime_image")
        seen.add(item["service"])
    build = value.get("publicBuild")
    if not isinstance(build, dict) or not HASH.fullmatch(str(build.get("publishableKeySha256", ""))):
        raise UpdateError("missing_public_build_identity")
    migrations = value.get("migrations")
    if not isinstance(migrations, list):
        raise UpdateError("missing_migration_inventory")
    versions = set()
    for migration in migrations:
        if not isinstance(migration, dict) or not re.fullmatch(r"[0-9]{14}", str(migration.get("version", ""))):
            raise UpdateError("invalid_migration_inventory")
        path = migration.get("path")
        if path not in by_path or not re.fullmatch(r"supabase/migrations/[0-9]{14}_[a-z0-9_]+\.sql", path):
            raise UpdateError("invalid_migration_inventory")
        if path.split("/")[-1][:14] != migration["version"] or migration["version"] in versions:
            raise UpdateError("duplicate_or_mismatched_migration")
        if migration.get("sha256") != by_path[path]["sha256"]:
            raise UpdateError("mismatched_migration_hash")
        versions.add(migration["version"])
    check_prefix(value, versions)
    expected = {path for path in by_path if path.startswith("supabase/migrations/")}
    if expected != {item["path"] for item in migrations}:
        raise UpdateError("incomplete_migration_inventory")
    return by_path


# Validate archive entries before exclusive extraction; reject links, duplicates and unexpected files.
def unpack_verified(archive, manifest, destination):
    files = validate_manifest(manifest)
    if Path(archive).stat().st_size > MAX_ARCHIVE or digest(archive) != manifest["archiveSha256"]:
        raise UpdateError("archive_hash_or_size_mismatch")
    private_directory(destination)
    seen = set()
    with tarfile.open(archive, "r:gz") as source:
        for member in source:
            name = member.name.rstrip("/") if member.isdir() else member.name
            if member.isdir():
                if not any(item.startswith(name + "/") for item in files):
                    raise UpdateError("unexpected_archive_directory")
                continue
            if not member.isfile() or not allowed_path(name) or name not in files or name in seen:
                raise UpdateError("unsafe_or_unlisted_archive_member")
            if member.size != files[name]["size"]:
                raise UpdateError("archive_member_size_mismatch")
            target = Path(destination) / name
            target.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
            stream = source.extractfile(member)
            if stream is None:
                raise UpdateError("unreadable_archive_member")
            value = hashlib.sha256()
            descriptor = os.open(target, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
            with os.fdopen(descriptor, "wb") as output:
                remaining = member.size
                while remaining:
                    chunk = stream.read(min(1024 * 1024, remaining))
                    if not chunk:
                        raise UpdateError("truncated_archive_member")
                    output.write(chunk)
                    value.update(chunk)
                    remaining -= len(chunk)
            if value.hexdigest() != files[name]["sha256"]:
                raise UpdateError("archive_member_hash_mismatch")
            # Static files/configuration must be readable by their existing container UIDs.
            target.chmod(0o644)
            seen.add(name)
    if seen != set(files):
        raise UpdateError("missing_archive_member")


# Mask SQL comments and quoted content for conservative classification without executing SQL.
def visible_sql(source):
    """Remove SQL quoted values/comments while retaining executable statement tokens."""
    result = []
    index = 0
    while index < len(source):
        if source.startswith("--", index):
            end = source.find("\n", index + 2)
            index = len(source) if end == -1 else end
            result.append(" ")
        elif source.startswith("/*", index):
            depth = 1
            index += 2
            while index < len(source) and depth:
                if source.startswith("/*", index):
                    depth += 1
                    index += 2
                elif source.startswith("*/", index):
                    depth -= 1
                    index += 2
                else:
                    index += 1
            if depth:
                raise UpdateError("invalid_migration_sql")
            result.append(" ")
        elif source[index] in "\"'":
            quote = source[index]
            escaped = quote == "'" and index > 0 and source[index - 1] in "Ee" and (index < 2 or not (source[index - 2].isalnum() or source[index - 2] == "_"))
            index += 1
            while index < len(source):
                if source[index] == quote:
                    if index + 1 < len(source) and source[index + 1] == quote:
                        index += 2
                        continue
                    index += 1
                    break
                if source[index] == "\\" and escaped:
                    index += 2
                else:
                    index += 1
            else:
                raise UpdateError("invalid_migration_sql")
            result.append(" ")
        # PostgreSQL treats a dollar delimiter immediately after an identifier
        # as part of that identifier. Recognize a quote opener only at a token
        # boundary so an identifier suffix cannot hide later SQL from policy.
        elif (
            source[index] == "$"
            and (index == 0 or not (source[index - 1].isalnum() or source[index - 1] in "_$"))
            and (match := re.match(r"\$(?:[A-Za-z_][A-Za-z0-9_]*)?\$", source[index:]))
        ):
            delimiter = match.group()
            end = source.find(delimiter, index + len(delimiter))
            if end < 0:
                raise UpdateError("invalid_migration_sql")
            index = end + len(delimiter)
            result.append(" ")
        else:
            result.append(source[index])
            index += 1
    return "".join(result)


def migration_execution_source(source):
    """Add a transaction only to these exact released SQL sources."""
    if hashlib.sha256(source.encode()).hexdigest() in {
        "6f818242ba0b1da6f4e001f1ca1b374940cc329c36be49564a6c0e9fe59fafd2",
        "51ea63a26ae826ca177ed5a5c300730d11339ba8df7facf1be86429a9f7d8da5",
        "1af2468506fe28aa26ad29b4dbac6f871fcfec71800fa01377e6201cf13be8a4",
        "a95b69fbca6231edc433a727a25988a81d9e9e2728c22ef7b01ca041a0cef76d",
        "e7f7c2952b40bc2f9416aef07f60f4c75e24e427398a5798f5d477c4ac1e094b",
    }:
        return "BEGIN;\n" + source + "\nCOMMIT;\n"
    return source


def migration_statements(source):
    """Validate the envelope shared by automatic and reviewed migration paths."""
    source = migration_execution_source(source)
    visible = visible_sql(source)
    statements = [part.strip() for part in visible.split(";") if part.strip()]
    if len(statements) < 2 or statements[0].lower() not in ("begin", "begin transaction") or statements[-1].lower() != "commit":
        raise UpdateError("migration_requires_single_transaction")
    if not MIGRATION_BEGIN.match(source) or not MIGRATION_COMMIT.search(source):
        raise UpdateError("migration_transaction_delimiters_require_own_lines")
    return statements[1:-1]


# Reject destructive or ambiguous migrations in the automatic path; retain separate operator review.
def compatible_migration(source):
    for statement in migration_statements(source):
        upper = statement.upper()
        first = upper.split()[0]
        if first in TRANSACTION_COMMANDS or first in {"DROP", "TRUNCATE", "DELETE", "UPDATE", "MERGE", "EXECUTE", "DO", "CALL", "COPY", "VACUUM", "REINDEX", "CLUSTER"}:
            raise UpdateError("migration_requires_operator_review")
        if first == "ALTER" and re.search(r"\b(DROP|RENAME|SYSTEM)\b|\bALTER\s+COLUMN\b", upper):
            raise UpdateError("migration_requires_operator_review")
        if first == "INSERT" and re.search(r"\bDO\s+UPDATE\b", upper):
            raise UpdateError("migration_requires_operator_review")
        if first == "WITH" and re.search(r"\b(DELETE|UPDATE|INSERT|MERGE|CALL)\b", upper):
            raise UpdateError("migration_requires_operator_review")
        if re.search(r"\bSTANDARD_CONFORMING_STRINGS\b", upper):
            raise UpdateError("migration_requires_operator_review")


def reviewed_transaction(source):
    """Only the exact reviewed SQL may cross the automatic policy boundary.

    Review is not permission to escape the one-transaction/history envelope or
    alter the parser's string semantics. The ordinary classifier stays intact.
    """
    for statement in migration_statements(source):
        upper = statement.upper()
        if upper.split()[0] in TRANSACTION_COMMANDS or re.search(r"\bSTANDARD_CONFORMING_STRINGS\b|\bALTER\s+SYSTEM\b|\bCOPY\b.*\bPROGRAM\b", upper):
            raise UpdateError("reviewed_migration_transaction_escape")


def canonical_digest(value):
    """Bind all structured release fields without depending on JSON whitespace."""
    return hashlib.sha256(json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True, allow_nan=False).encode()).hexdigest()


# Pin this subset separately. The installed controller can outlive a change
# to unrelated backup probes and must never execute arbitrary candidate text.
UPDATER_PLAN_SHA256 = "fbf2126c0a74fa0189446d086bbca6af72c23570c610b7944345b3d3abe0ca41"


def verified_queries(queries):
    if canonical_digest(queries) != UPDATER_PLAN_SHA256:
        raise UpdateError("unverified_updater_queries")
    return queries


def installed_queries(source):
    try:
        path = source / CAPTURE_PLAN
        fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
        with os.fdopen(fd, "rb") as stream:
            info = os.fstat(fd)
            if not stat.S_ISREG(info.st_mode) or info.st_size > 1024 ** 2:
                raise UpdateError("unsafe_updater_queries")
            payload = stream.read(1024 ** 2 + 1)
        if len(payload) != info.st_size:
            raise UpdateError("unsafe_updater_queries")
        return verified_queries(json.loads(payload)["updater"])
    except (OSError, ValueError, TypeError, KeyError, RecursionError):
        raise UpdateError("invalid_updater_queries") from None


def compatibility_collations(raw):
    # Same row contract and safety checks as maintenance/database_dao.rs.
    changed, seen = [], set()
    try:
        for line in raw.split("\n") if raw else ():
            row = json.loads(line)
            if not isinstance(row, list) or len(row) != 5:
                raise ValueError()
            name, allowed, template, stored, actual = row
            if (not isinstance(name, str) or not 1 <= len(name.encode()) <= 63 or "\0" in name
                    or name in seen or len(seen) >= 4096 or type(allowed) is not bool
                    or type(template) is not bool or any(v is not None and not isinstance(v, str)
                                                       for v in (stored, actual))):
                raise ValueError()
            seen.add(name)
            if stored is not None and stored != actual:
                if not allowed or not re.fullmatch(r"[a-zA-Z0-9_-]+", name):
                    raise UpdateError("collation_rebuild_requires_operator_review")
                changed.append(name)
        if "postgres" not in seen:
            raise ValueError()
    except (ValueError, RecursionError):
        raise UpdateError("invalid_database_inventory") from None
    return changed


def fsync_directory(path):
    """Persist an exclusive plan/tombstone entry, including new subdirectories."""
    descriptor = os.open(path, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        os.fsync(descriptor)
    finally:
        os.close(descriptor)


def validate_reviewed_plan_time(plan):
    """Check lifetime again at consumption after potentially slow network calls."""
    try:
        issued = dt.datetime.fromisoformat(plan["createdAt"])
        expires = dt.datetime.fromisoformat(plan["expiresAt"])
        current = dt.datetime.now(dt.timezone.utc)
        if issued.tzinfo is None or expires.tzinfo is None or not 0 < (expires - issued).total_seconds() <= REVIEWED_PLAN_MAX_TTL or issued > current or current >= expires:
            raise ValueError()
    except (KeyError, ValueError, TypeError) as error:
        raise UpdateError("reviewed_plan_expired_or_invalid_time") from error


def history_inventory(history):
    """Keep source fingerprints, never database credentials or application rows."""
    if not isinstance(history, dict) or not history or len(history) > 4096:
        raise UpdateError("reviewed_plan_requires_existing_source_history")
    if any(not isinstance(version, str) or not re.fullmatch(r"[0-9]{14}", version) or not isinstance(source, str) for version, source in history.items()):
        raise UpdateError("invalid_reviewed_plan_history")
    result = []
    for version in sorted(history):
        result.append({"version": version, "sha256": hashlib.sha256(history[version].encode()).hexdigest()})
    return result


def imported_history(path):
    """Accept an explicit offline operator snapshot; apply still rereads live SQL."""
    try:
        rows = json.loads(Path(path).read_text(encoding="utf8"))
        if not isinstance(rows, list):
            raise ValueError()
        result = {}
        for row in rows:
            if not isinstance(row, dict) or set(row) != {"version", "source"} or row["version"] in result:
                raise ValueError()
            result[row["version"]] = row["source"]
        history_inventory(result)
        return result
    except (OSError, ValueError, TypeError, KeyError, UpdateError) as error:
        raise UpdateError("invalid_reviewed_plan_history_input") from error


# Wrap the same source in a transaction, advisory lock and exact history entry.
def migration_sql(source, version, name, *, queries, operator_reviewed=False, transaction_timeout_ms=MIGRATION_TRANSACTION_TIMEOUT_MS):
    # The batch may shorten the final transaction. PostgreSQL treats 0 as
    # unlimited, so a spent budget must stop before any SQL is issued.
    if not isinstance(transaction_timeout_ms, int) or not 1 <= transaction_timeout_ms <= MIGRATION_TRANSACTION_TIMEOUT_MS:
        raise UpdateError("invalid_migration_transaction_budget")
    if operator_reviewed:
        reviewed_transaction(source)
    else:
        compatible_migration(source)
    if not re.fullmatch(r"[0-9]{14}", version) or not re.fullmatch(r"[a-z0-9_]+", name):
        raise UpdateError("invalid_migration_identity")
    # psql has no protocol binds in file mode. The only variable slots in
    # this SeaQuery insert take restricted identifiers and UTF-8 hex digits.
    prefix, after_version, after_name, suffix = verified_queries(queries)["record"]
    record = "".join((prefix, version, after_version, name, after_name, source.encode().hex(), suffix, "\n"))
    execution = migration_execution_source(source)
    ending = MIGRATION_COMMIT.search(execution)
    command = execution[:ending.start()] + "\n" + record + "COMMIT;\n"
    opening = MIGRATION_BEGIN.match(command)
    limits = (
        f"\nSET LOCAL lock_timeout = {MIGRATION_LOCK_TIMEOUT_MS};\n"
        f"SET LOCAL statement_timeout = {min(MIGRATION_STATEMENT_TIMEOUT_MS, transaction_timeout_ms)};\n"
        f"SET LOCAL transaction_timeout = {transaction_timeout_ms};\n"
        + queries["lock"] + "\n"
    )
    return command[:opening.end()] + limits + command[opening.end():]


class NoHealthRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args):
        return None


# Restrict redirects to the release source's explicitly allowed HTTPS download targets.
class SafeRedirect(urllib.request.HTTPRedirectHandler):
    # Revalidate the redirect target before allowing the base handler to follow it.
    def redirect_request(self, request, response, code, message, headers, new_url):
        parsed = urllib.parse.urlparse(new_url)
        if parsed.scheme != "https" or parsed.username or parsed.password or parsed.port not in (None, 443) or parsed.hostname not in {"api.github.com", "github.com", "release-assets.githubusercontent.com", "objects.githubusercontent.com"}:
            raise UpdateError("unsafe_release_redirect")
        return super().redirect_request(request, response, code, message, headers, new_url)


class RemovalAccounts:
    """Optional, isolated GoTrue client. No automatic provisioning or fallback."""
    ADMIN = "service_role,luminovia_removal_auth"
    SERVICE = "removal-auth"
    BINARY = "luminovia-removal-auth"
    COMMAND = ["/app/" + BINARY]
    DIRECTORY = Path("/run/luminovia-removal-auth")
    ETC = Path("/etc/luminovia/removal-auth")
    FINANCE = Path("deploy/hostinger/finance")
    DROPIN = Path("luminovia-worker@removal.service.d/account.conf")
    FLAG = "PORTAL_RUST_REMOVAL_ACCOUNT"

    @staticmethod
    def require(ok):
        if not ok:
            raise UpdateError("native_account_removal_review_required")

    @classmethod
    def enabled(cls, env):
        flag = env.get(cls.FLAG, "0")
        cls.require(flag in ("0", "1") and os.environ.get(cls.FLAG, flag) == flag)
        if flag == "0":
            cls.require(not os.path.lexists(cls.DIRECTORY / "auth.sock"))
            return False
        cls.require(env.get("PORTAL_RUST_REMOVAL_WORKER") == "1"
                    and env.get("PORTAL_RUST_RUNTIME") == "1")
        return True

    @classmethod
    def disabled(cls, services):
        # Reject an overlay left active without the corresponding worker.
        functions = services.get("functions", {}).get("environment", {})
        auth = services.get("auth", {}).get("environment", {})
        cls.require(cls.SERVICE not in services and functions.get(cls.FLAG, "0") == "0"
                    and "luminovia_removal_auth" not in auth.get("GOTRUE_JWT_ADMIN_ROLES", ""))

    def __init__(self, env, ident):
        try:
            self.uid = pwd.getpwnam("luminovia-removal").pw_uid
            self.gid = grp.getgrnam("luminovia-removal").gr_gid
        except KeyError as error:
            raise UpdateError("native_account_removal_identity_required") from error
        self.require(self.uid not in (0, 10001, 10002) and self.gid > 0
                     and ident != str(uuid.UUID(int=0))
                     and env.get("PORTAL_RUST_REMOVAL_UID") == str(self.uid)
                     and env.get("PORTAL_RUST_REMOVAL_GID") == str(self.gid)
                     and env.get("PORTAL_RUST_INSTALLATION_ID") == ident)
        self.environment = {"LUMINOVIA_INSTALLATION_ID": ident, "LUMINOVIA_REMOVAL_UID": str(self.uid)}

    def provisioned(self, manifest, files):
        inventory = {item["path"]: item["sha256"] for item in manifest["files"]}
        for relative in (self.DROPIN, "native-removal-auth.yml", self.BINARY):
            self.require(str(self.FINANCE / relative) in inventory)
        dropin = Path("/etc/systemd/system") / self.DROPIN
        local = self.ETC.parent / "removal/auth.key"
        try:
            for path, uid, mode in ((self.ETC, 0, 0o700), (self.DIRECTORY, 10002, 0o750)):
                info = path.lstat()
                self.require(stat.S_ISDIR(info.st_mode) and info.st_uid == uid and stat.S_IMODE(info.st_mode) == mode)
            self.require(self.DIRECTORY.lstat().st_gid == self.gid)
            info = dropin.lstat()
            self.require(stat.S_ISREG(info.st_mode) and info.st_uid == 0 and not info.st_mode & 0o022
                         and digest(dropin) == inventory[str(self.FINANCE / self.DROPIN)])
            files[dropin] = inventory[str(self.FINANCE / self.DROPIN)]
            for path, uid in ((local, 0), (self.ETC / "auth.key", 10002), (self.ETC / "auth.jwt", 10002)):
                info = path.lstat()
                self.require(stat.S_ISREG(info.st_mode) and info.st_uid == uid and info.st_nlink == 1
                             and stat.S_IMODE(info.st_mode) == 0o600 and 0 < info.st_size <= 16385)
                if path.name == "auth.key":
                    self.require(info.st_size in (64, 65))
            # Compare the two separately delivered IPC keys, never the JWT.
            files[local] = digest(local)
            self.require(files[local] == digest(self.ETC / "auth.key"))
            files[self.ETC / "auth.key"] = files[local]
            # Neither copy may reuse the Edge-facing IPC secret. Compare
            # normalized bytes to account for a trailing newline.
            worker_key = self.ETC.parent / "workers/removal.key"
            edge_key = self.ETC.parent / "edge-keys/removal.key"
            secret = local.read_bytes().removesuffix(b"\n")
            self.require(re.fullmatch(rb"[a-fA-F0-9]{64}", secret)
                         and all(secret != k.read_bytes().removesuffix(b"\n") for k in (worker_key, edge_key)))
        except OSError as error:
            raise UpdateError("native_account_removal_credentials_required") from error

    def mounts(self, tree):
        return {self.COMMAND[0]: (str(Path(tree) / self.FINANCE / self.BINARY), True),
                "/run/credentials/auth.key": (str(self.ETC / "auth.key"), True),
                "/run/credentials/auth.jwt": (str(self.ETC / "auth.jwt"), True),
                str(self.DIRECTORY): (str(self.DIRECTORY), False)}

    def rendered(self, tree, services, direct_accounts=False):
        bridge = services.get(self.SERVICE, {})
        mounts = bridge.get("volumes", [])
        auth = services.get("auth", {}).get("environment", {})
        binary = Path(tree) / self.FINANCE / self.BINARY
        self.require(binary.is_file() and not binary.is_symlink())
        self.require(auth.get("GOTRUE_JWT_ADMIN_ROLES") == self.ADMIN
                     and bridge.get("image") == services.get("api-gw", {}).get("image")
                     and bridge.get("network_mode") == "service:auth"
                     and bridge.get("user") == "10002:" + str(self.gid)
                     and bridge.get("environment") == self.environment
                     and bridge.get("entrypoint") == self.COMMAND and not bridge.get("command")
                     and bridge.get("healthcheck", {}).get("test") == ["CMD", *self.COMMAND, "--health"]
                     and bridge.get("read_only") is True and not bridge.get("privileged")
                     and bridge.get("cap_drop") == ["ALL"]
                     and "no-new-privileges:true" in bridge.get("security_opt", [])
                     and all(not bridge.get(k) for k in ("ports", "cap_add", "devices",
                                                        "group_add", "volumes_from", "secrets", "configs"))
                     and len(mounts) == 4 and all(v.get("type") == "bind" for v in mounts)
                     and {v["target"]: (v["source"], v.get("read_only", False)) for v in mounts} == self.mounts(tree))
        accounts = Path(tree) / "supabase/functions/accounts/index.ts"
        if not direct_accounts:
            self.require(self.FLAG in accounts.read_text(encoding="utf-8"))

    def running(self, host):
        # Compare only public role and installation settings. Never print
        # GoTrue's environment, which also contains the signing secret.
        def service_id(name):
            value = host.compose("backend", ["ps", "--quiet", name]).decode().strip()
            self.require(re.fullmatch(r"[a-f0-9]{64}", value))
            return value

        def configured(container, expected):
            fields = " ".join('"' + k + '"' for k in expected)
            template = ('{{range .Config.Env}}{{if eq (index (split . "=") 0) ' + fields
                        + '}}{{println .}}{{end}}{{end}}')
            lines = host.command(["docker", "inspect", "--type=container", "--format", template, container])
            self.require(sorted(lines.decode().strip().splitlines()) == sorted(k + "=" + v for k, v in expected.items()))

        container = service_id(self.SERVICE)
        auth = service_id("auth")
        configured(auth, {"GOTRUE_JWT_ADMIN_ROLES": self.ADMIN})
        configured(container, self.environment)

        def inspect(template):
            return json.loads(host.command(["docker", "inspect", "--type=container", "--format",
                                            "{{json " + template + "}}", container]))

        # Docker binds a specific inode. Check the live executable against
        # the installed release, including after restoring an earlier version.
        pid = inspect(".State.Pid")
        binary = host.source / self.FINANCE / self.BINARY
        metadata = host.source / NativeRelease.PREFIX / "build.json"
        try:
            info = binary.lstat()
            build = metadata.lstat()
            self.require(stat.S_ISREG(build.st_mode) and build.st_uid == 0 and build.st_nlink == 1
                         and not build.st_mode & 0o022 and 1 <= build.st_size <= 16384)
            record = json.loads(metadata.read_bytes())["removalAuth"]
            self.require(type(pid) is int and pid > 1 and binary.samefile(f"/proc/{pid}/exe")
                         and stat.S_ISREG(info.st_mode) and info.st_uid == 0 and info.st_nlink == 1
                         and stat.S_IMODE(info.st_mode) == 0o755
                         and record == {"path": str(self.FINANCE / self.BINARY),
                                        "size": info.st_size, "sha256": digest(binary)})
        except (OSError, ValueError, KeyError, TypeError) as error:
            raise UpdateError("native_account_removal_binary_required") from error
        gateway = service_id("api-gw")
        image = host.command(["docker", "inspect", "--type=container", "--format", "{{.Image}}", gateway])
        mounts = inspect(".Mounts")
        self.require(inspect(".Image") == image.decode().strip()
                     and inspect(".HostConfig.NetworkMode") == "container:" + auth
                     and inspect(".Config.User") == "10002:" + str(self.gid)
                     and inspect(".Config.Entrypoint") == self.COMMAND
                     and not inspect(".Config.Cmd")
                     and inspect(".HostConfig.ReadonlyRootfs") is True
                     and inspect(".HostConfig.Privileged") is False
                     and not inspect(".HostConfig.CapAdd")
                     and inspect(".HostConfig.CapDrop") == ["ALL"]
                     and "no-new-privileges:true" in inspect(".HostConfig.SecurityOpt")
                     and inspect(".Config.Healthcheck.Test") == ["CMD", *self.COMMAND, "--health"]
                     and inspect(".State.Health.Status") == "healthy"
                     and len(mounts) == 4 and all(v["Type"] == "bind" for v in mounts)
                     and {v["Destination"]: (v["Source"], not v["RW"]) for v in mounts} == self.mounts(host.source))
        socket = (self.DIRECTORY / "auth.sock").lstat()
        self.require(stat.S_ISSOCK(socket.st_mode) and socket.st_uid == 10002 and socket.st_gid == self.gid
                     and stat.S_IMODE(socket.st_mode) == 0o660)


class NativeOnly:
    """Check an already provisioned strict installation. Never set a flag or grant."""
    DELIVERY_FLAGS = ("PORTAL_RUST_PUSH_DELIVERY", "PORTAL_RUST_NOTICE_DELIVERY", "PORTAL_RUST_WEBHOOK_DELIVERY")
    WEBSITE = "PORTAL_RUST_WEBSITE_INGRESS"
    PORTAL = "PORTAL_RUST_PORTAL_INGRESS"
    INTEGRATION = "PORTAL_RUST_INTEGRATION_INGRESS"
    LTI = "PORTAL_RUST_LTI_INGRESS"
    LTI_FULL = "PORTAL_RUST_LTI_FULL_INGRESS"
    LOGIN = "PORTAL_RUST_LOGIN_INGRESS"
    INVITE = "PORTAL_RUST_INVITE_INGRESS"
    DOCUMENTS = "PORTAL_RUST_DOCUMENTS_INGRESS"
    UPLOADS = "PORTAL_RUST_UPLOADS_INGRESS"
    BRANDING = "PORTAL_RUST_BRANDING_INGRESS"
    ACCOUNT_INVITES = "PORTAL_RUST_ACCOUNT_INVITES_INGRESS"
    ACCOUNT_CREATE = "PORTAL_RUST_ACCOUNT_CREATE_INGRESS"
    DELETIONS = "PORTAL_RUST_DELETIONS_INGRESS"
    MAIL_ADMIN = "PORTAL_RUST_MAIL_ADMIN_INGRESS"
    NO_EDGE = "PORTAL_RUST_NO_EDGE"
    INGRESS = (NO_EDGE, WEBSITE, PORTAL, LOGIN, INVITE, ACCOUNT_INVITES, ACCOUNT_CREATE, DELETIONS, INTEGRATION, LTI, LTI_FULL, DOCUMENTS, UPLOADS, BRANDING, MAIL_ADMIN)
    HTTP = "LUMINOVIA_INTEGRATION_HTTP"
    LTI_HTTP = "LUMINOVIA_LTI_HTTP"
    LTI_SERVICE_URL = "LUMINOVIA_LTI_SERVICE_URL"
    LTI_FULL_HTTP = "LUMINOVIA_LTI_FULL_HTTP"
    LTI_ISSUER = "LUMINOVIA_LTI_ISSUER"
    LTI_SIGNING_KEY_FILE = "LUMINOVIA_LTI_SIGNING_KEY_FILE"
    DOCUMENTS_HTTP = "LUMINOVIA_DOCUMENTS_HTTP"
    DOCUMENTS_ORIGIN = "LUMINOVIA_DOCUMENTS_ORIGIN"
    DOCUMENTS_SERVICE_KEY_FILE = "LUMINOVIA_DOCUMENTS_SERVICE_KEY_FILE"
    STORAGE = "PORTAL_RUST_STORAGE_ONLY"
    WEB = ("NATIVE_ONLY", "FINANCE", "PRICING", "CHAT", "XAPI", "MAIL", "DELETION", "PLANS", "CALENDAR")
    REMOTE = ("LUMINOVIA_CALENDAR_SERVICE_ROLE_KEY", "LUMINOVIA_CALENDAR_SUPABASE_URL",
              "SUPABASE_SERVICE_ROLE_KEY", "SERVICE_ROLE_KEY")
    ETC = Path("/etc/luminovia")

    @staticmethod
    def require(ok):
        if not ok:
            raise UpdateError("native_only_configuration_mismatch")

    REMOVAL_UNIT = "luminovia-worker@removal.service"
    REMOVAL_DROPIN = REMOVAL_UNIT + ".d/isolation.conf"

    @classmethod
    def removal_enabled(cls, env):
        flag = env.get("PORTAL_RUST_REMOVAL_WORKER", "0")
        cls.require(flag in ("0", "1") and os.environ.get("PORTAL_RUST_REMOVAL_WORKER", flag) == flag)
        if flag == "0":
            # Never change an active issuer to legacy as part of package activation.
            cls.require(not os.path.lexists("/run/luminovia-edge/removal/removal.sock"))
            return False
        # The managed socket guard excludes BYPASSRLS. No exception for this
        # separately approved executor. The operator owns the private socket.
        cls.require(env.get("PORTAL_RUST_RUNTIME") == "1" and not NativeRelease.database_socket(env))
        return True

    def removal_service(self, env, values, db, reader, login, public, key, ident):
        pin = env.get("PORTAL_RUST_REMOVAL_FENCE_SHA256", "")
        storage = env.get("PORTAL_RUST_REMOVAL_STORAGE_ORIGIN", "")
        self.require(login and not login.startswith("supabase_") and login not in ("luminovia_removal_storage", "luminovia_removal_auth")
                     and HASH.fullmatch(pin) and pin != "0" * 64
                     and re.fullmatch(r"https://[a-z0-9][a-z0-9.-]*[a-z0-9]", storage)
                     and storage != env["PORTAL_APP_ORIGIN"])
        credentials = "/run/credentials/" + self.REMOVAL_UNIT + "/"
        roles = {"INVOICE": reader, "DELETION": env.get("PORTAL_RUST_DELETION_LOGIN"), "REMOVAL": login}
        expected = {
            **db, "LUMINOVIA_INSTALLATION_ID": ident, "LUMINOVIA_REMOVAL_ENABLED": "1",
            "LUMINOVIA_FINANCE_SUPABASE_URL": public, "LUMINOVIA_FINANCE_PUBLISHABLE_KEY": key,
            "LUMINOVIA_REMOVAL_FENCE_SHA256": pin, "LUMINOVIA_REMOVAL_STORAGE_ORIGIN": storage,
        }
        defaults = {
            "LUMINOVIA_WORKER": "removal", "LUMINOVIA_WORKER_KEY_FILE": credentials + "ipc.key",
            "LUMINOVIA_REMOVAL_STORAGE_TOKEN_FILE": credentials + "storage.jwt",
            "LUMINOVIA_INVOICE_DB_PASSWORD_FILE": credentials + "reader.password",
            "LUMINOVIA_DELETION_DB_PASSWORD_FILE": credentials + "review.password",
            "LUMINOVIA_REMOVAL_DB_PASSWORD_FILE": credentials + "executor.password",
        }
        if RemovalAccounts.enabled(env):
            self.accounts = RemovalAccounts(env, ident)
            expected["LUMINOVIA_REMOVAL_ACCOUNT_ENABLED"] = "1"
            defaults["LUMINOVIA_REMOVAL_AUTH_KEY_FILE"] = credentials + "auth.key"
            self.expected["functions"][RemovalAccounts.FLAG] = "1"
        self.require(set(values) == set(expected) | {"LUMINOVIA_" + role + "_DB_LOGIN" for role in roles})
        self.service(self.REMOVAL_UNIT, values, expected, roles, defaults)
        self.expected["functions"]["PORTAL_RUST_REMOVAL_WORKER"] = "1"

    def removal_host(self, manifest):
        # The release delivers a template, never the active unit or approval.
        filename = "deploy/hostinger/finance/" + self.REMOVAL_DROPIN
        expected = next((f["sha256"] for f in manifest["files"] if f["path"] == filename), None)
        dropin = Path("/etc/systemd/system") / self.REMOVAL_DROPIN
        root = self.ETC / "removal"
        try:
            workers = self.ETC / "workers"
            keys = self.ETC / "edge-keys"
            for directory in {root, workers, keys, *root.parents, *dropin.parents}:
                info = directory.lstat()
                self.require(stat.S_ISDIR(info.st_mode) and info.st_uid == 0 and not info.st_mode & 0o022)
            self.require(stat.S_IMODE(root.lstat().st_mode) == 0o700)
            for name in ("reader.password", "review.password", "executor.password", "storage.jwt"):
                info = (root / name).lstat()
                self.require(stat.S_ISREG(info.st_mode) and info.st_uid == 0 and info.st_nlink == 1
                             and stat.S_IMODE(info.st_mode) in (0o400, 0o600)
                             and 0 < info.st_size <= (16386 if name == "storage.jwt" else 4098))
            for path in (workers / "removal.key", keys / "removal.key"):
                info = path.lstat()
                self.require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1
                             and not info.st_mode & 0o027 and info.st_size in (64, 65))
            info = dropin.lstat()
            self.require(expected and stat.S_ISREG(info.st_mode) and info.st_uid == 0
                         and not info.st_mode & 0o022 and digest(dropin) == expected)
            self.files[dropin] = expected
        except OSError as error:
            raise UpdateError("native_removal_provisioning_required") from error
        if self.accounts:
            self.accounts.provisioned(manifest, self.files)
        for service in self.services:
            if service.startswith("luminovia-worker@"):
                families = self.host.command(["systemctl", "show", "--property=RestrictAddressFamilies",
                                              "--value", service], timeout=10).decode().split()
                allowed = {"AF_UNIX", "AF_INET", "AF_INET6"} if service == self.REMOVAL_UNIT else {"AF_UNIX"}
                if self.login and service == "luminovia-worker@entry.service":
                    allowed = {"AF_UNIX", "AF_INET"}
                if self.lti_full and service == "luminovia-worker@launch.service":
                    allowed = {"AF_UNIX", "AF_INET"}
                if ((self.documents and service == "luminovia-worker@files.service")
                        or (self.branding and service == "luminovia-worker@platform.service")):
                    allowed = {"AF_UNIX", "AF_INET"}
                self.require(set(families) == allowed)
                if ((self.documents and service == "luminovia-worker@files.service")
                        or (self.branding and service == "luminovia-worker@platform.service")):
                    denied = self.host.command(["systemctl", "show", "--property=IPAddressDeny", "--value", service], timeout=10).decode().split()
                    allowed = self.host.command(["systemctl", "show", "--property=IPAddressAllow", "--value", service], timeout=10).decode().split()
                    self.require((denied == ["any"] or set(denied) == {"0.0.0.0/0", "::/0"})
                                 and allowed in (["127.0.0.1/32"], ["127.0.0.1"]))

    @classmethod
    def load(cls, host, env):
        path = host.private / "web.env"
        # Leave older Compose-only syntax alone when the switch is absent.
        web = {}
        if path.is_file() and re.search(r"(?m)^\s*(?:export\s+)?PORTAL_RUST_(?:NATIVE_ONLY|STORAGE_ONLY|NO_EDGE|WEBSITE_INGRESS|PORTAL_INGRESS|LOGIN_INGRESS|INVITE_INGRESS|ACCOUNT_INVITES_INGRESS|ACCOUNT_CREATE_INGRESS|DELETIONS_INGRESS|MAIL_ADMIN_INGRESS|INTEGRATION_INGRESS|LTI_INGRESS|LTI_FULL_INGRESS|DOCUMENTS_INGRESS|UPLOADS_INGRESS|BRANDING_INGRESS)\b", path.read_text(encoding="utf-8")):
            web = read_environment(path, unique=("PORTAL_RUST_NATIVE_ONLY", cls.STORAGE, *cls.INGRESS))
        switch = web.get("PORTAL_RUST_NATIVE_ONLY", "0")
        cls.require(switch in ("0", "1") and os.environ.get("PORTAL_RUST_NATIVE_ONLY", switch) == switch
                    and env.get("PORTAL_RUST_NATIVE_ONLY", switch) == switch)
        accounts = RemovalAccounts.enabled(env)
        removal = cls.removal_enabled(env)
        storage = env.get(cls.STORAGE, "0")
        cls.require(storage in ("0", "1") and web.get(cls.STORAGE, "0") == storage
                    and os.environ.get(cls.STORAGE, storage) == storage)
        for key in cls.DELIVERY_FLAGS:
            value = env.get(key, "0")
            cls.require(value in ("0", "1") and os.environ.get(key, value) == value
                        and (value == "0" or storage == "1"))
        for flag in cls.INGRESS:
            value = env.get(flag, "0")
            cls.require(value in ("0", "1") and web.get(flag, "0") == value
                        and os.environ.get(flag, value) == value
                        and (value == "0" or storage == "1"))
        if env.get(cls.MAIL_ADMIN) == "1":
            cls.require(env.get("PORTAL_RUST_MAIL_WORKER") == "1")
        if env.get(cls.ACCOUNT_INVITES) == "1":
            cls.require(env.get(cls.INVITE) == "1" and storage == "1")
        if env.get(cls.ACCOUNT_CREATE) == "1":
            cls.require(env.get(cls.ACCOUNT_INVITES) == "1" and env.get(cls.INVITE) == "1"
                        and env.get("PORTAL_RUST_ENTRY_WORKER") == "1" and storage == "1")
        if env.get(cls.DELETIONS) == "1":
            cls.require(storage == "1" and env.get("PORTAL_RUST_REMOVAL_WORKER") == "1"
                        and env.get(RemovalAccounts.FLAG) == "1")
        if env.get(cls.WEBSITE) == "1":
            cls.require(storage == "1")
            for settings in (env, web, os.environ):
                cls.require(settings.get("PORTAL_WEBSITE_ENQUIRIES_ENABLED", "false") == "false"
                            and not settings.get("PORTAL_WEBSITE_INTEGRATION_TOKEN"))
        if storage == "1":
            cls.require(switch == "1" and removal and accounts
                        and env.get("PORTAL_RUST_RESERVED_PROFILES") == "1"
                        and env.get("PORTAL_RUST_MAIL_WORKER") == "1"
                        and env.get("PORTAL_RUST_WEBHOOK_WORKER") == "1"
                        and all(env.get("PORTAL_RUST_" + name.upper()) == "1" for name in NativeRelease.SCHEDULES))
        audit = env.get("PORTAL_RUST_AUTH_EVENTS", "0")
        cls.require(audit in ("0", "1") and os.environ.get("PORTAL_RUST_AUTH_EVENTS", audit) == audit)
        cls.require(audit == "0" or switch == "1")
        profiles = env.get("PORTAL_RUST_RESERVED_PROFILES", "0")
        cls.require(profiles in ("0", "1")
                    and os.environ.get("PORTAL_RUST_RESERVED_PROFILES", profiles) == profiles)
        cls.require(not (removal or profiles == "1") or switch == "1")
        if switch == "0":
            return None
        return cls(host, env)

    def settings(self, path):
        try:
            info = path.lstat()
            self.require(stat.S_ISREG(info.st_mode) and info.st_uid == 0 and not info.st_mode & 0o022
                         and info.st_size <= 1024 * 1024)
            before = digest(path)
            values = read_environment(path, unique=("",))
            self.require(before == digest(path))
            self.files[path] = before
            return values
        except (OSError, UnicodeError) as error:
            raise UpdateError("native_only_settings_unavailable") from error

    def unchanged(self):
        try:
            for path, expected in self.files.items():
                self.require(not path.is_symlink() and digest(path) == expected)
        except OSError as error:
            raise UpdateError("native_only_settings_unavailable") from error

    @staticmethod
    def absolute(value):
        return (value.startswith("/") and not value.startswith("//") and value != "/"
                and ".." not in PurePosixPath(value).parts and str(PurePosixPath(value)) == value
                and not any(c in value for c in "$%\\"))

    def __init__(self, host, env):
        self.host = host
        self.files = {}
        self.services = {}
        self.accounts = None
        web = self.settings(host.private / "web.env")
        self.require(self.settings(host.private / "selfhost.env") == env)
        routes = {"PORTAL_RUST_" + flag: "1" for flag in self.WEB}
        self.storage_only = env.get(self.STORAGE, "0") == "1"
        self.no_edge = env.get(self.NO_EDGE, "0") == "1"
        if self.no_edge:
            routes[self.NO_EDGE] = "1"
        self.portal = env.get(self.PORTAL, "0") == "1"
        if self.portal:
            routes[self.PORTAL] = "1"
        self.integration = env.get(self.INTEGRATION, "0") == "1"
        if self.integration:
            routes[self.INTEGRATION] = "1"
            self.approval(self.ETC / "integration/ingress.approved")
        self.lti = env.get(self.LTI, "0") == "1"
        if self.lti:
            routes[self.LTI] = "1"
            self.approval(self.ETC / "lti/ingress.approved")
        self.lti_full = env.get(self.LTI_FULL, "0") == "1"
        self.require(not self.lti_full or (self.lti and self.storage_only))
        if self.lti_full:
            routes[self.LTI_FULL] = "1"
            self.approval(self.ETC / "lti/full.approved")
        self.login = env.get(self.LOGIN, "0") == "1"
        if self.login:
            routes[self.LOGIN] = "1"
            self.approval(self.ETC / "human-login/ingress.approved")
        self.invite = env.get(self.INVITE, "0") == "1"
        if self.invite:
            routes[self.INVITE] = "1"
            self.approval(self.ETC / "invite-http/ingress.approved")
        self.account_invites = env.get(self.ACCOUNT_INVITES, "0") == "1"
        if self.account_invites:
            self.require(self.invite and self.storage_only)
            routes[self.ACCOUNT_INVITES] = "1"
            self.approval(self.ETC / "invite-http/accounts.approved")
        self.account_create = env.get(self.ACCOUNT_CREATE, "0") == "1"
        if self.account_create:
            self.require(self.account_invites and self.invite and self.storage_only
                         and env.get("PORTAL_RUST_ENTRY_WORKER") == "1")
            routes[self.ACCOUNT_CREATE] = "1"
            self.approval(self.ETC / "invite-http/creation.approved")
        self.deletions = env.get(self.DELETIONS, "0") == "1"
        if self.deletions:
            self.require(self.storage_only and env.get("PORTAL_RUST_REMOVAL_WORKER") == "1"
                         and RemovalAccounts.enabled(env))
            routes[self.DELETIONS] = "1"
            self.approval(self.ETC / "deletions-http/ingress.approved")
        self.documents = env.get(self.DOCUMENTS, "0") == "1"
        if self.documents:
            self.require(self.storage_only)
            routes[self.DOCUMENTS] = "1"
            self.approval(self.ETC / "documents/ingress.approved")
        self.branding = env.get(self.BRANDING, "0") == "1"
        if self.branding:
            self.require(self.storage_only and self.documents and env.get(self.UPLOADS) == "1"
                         and env.get("PORTAL_RUST_PLATFORM_WORKER") == "1")
            routes[self.BRANDING] = "1"
            self.approval(self.ETC / "documents/branding.approved")
        self.uploads = env.get(self.UPLOADS, "0") == "1"
        if self.uploads:
            self.require(self.storage_only and self.documents and env.get("PORTAL_RUST_FILES_WORKER") == "1")
            routes[self.UPLOADS] = "1"
            self.approval(self.ETC / "documents/uploads.approved")
        self.mail_admin = env.get(self.MAIL_ADMIN, "0") == "1"
        if self.mail_admin:
            routes[self.MAIL_ADMIN] = "1"
            credential = self.ETC / "mail-relay/control.token"
            info = credential.lstat()
            self.require(stat.S_ISREG(info.st_mode) and info.st_uid == 0 and not info.st_mode & 0o077
                         and info.st_nlink == 1 and 20 <= info.st_size <= 8193)
            self.files[credential] = digest(credential)
            token = env.get("PORTAL_MAIL_RELAY_CONTROL_TOKEN", "")
            self.require(re.fullmatch(r"[a-zA-Z0-9._~-]{20,8192}", token)
                         and credential.read_bytes() in (token.encode(), token.encode() + b"\n"))
        self.website = env.get(self.WEBSITE, "0") == "1"
        if self.website:
            routes[self.WEBSITE] = "1"
            self.website_settings()
        edge = {"PORTAL_RUST_" + name.upper() + "_WORKER": "1" for name in NativeRelease.EDGE}
        if self.integration:
            edge[self.INTEGRATION] = "1"
        if self.lti:
            edge[self.LTI] = "1"
        if self.lti_full:
            edge[self.LTI_FULL] = "1"
        if self.login:
            edge[self.LOGIN] = "1"
        if self.invite:
            edge[self.INVITE] = "1"
        if self.account_invites:
            edge[self.ACCOUNT_INVITES] = "1"
        if self.account_create:
            edge[self.ACCOUNT_CREATE] = "1"
        if self.deletions:
            edge[self.DELETIONS] = "1"
        if self.documents:
            edge[self.DOCUMENTS] = "1"
        if self.branding:
            edge[self.BRANDING] = "1"
        if self.uploads:
            edge[self.UPLOADS] = "1"
        if self.mail_admin:
            edge[self.MAIL_ADMIN] = "1"
        if self.portal:
            edge[self.PORTAL] = "1"
        edge.update(PORTAL_RUST_EDGE_USERS="1", PORTAL_RUST_FINANCE="1")
        if self.storage_only:
            routes[self.STORAGE] = edge[self.STORAGE] = "1"
        self.require(env.get("PORTAL_RUST_RUNTIME") == "1"
                     and all(web.get(k) == v and env.get(k, v) == v for k, v in routes.items())
                     and all(env.get(k) == v for k, v in edge.items())
                     and all(not k.startswith("PORTAL_RUST_") or k in routes or k in (self.STORAGE, *self.INGRESS) for k in web)
                     and not any(k in env or k in web for k in self.REMOTE[:2]))
        domain = web.get("PORTAL_DOMAIN", "")
        origin = "https://" + domain
        public = env.get("SUPABASE_PUBLIC_URL", "")
        key = env.get("SUPABASE_PUBLISHABLE_KEY", "")
        self.require(re.fullmatch(r"[a-z0-9][a-z0-9.-]*[a-z0-9]", domain)
                     and env.get("PORTAL_APP_ORIGIN") == origin and public == origin + "/backend"
                     and re.fullmatch(r"sb_publishable_[a-zA-Z0-9_-]+", key))
        self.expected = {
            "web": {**routes, "PORTAL_DOMAIN": domain},
            "functions": {**edge, "PORTAL_RUST_SOCKET_LAYOUT": "nested", "PORTAL_APP_ORIGIN": origin,
                          "SUPABASE_PUBLIC_URL": public, "LUMINOVIA_FINANCE_PUBLISHABLE_KEY": key},
        }
        if self.lti:
            lti_url = origin + "/backend/functions/v1/learning-lti"
            issuer = env.get("LTI_PLATFORM_ISSUER", "")
            signing_key = env.get("LTI_PLATFORM_RSA_PRIVATE_JWK", "")
            self.require(env.get("LTI_PLATFORM_SERVICE_URL") == lti_url
                         and issuer and (not signing_key if self.lti_full else bool(signing_key))
                         and "LTI_PLATFORM_ISSUER" not in web
                         and "LTI_PLATFORM_RSA_PRIVATE_JWK" not in web)
            self.expected["functions"].update(
                LTI_PLATFORM_SERVICE_URL=lti_url,
                LTI_PLATFORM_ISSUER=issuer,
            )
            if self.lti_full:
                signing_directory = self.ETC / "lti"
                key_path = signing_directory / "signing.key"
                directory_info = signing_directory.lstat()
                key_info = key_path.lstat()
                self.require(stat.S_ISDIR(directory_info.st_mode) and directory_info.st_uid == 0
                             and not directory_info.st_mode & 0o077
                             and stat.S_ISREG(key_info.st_mode) and key_info.st_uid == 0
                             and key_info.st_nlink == 1 and not key_info.st_mode & 0o077
                             and 1 <= key_info.st_size <= 16384)
                self.files[key_path] = digest(key_path)
        if self.website:
            self.expected["functions"][self.WEBSITE] = "1"
            self.expected["functions"]["PORTAL_WEBSITE_ENQUIRIES_ENABLED"] = "false"
        if self.invite:
            invites = env.get("PORTAL_INVITES_ENABLED", "false")
            self.require(invites in ("true", "false"))
            self.invite_settings(origin, invites, env.get("SERVICE_ROLE_KEY", ""))
            self.expected["functions"]["PORTAL_INVITES_ENABLED"] = invites
        if self.deletions:
            self.deletions_settings(origin)
        if self.storage_only:
            self.expected["db"] = {self.STORAGE: "1"}
        if env.get("PORTAL_RUST_RESERVED_PROFILES") == "1":
            self.expected["auth"] = {
                "GOTRUE_DISABLE_SIGNUP": "true",
                "GOTRUE_EXTERNAL_EMAIL_ENABLED": "true",
                "GOTRUE_EXTERNAL_PHONE_ENABLED": "false",
                "GOTRUE_EXTERNAL_ANONYMOUS_USERS_ENABLED": "false",
                "GOTRUE_MAILER_AUTOCONFIRM": "false",
            }
        if env.get("PORTAL_RUST_MAIL_WORKER") == "1":
            self.expected["mail-relay"] = {
                "PORTAL_RUST_MAIL_WORKER": "1", "LUMINOVIA_MAIL_WORKER_KEY_FILE": "/run/luminovia-mail-key/ipc.key",
                "PORTAL_MAIL_RELAY_API_URL": "", "PORTAL_MAIL_RELAY_SERVICE_KEY": "",
            }
            if self.storage_only:
                self.expected["mail-relay"][self.STORAGE] = "1"
            if self.mail_admin:
                self.expected["mail-relay"][self.MAIL_ADMIN] = "1"
            self.mail_gid = env.get("PORTAL_RUST_MAIL_GID", "")
            self.require(re.fullmatch(r"[1-9][0-9]*", self.mail_gid))
        # Compose gives ambient variables precedence over --env-file.
        for values in (env, web):
            for name in values:
                if name.startswith("PORTAL_RUST_") or name in (
                    "PORTAL_DOMAIN", "PORTAL_APP_ORIGIN", "SUPABASE_PUBLIC_URL", "SUPABASE_PUBLISHABLE_KEY"
                ):
                    self.require(os.environ.get(name, values[name]) == values[name])

        if env.get("PORTAL_RUST_PUSH_DELIVERY") == "1":
            self.delivery_settings("push", "delivery.approved", "delivery.env", "mail", {
                "PORTAL_PUSH_ENABLED": "true",
            }, {"PORTAL_PUSH_VAPID_PUBLIC_KEY", "PORTAL_PUSH_VAPID_SUBJECT"})
        if env.get("PORTAL_RUST_NOTICE_DELIVERY") == "1":
            self.delivery_settings("notices", "mail.approved", "notices.env", "mail", {
                "PORTAL_NOTIFICATION_MAIL_ENABLED": "true",
                "PORTAL_NOTIFICATION_EDITION": "internal",
                "PORTAL_NOTIFICATION_APP_ORIGIN": origin,
            }, {"PORTAL_NOTIFICATION_SMTP_USERNAME", "PORTAL_NOTIFICATION_BATCH",
                "PORTAL_NOTIFICATION_TIMEOUT_SECONDS"})
        if env.get("PORTAL_RUST_WEBHOOK_DELIVERY") == "1":
            self.delivery_settings("webhook", "delivery.approved", "delivery.env", "webhook", {
                "PORTAL_RUST_WEBHOOK_WORKER": "1",
            }, {"PORTAL_WEBHOOK_DESTINATIONS", "PORTAL_WEBHOOK_POLL_SECONDS"})

        api = self.settings(self.ETC / "finance.env")
        mail_config = {}
        if self.mail_admin:
            invites = env.get("PORTAL_INVITES_ENABLED", "false")
            self.require(invites in ("true", "false"))
            mail_config["LUMINOVIA_MAIL_ADMIN_INVITES"] = invites
            self.expected["functions"]["PORTAL_INVITES_ENABLED"] = invites
        self.require(all(not k.startswith("LUMINOVIA_MAIL_ADMIN_") or k in mail_config for k in api))
        portal_config = {}
        if self.portal:
            platform = self.settings(self.ETC / "workers/platform.env")
            portal_config = {"LUMINOVIA_PORTAL_ORIGIN": origin,
                             "LUMINOVIA_PORTAL_INSTALLATION_ID": platform.get("LUMINOVIA_INSTALLATION_ID", "")}
            self.require(re.fullmatch(r"[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}",
                                      portal_config["LUMINOVIA_PORTAL_INSTALLATION_ID"]))
        self.require(all(not k.startswith("LUMINOVIA_PORTAL_") or k in portal_config for k in api))
        socket = api.get("LUMINOVIA_INVOICE_DB_SOCKET", "")
        self.require(self.absolute(socket) and env.get("POSTGRES_DB", "postgres") == "postgres"
                     and env.get("POSTGRES_PORT", "5432") == "5432")
        if NativeRelease.database_socket(env):
            self.require(socket == "/run/luminovia-postgres/socket")
        db = {"LUMINOVIA_INVOICE_DB_SOCKET": socket, "LUMINOVIA_INVOICE_DB_DATABASE": "postgres"}
        reader = env.get("PORTAL_RUST_READER_LOGIN")
        command = env.get("PORTAL_RUST_COMMAND_LOGIN")
        self.require(command and env.get("PORTAL_RUST_MAIL_WRITER_LOGIN") == command)
        roles = {"INVOICE": reader, "COMMAND": command}
        for family in ("CHAT", "XAPI", "CALENDAR", "DELETION"):
            roles[family] = env.get("PORTAL_RUST_" + family + "_LOGIN")
        self.service(NativeRelease.API, api, {
            **portal_config, **mail_config,
            **db, "LUMINOVIA_CALENDAR_DB_SOCKET": socket, "LUMINOVIA_CALENDAR_DB_DATABASE": "postgres",
            "LUMINOVIA_FINANCE_SUPABASE_URL": public, "LUMINOVIA_FINANCE_PUBLISHABLE_KEY": key,
            "LUMINOVIA_DASHBOARD_SQLX": "1",
        }, roles, {"LUMINOVIA_API_BIND": "127.0.0.1:18765"})
        installation = None
        for family in (*NativeRelease.EDGE, "mail", "webhook", "removal"):
            login = env.get("PORTAL_RUST_" + family.upper() + "_LOGIN")
            if env.get("PORTAL_RUST_" + family.upper() + "_WORKER") != "1":
                self.require(not login)
                continue
            values = self.settings(self.ETC / "workers" / (family + ".env"))
            ident = values.get("LUMINOVIA_INSTALLATION_ID", "")
            self.require(re.fullmatch(r"[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}", ident)
                         and installation in (None, ident))
            installation = ident
            if family == "removal":
                self.removal_service(env, values, db, reader, login, public, key, ident)
                continue
            if family == "platform":
                self.require(not login)
                roles = {"INVOICE": reader, "COMMAND": command}
            else:
                roles = {"WORKER": login}
                if family == "mail":
                    roles["INVOICE"] = reader
            unit = "luminovia-worker@" + family + ".service"
            expected = {**db, "LUMINOVIA_INSTALLATION_ID": ident}
            if family == "integration":
                self.require(values.get(self.HTTP, "0") == ("1" if self.integration else "0"))
                if self.HTTP in values:
                    expected[self.HTTP] = values[self.HTTP]
            else:
                self.require(self.HTTP not in values)
            if family == "launch" and self.lti:
                lti_url = origin + "/backend/functions/v1/learning-lti"
                self.require(values.get(self.LTI_HTTP) == "1"
                             and values.get(self.LTI_SERVICE_URL) == lti_url)
                expected.update({self.LTI_HTTP: "1", self.LTI_SERVICE_URL: lti_url})
                if self.lti_full:
                    issuer = env.get("LTI_PLATFORM_ISSUER", "")
                    self.require(values.get(self.LTI_FULL_HTTP) == "1"
                                 and values.get(self.LTI_ISSUER) == issuer)
                    expected.update({self.LTI_FULL_HTTP: "1", self.LTI_ISSUER: issuer})
                else:
                    self.require(self.LTI_FULL_HTTP not in values and self.LTI_ISSUER not in values)
            else:
                self.require(self.LTI_HTTP not in values and self.LTI_SERVICE_URL not in values)
                self.require(self.LTI_FULL_HTTP not in values and self.LTI_ISSUER not in values)
            if family == "files" and self.documents:
                document_url = origin
                self.require(values.get(self.DOCUMENTS_HTTP) == "1"
                             and values.get(self.DOCUMENTS_ORIGIN) == document_url)
                expected.update({self.DOCUMENTS_HTTP: "1", self.DOCUMENTS_ORIGIN: document_url})
                if self.uploads:
                    self.require(values.get("LUMINOVIA_UPLOAD_CLAMAV_ADDR") == "127.0.0.1:3310")
                    expected["LUMINOVIA_UPLOAD_CLAMAV_ADDR"] = "127.0.0.1:3310"
            else:
                self.require(self.DOCUMENTS_HTTP not in values and self.DOCUMENTS_ORIGIN not in values
                             and self.DOCUMENTS_SERVICE_KEY_FILE not in values)
            self.require("LTI_PLATFORM_ISSUER" not in values
                         and "LTI_PLATFORM_RSA_PRIVATE_JWK" not in values)
            if family == "platform" and self.branding:
                self.require(values.get("LUMINOVIA_BRANDING_HTTP") == "1" and values.get("LUMINOVIA_BRANDING_ORIGIN") == origin)
                expected.update(LUMINOVIA_BRANDING_HTTP="1", LUMINOVIA_BRANDING_ORIGIN=origin)
            elif family == "platform":
                self.require("LUMINOVIA_BRANDING_HTTP" not in values and "LUMINOVIA_BRANDING_ORIGIN" not in values)
            if family == "entry" and self.login:
                expected.update(LUMINOVIA_LOGIN_HTTP="1", LUMINOVIA_LOGIN_ORIGIN=origin,
                                LUMINOVIA_LOGIN_PUBLISHABLE_KEY=key)
            self.require(all(not k.startswith("LUMINOVIA_LOGIN_") or k in expected for k in values))
            defaults = {"LUMINOVIA_WORKER": family,
                        "LUMINOVIA_WORKER_KEY_FILE": "/run/credentials/" + unit + "/ipc.key"}
            if family == "launch" and self.lti_full:
                defaults[self.LTI_SIGNING_KEY_FILE] = "/run/credentials/" + unit + "/lti-signing.key"
            if family == "files" and self.documents:
                key_path = self.ETC / "documents/storage.key"
                key_directory = key_path.parent.lstat()
                info = key_path.lstat()
                service_key = env.get("SERVICE_ROLE_KEY", "")
                self.require(stat.S_ISDIR(key_directory.st_mode) and key_directory.st_uid == 0
                             and stat.S_IMODE(key_directory.st_mode) == 0o700
                             and stat.S_ISREG(info.st_mode) and info.st_uid == 0 and info.st_nlink == 1
                             and stat.S_IMODE(info.st_mode) in (0o400, 0o600)
                             and 1 <= info.st_size <= 8193 and service_key
                             and key_path.read_bytes() in (service_key.encode(), service_key.encode() + b"\n"))
                self.files[key_path] = digest(key_path)
                defaults[self.DOCUMENTS_SERVICE_KEY_FILE] = "/run/credentials/" + unit + "/storage.key"
            self.service(unit, values, expected, roles, defaults)

        self.installation = installation
        if self.storage_only:
            for family, filename, mode in (
                ("maintenance", "retention.env", "retention-v1"),
                ("publication", "scheduled.env", "scheduled-v1"),
                ("alerts", "scheduled.env", "starts-v1"),
            ):
                directory = self.ETC / family
                self.require(self.settings(directory / filename) == {
                    **db, "LUMINOVIA_INSTALLATION_ID": installation,
                    "LUMINOVIA_" + family.upper(): mode,
                })
                marker = directory / (mode + ".approved")
                meta = marker.lstat()
                self.require(stat.S_ISREG(meta.st_mode) and meta.st_uid == 0 and not meta.st_mode & 0o022)
                self.files[marker] = digest(marker)
                password = (directory / "database.password").lstat()
                self.require(stat.S_ISREG(password.st_mode) and password.st_uid == 0
                             and not password.st_mode & 0o077 and 0 < password.st_size <= 4096)
        if env.get("PORTAL_RUST_AUTH_EVENTS") == "1":
            directory = self.ETC / "auth-events"
            self.require(installation and self.settings(directory / "scheduled.env") == {
                **db, "LUMINOVIA_INSTALLATION_ID": installation,
                "LUMINOVIA_AUTH_EVENTS": "auth-audit-v1",
            })
            self.require(self.settings(directory / "auth-audit-v1.approved") == {
                "LUMINOVIA_INSTALLATION_ID": installation,
            })
            password = (directory / "database.password").lstat()
            self.require(stat.S_ISREG(password.st_mode) and password.st_uid == 0
                         and not password.st_mode & 0o077 and 0 < password.st_size <= 4096)

        # The account bridge is known only after validating the removal worker.
        self.require(not self.no_edge or self.all_edge_handlers_native)

    def delivery_settings(self, name, marker, filename, worker, required, optional):
        directory = self.ETC / name
        self.approval(directory / marker)
        path = directory / filename
        values = self.settings(path)
        uid_key = "LUMINOVIA_" + worker.upper() + "_WORKER_UID"
        required[uid_key] = str(pwd.getpwnam("luminovia-" + worker).pw_uid)
        self.require(not path.lstat().st_mode & 0o077 and required[uid_key] != "0"
                     and all(values.get(k) == v for k, v in required.items())
                     and not set(values).difference(required, optional))
        if worker == "webhook":
            self.require(values.get("PORTAL_WEBHOOK_DESTINATIONS"))
            self.services["luminovia-webhook.service"] = {
                **values, "LUMINOVIA_WEBHOOK_WORKER_KEY_FILE": str(directory / "worker.key"),
            }
        elif name == "push":
            self.require(re.fullmatch(r"[a-zA-Z0-9_-]{87}", values.get("PORTAL_PUSH_VAPID_PUBLIC_KEY", "")))
        else:
            self.require(values.get("PORTAL_NOTIFICATION_SMTP_USERNAME"))

    def approval(self, gate):
        info = gate.lstat()
        self.require(stat.S_ISREG(info.st_mode) and info.st_uid == 0
                     and not info.st_mode & 0o022 and info.st_size <= 4096)
        self.files[gate] = digest(gate)

    def website_settings(self):
        directory = self.ETC / "website-enquiry"
        self.approval(directory / "ingress.approved")
        path = directory / "ingress.env"
        values = self.settings(path)
        prefix = "LUMINOVIA_WEBSITE_ENQUIRY_"
        self.require(not path.lstat().st_mode & 0o077
                     and set(values) == {prefix + k for k in ("ENABLED", "ORIGIN", "PRIVACY_VERSION", "WORKER_UID")}
                     and values[prefix + "ENABLED"] == "1"
                     and re.fullmatch(r"[1-9][0-9]*", values[prefix + "WORKER_UID"])
                     and all(values.values()))
        self.services["luminovia-website-enquiry.service"] = {
            **values, prefix + "TOKEN_FILE": str(directory / "website-token"),
            prefix + "IPC_KEY_FILE": str(directory / "entry-ipc.key"),
        }

    def invite_settings(self, origin, invites, role_key):
        directory = self.ETC / "invite-http"
        environment = self.settings(self.ETC / "workers/invite-http.env")
        expected_environment = {"LUMINOVIA_INVITE_ORIGIN", "PORTAL_INVITES_ENABLED"}
        if self.account_invites:
            expected_environment.update({"LUMINOVIA_INVITE_ACCOUNTS_HTTP", "LUMINOVIA_INVITE_PUBLISHABLE_KEY"})
        if self.account_create:
            expected_environment.add("LUMINOVIA_INVITE_CREATE_HTTP")
        self.require(not (self.ETC / "workers/invite-http.env").lstat().st_mode & 0o077
                     and set(environment) == expected_environment
                     and environment["LUMINOVIA_INVITE_ORIGIN"] == origin
                     and environment["PORTAL_INVITES_ENABLED"] == invites)
        if self.account_invites:
            self.require(environment["LUMINOVIA_INVITE_ACCOUNTS_HTTP"] == "1"
                         and environment["LUMINOVIA_INVITE_PUBLISHABLE_KEY"] == self.expected["functions"]["LUMINOVIA_FINANCE_PUBLISHABLE_KEY"])
        if self.account_create:
            self.require(environment["LUMINOVIA_INVITE_CREATE_HTTP"] == "1")
        for path, minimum, maximum in (
            (directory / "service-role.key", 1, 8192),
            (self.ETC / "workers/identity.key", 64, 65),
        ):
            info = path.lstat()
            self.require(stat.S_ISREG(info.st_mode) and info.st_uid == 0 and info.st_nlink == 1
                         and stat.S_IMODE(info.st_mode) in (0o400, 0o600)
                         and minimum <= info.st_size <= maximum)
            self.files[path] = digest(path)
        self.require(role_key and (directory / "service-role.key").read_bytes()
                     in (role_key.encode(), role_key.encode() + b"\n"))
        expected_service = {
            "LUMINOVIA_WORKER": "invite-http",
            "LUMINOVIA_INVITE_ORIGIN": origin,
            "PORTAL_INVITES_ENABLED": invites,
            "LUMINOVIA_INVITE_SERVICE_ROLE_KEY_FILE": "/run/credentials/luminovia-invite-http.service/service-role.key",
            "LUMINOVIA_INVITE_IDENTITY_KEY_FILE": "/run/credentials/luminovia-invite-http.service/identity.key",
        }
        if self.account_invites:
            expected_service.update(LUMINOVIA_INVITE_ACCOUNTS_HTTP="1",
                                    LUMINOVIA_INVITE_PUBLISHABLE_KEY=self.expected["functions"]["LUMINOVIA_FINANCE_PUBLISHABLE_KEY"])
        if self.account_create:
            key_path = self.ETC / "workers/entry.key"
            info = key_path.lstat()
            self.require(stat.S_ISREG(info.st_mode) and info.st_uid == 0 and info.st_nlink == 1
                         and stat.S_IMODE(info.st_mode) in (0o400, 0o600) and info.st_size in (64, 65))
            self.files[key_path] = digest(key_path)
            expected_service.update(LUMINOVIA_INVITE_CREATE_HTTP="1",
                                    LUMINOVIA_INVITE_ENTRY_KEY_FILE="/run/credentials/luminovia-invite-http.service/entry.key")
        self.services["luminovia-invite-http.service"] = expected_service

    def deletions_settings(self, origin):
        path = self.ETC / "workers/deletions-http.env"
        values = self.settings(path)
        self.require(not path.lstat().st_mode & 0o077
                     and set(values) == {"LUMINOVIA_DELETIONS_ORIGIN"}
                     and values["LUMINOVIA_DELETIONS_ORIGIN"] == origin)
        key_path = self.ETC / "workers/removal.key"
        info = key_path.lstat()
        self.require(stat.S_ISREG(info.st_mode) and info.st_uid == 0 and info.st_nlink == 1
                     and not info.st_mode & 0o027
                     and info.st_size in (64, 65))
        self.files[key_path] = digest(key_path)
        self.services["luminovia-deletions-http.service"] = {
            "LUMINOVIA_WORKER": "deletions-http",
            "LUMINOVIA_DELETIONS_ORIGIN": origin,
            "LUMINOVIA_DELETIONS_KEY_FILE": "/run/credentials/luminovia-deletions-http.service/removal.key",
        }

    def service(self, unit, values, expected, roles, defaults):
        credentials = set()
        for family, login in roles.items():
            prefix = "LUMINOVIA_" + family + "_DB_"
            secret = defaults.get(prefix + "PASSWORD_FILE", values.get(prefix + "PASSWORD_FILE", ""))
            self.require(login and self.absolute(secret) and secret not in credentials)
            credentials.add(secret)
            expected[prefix + "LOGIN"] = login
            if prefix + "PASSWORD_FILE" not in defaults:
                expected[prefix + "PASSWORD_FILE"] = secret
        self.require(all(values.get(k) == v for k, v in expected.items())
                     and all(values.get(k, v) == v for k, v in defaults.items())
                     and not any(k in values for k in self.REMOTE)
                     and all(not k.startswith("LUMINOVIA_REMOVAL_") or k in expected for k in values))
        self.services[unit] = {**expected, **defaults}

    def process(self, unit, pid):
        # Check effective settings too. Unit overrides must not change the
        # reviewed route, login or credential path. Never read credentials.
        expected = self.services[unit]
        actual = {}
        try:
            with (Path("/proc") / pid / "environ").open("rb") as stream:
                raw = stream.read(1024 * 1024 + 1)
            self.require(len(raw) <= 1024 * 1024 and raw.endswith(b"\0"))
            for item in raw.split(b"\0"):
                key, _, value = item.partition(b"=")
                name = os.fsdecode(key)
                self.require(name not in self.REMOTE
                             and (not name.startswith("LUMINOVIA_REMOVAL_") or name in expected))
                self.require(name not in ("LTI_PLATFORM_ISSUER", "LTI_PLATFORM_RSA_PRIVATE_JWK"))
                self.require(name != self.HTTP or name in expected)
                self.require(not name.startswith("LUMINOVIA_LOGIN_") or name in expected)
                self.require(not name.startswith(("LUMINOVIA_PORTAL_", "LUMINOVIA_MAIL_ADMIN_",
                                                   "LUMINOVIA_INVITE_", "LUMINOVIA_LTI_",
                                                   "LUMINOVIA_DOCUMENTS_", "LUMINOVIA_UPLOAD_", "LUMINOVIA_BRANDING_", "LUMINOVIA_DELETIONS_")) or name in expected)
                if name in expected:
                    self.require(name not in actual)
                    actual[name] = os.fsdecode(value)
        except OSError as error:
            raise UpdateError("native_only_service_unavailable") from error
        self.require(actual == expected)

    def rendered(self, tree, kind, configuration, edge_free=False):
        if edge_free:
            self.require(self.no_edge and self.all_edge_handlers_native)
        if kind == "web":
            caddy = (Path(tree) / "deploy/hostinger/Caddyfile").read_text(encoding="utf-8")
            if self.no_edge:
                self.require("{$PORTAL_RUST_NO_EDGE:0}" in caddy and "respond @noEdgeFunctions 404" in caddy)
            if self.mail_admin:
                self.require("{$PORTAL_RUST_MAIL_ADMIN_INGRESS:0}" in caddy and "reverse_proxy @nativeMailAdmin unix//srv/.platform-finance.sock" in caddy)
            if self.portal:
                self.require("{$PORTAL_RUST_PORTAL_INGRESS:0}" in caddy and "reverse_proxy @nativePortal unix//srv/.platform-finance.sock" in caddy)
            if self.integration:
                self.require("{$PORTAL_RUST_INTEGRATION_INGRESS:0}" in caddy and "unix//srv/.company-integration.sock" in caddy)
            if self.uploads:
                self.require("{$PORTAL_RUST_UPLOADS_INGRESS:0}" in caddy
                             and "reverse_proxy @nativeUploads unix//srv/.documents.sock" in caddy)
            if self.documents:
                self.require("{$PORTAL_RUST_DOCUMENTS_INGRESS:0}" in caddy and "unix//srv/.documents.sock" in caddy)
            if self.branding:
                self.require("{$PORTAL_RUST_BRANDING_INGRESS:0}" in caddy and "unix//srv/.branding.sock" in caddy)
            if self.lti_full:
                self.require("{$PORTAL_RUST_LTI_FULL_INGRESS:0}" in caddy
                             and "reverse_proxy @nativeLtiFull unix//srv/.learning-lti.sock" in caddy)
            if self.lti:
                self.require("{$PORTAL_RUST_LTI_INGRESS:0}" in caddy
                             and "unix//srv/.learning-lti.sock" in caddy)
            if self.login:
                self.require("{$PORTAL_RUST_LOGIN_INGRESS:0}" in caddy and "unix//srv/.human-login.sock" in caddy)
            if self.invite:
                self.require("{$PORTAL_RUST_INVITE_INGRESS:0}" in caddy
                             and "unix//srv/.invite-lecturer.sock" in caddy)
            if self.account_invites:
                self.require("{$PORTAL_RUST_ACCOUNT_INVITES_INGRESS:0}" in caddy
                             and "accounts/v1/invitations" in caddy
                             and "company-participant-invitations" in caddy
                             and "unix//srv/.invite-lecturer.sock" in caddy)
            if self.account_create:
                self.require("{$PORTAL_RUST_ACCOUNT_CREATE_INGRESS:0}" in caddy
                             and "accounts/v1/users" in caddy
                             and "unix//srv/.invite-lecturer.sock" in caddy)
            if self.deletions:
                self.require("{$PORTAL_RUST_DELETIONS_INGRESS:0}" in caddy
                             and "unix//srv/.deletions.sock" in caddy)
            if self.website:
                self.require("{$PORTAL_RUST_WEBSITE_INGRESS:0}" in caddy and "unix//srv/.website-enquiry.sock" in caddy)
            if self.storage_only:
                self.require("{$PORTAL_RUST_STORAGE_ONLY:0}" in caddy and "respond @storageMutation 405" in caddy)
            self.require(all("{$PORTAL_RUST_" + flag + ":0}" in caddy for flag in self.WEB)
                         and "header X-Luminovia-Editor course-v1" in caddy
                         and "header X-Luminovia-Exchange internal-eur-v1" in caddy)
        if self.no_edge and kind == "backend":
            services = configuration.get("services", {})
            if edge_free:
                self.require("functions" not in services)
                for name, spec in services.items():
                    self.require("deno" not in name.lower() and "edge" not in name.lower())
                    self.require("edge" not in str(spec.get("image", "")).lower()
                                 and "deno" not in str(spec.get("image", "")).lower())
                    for mount in spec.get("volumes", []):
                        self.require("/run/luminovia/edge" not in str(mount)
                                     and "/etc/luminovia/edge-keys" not in str(mount))
                    values = spec.get("environment", {})
                    self.require(not any("EDGE" in key.upper() or "DENO" in key.upper() for key in values))
                if self.accounts:
                    self.accounts.rendered(tree, services, self.direct_accounts)
                else:
                    RemovalAccounts.disabled(services)
                self.removal_stack(tree, configuration)
            else:
                self.require(services.get("functions", {}).get("profiles") == ["deno"])
            clusters = Path(tree) / "deploy/hostinger/selfhost/envoy/cds.native.yaml"
            mounts = [m for m in services.get("api-gw", {}).get("volumes", [])
                      if m.get("target") == "/etc/envoy/cds.yaml"]
            self.require(len(mounts) == 1 and mounts[0].get("type") == "bind"
                         and mounts[0].get("read_only") is True
                         and Path(mounts[0]["source"]).resolve() == clusters.resolve())
        if self.lti and kind == "backend":
            services = configuration.get("services", {})
            if not edge_free:
                functions = services.get("functions", {}).get("environment", {})
                self.require(bool(functions.get("LTI_PLATFORM_ISSUER"))
                             and ((functions.get("LTI_PLATFORM_RSA_PRIVATE_JWK") == "")
                                  if self.lti_full else bool(functions.get("LTI_PLATFORM_RSA_PRIVATE_JWK")))
                             and functions.get("LTI_PLATFORM_SERVICE_URL") ==
                             self.expected["functions"]["LTI_PLATFORM_SERVICE_URL"])
            for name, spec in services.items():
                if name != "functions":
                    values = spec.get("environment", {})
                    self.require("LTI_PLATFORM_ISSUER" not in values
                                 and "LTI_PLATFORM_SERVICE_URL" not in values
                                 and "LTI_PLATFORM_RSA_PRIVATE_JWK" not in values)
        for service, expected in self.expected.items():
            if edge_free and service == "functions":
                continue
            if (kind == "web") != (service == "web"):
                continue
            spec = configuration.get("services", {}).get(service, {})
            values = spec.get("environment", {})
            self.require(all(values.get(k) == v for k, v in expected.items()))
            if service in ("web", "functions", "mail-relay"):
                self.require(values.get(self.STORAGE, "0") == expected.get(self.STORAGE, "0"))
            if service in ("web", "functions"):
                self.require(all(values.get(k, "0") == expected.get(k, "0") for k in self.INGRESS))
            if service == "auth" and self.mail_admin:
                ports = [p for p in spec.get("ports", []) if str(p.get("target")) == "8080"]
                self.require(len(ports) == 1 and ports[0].get("host_ip") == "127.0.0.1"
                             and str(ports[0].get("published")) == "18768"
                             and ports[0].get("protocol", "tcp") == "tcp")
            if service == "functions" and self.mail_admin:
                self.require(not values.get("PORTAL_MAIL_RELAY_CONTROL_TOKEN")
                             and not values.get("PORTAL_MAIL_RELAY_URL"))
            if service == "functions" and self.website:
                self.require(not values.get("PORTAL_WEBSITE_INTEGRATION_TOKEN"))
            if service in ("web", "auth", "db"):
                continue
            mounts = {v["target"]: v.get("source") for v in spec.get("volumes", [])
                      if v.get("type") == "bind" and v.get("read_only") is True}
            if service == "functions":
                if self.accounts:
                    self.accounts.rendered(tree, configuration["services"], self.direct_accounts)
                else:
                    RemovalAccounts.disabled(configuration["services"])
                if self.REMOVAL_UNIT in self.services:
                    self.removal_stack(tree, configuration)
                self.require(values.get("PORTAL_RUST_REMOVAL_WORKER", "0") ==
                             expected.get("PORTAL_RUST_REMOVAL_WORKER", "0"))
                self.require(mounts.get("/run/luminovia/edge") == "/run/luminovia-edge"
                             and mounts.get("/run/luminovia/keys") == "/etc/luminovia/edge-keys"
                             and "LUMINOVIA_MAIL_WORKER_KEY_FILE" not in values
                             and "LUMINOVIA_WEBHOOK_WORKER_KEY_FILE" not in values)
            else:
                self.require(spec.get("user") == "10001:10001" and spec.get("group_add") == [self.mail_gid]
                             and mounts.get("/run/luminovia-mail") == "/run/luminovia-mail"
                             and mounts.get("/run/luminovia-mail-key/ipc.key") == "/etc/luminovia/mail-relay/ipc.key")

    @property
    def direct_accounts(self):
        return (self.storage_only and self.portal and self.invite and self.account_invites
                and self.account_create and self.deletions and bool(self.accounts))

    @property
    def all_edge_handlers_native(self):
        # Calendar and recovery have no Edge entry point on storage-only hosts.
        # Keep the shared adapters until the last independent handler moves.
        return (self.direct_accounts and self.integration and self.website
                and self.documents and self.uploads and self.branding
                and self.lti_full and self.login and self.mail_admin)

    def removal_stack(self, tree, configuration):
        # The base project passes the gate even without the overlay. Verify
        # both sides of the actual transport before opening writers.
        accounts = Path(tree) / "supabase/functions/accounts/index.ts"
        ipc = Path(tree) / "supabase/functions/_shared/native.ts"
        self.require((self.direct_accounts or "PORTAL_RUST_REMOVAL_WORKER" in accounts.read_text(encoding="utf-8"))
                     and (self.all_edge_handlers_native or '"removal"' in ipc.read_text(encoding="utf-8")))
        protected = (self.ETC / "removal", self.ETC / "workers", Path("/run/credentials"))
        protected += (RemovalAccounts.ETC, RemovalAccounts.DIRECTORY)
        for service, spec in configuration["services"].items():
            if self.accounts and service == RemovalAccounts.SERVICE:
                # Its complete mount and environment allowlists were checked above.
                continue
            values = spec.get("environment", {})
            self.require(not any(k.startswith("LUMINOVIA_REMOVAL_") for k in values))
            for mount in spec.get("volumes", []):
                if mount.get("type") != "bind":
                    continue
                source = Path(mount["source"]).resolve()
                self.require(not any(source.is_relative_to(p) or p.is_relative_to(source) for p in protected))
                if service == "functions":
                    target = PurePosixPath(mount["target"])
                    self.require(not any(target != p and target.is_relative_to(p) for p in
                                     (PurePosixPath("/run/luminovia/edge"), PurePosixPath("/run/luminovia/keys"))))

    def removal_mounts(self, container):
        mounts = json.loads(self.host.command(["docker", "inspect", "--type=container", "--format",
                                               "{{json .Mounts}}", container]))
        for target, source in (("/run/luminovia/edge", "/run/luminovia-edge"),
                               ("/run/luminovia/keys", "/etc/luminovia/edge-keys")):
            relevant = [m for m in mounts if PurePosixPath(m["Destination"]).is_relative_to(target)]
            self.require(len(relevant) == 1 and relevant[0]["Destination"] == target
                         and relevant[0]["Type"] == "bind" and relevant[0]["Source"] == source
                         and relevant[0]["RW"] is False)
        socket = Path("/run/luminovia-edge/removal/removal.sock")
        self.require(not socket.is_symlink() and socket.is_socket())

    def running(self):
        # A site-only update does not recreate either container. Check actual
        # switches before accepting one, and again after a full restart.
        self.unchanged()
        if self.accounts:
            self.accounts.running(self.host)
        elif self.REMOVAL_UNIT in self.services:
            # An operator may have changed the env file before recreating Auth.
            # Refuse a stale admin grant even if its bridge has stopped.
            auth = self.host.compose("backend", ["ps", "--quiet", "auth"]).decode().strip()
            self.require(re.fullmatch(r"[a-f0-9]{64}", auth))
            template = ('{{range .Config.Env}}{{if eq (index (split . "=") 0) "GOTRUE_JWT_ADMIN_ROLES"}}'
                        '{{println .}}{{end}}{{end}}')
            roles = self.host.command(["docker", "inspect", "--type=container", "--format", template, auth])
            self.require(roles.decode().strip() == "GOTRUE_JWT_ADMIN_ROLES=service_role")
        for service, expected in self.expected.items():
            if self.no_edge and service == "functions":
                # Stopped containers can revive on host restart. Require the
                # operator to have removed the old service before cutover.
                remaining = self.host.command(["docker", "ps", "-aq",
                    "--filter", "label=com.docker.compose.project=luminovia-supabase",
                    "--filter", "label=com.docker.compose.service=functions"])
                self.require(not remaining.strip())
                continue
            kind = "web" if service == "web" else "backend"
            container = self.host.compose(kind, ["ps", "--quiet", service]).decode().strip()
            self.require(re.fullmatch(r"[a-f0-9]{64}", container))
            if self.lti:
                template = ('{{range .Config.Env}}'
                            '{{if eq (index (split . "=") 0) "LTI_PLATFORM_ISSUER"}}'
                            '{{println "LTI_PLATFORM_ISSUER"}}{{end}}'
                            '{{if eq (index (split . "=") 0) "LTI_PLATFORM_SERVICE_URL"}}'
                            '{{println "LTI_PLATFORM_SERVICE_URL"}}{{end}}'
                            '{{if eq (index (split . "=") 0) "LTI_PLATFORM_RSA_PRIVATE_JWK"}}'
                            '{{if eq . "LTI_PLATFORM_RSA_PRIVATE_JWK="}}'
                            '{{println "LTI_PLATFORM_RSA_PRIVATE_JWK_EMPTY"}}'
                            '{{else}}{{println "LTI_PLATFORM_RSA_PRIVATE_JWK_PRESENT"}}{{end}}{{end}}'
                            '{{end}}')
                present = self.host.command(["docker", "inspect", "--type=container", "--format", template, container])
                names = present.decode().strip().splitlines()
                jwk = ("LTI_PLATFORM_RSA_PRIVATE_JWK_EMPTY" if self.lti_full
                       else "LTI_PLATFORM_RSA_PRIVATE_JWK_PRESENT")
                wanted = ["LTI_PLATFORM_ISSUER", "LTI_PLATFORM_SERVICE_URL", jwk] if service == "functions" else []
                self.require(sorted(names) == sorted(wanted))
            if service == "auth" and self.mail_admin:
                ports = self.host.command(["docker", "inspect", "--type=container", "--format",
                                           '{{json (index .NetworkSettings.Ports "8080/tcp")}}', container])
                self.require(json.loads(ports) == [{"HostIp": "127.0.0.1", "HostPort": "18768"}])
            if service == "functions" and self.REMOVAL_UNIT in self.services:
                self.removal_mounts(container)
            # Request only reviewed settings. No credentials in argv or logs.
            names = " ".join('"' + k + '"' for k in expected)
            if service in ("web", "functions", "mail-relay") and not self.storage_only:
                names += ' "' + self.STORAGE + '"'
            disabled = [k for k in self.INGRESS if k not in expected] if service in ("web", "functions") else []
            names += "".join(' "' + k + '"' for k in disabled)
            if service == "functions" and not self.accounts:
                names += ' "' + RemovalAccounts.FLAG + '"'
            template = ('{{range .Config.Env}}{{if eq (index (split . "=") 0) ' + names
                        + '}}{{println .}}{{end}}{{end}}')
            output = self.host.command(["docker", "inspect", "--type=container", "--format", template, container])
            values = output.decode().strip().splitlines()
            if service in ("web", "functions", "mail-relay") and not self.storage_only and self.STORAGE + "=0" in values:
                values.remove(self.STORAGE + "=0")
            for flag in disabled:
                if flag + "=0" in values:
                    values.remove(flag + "=0")
            if service == "functions" and not self.accounts and RemovalAccounts.FLAG + "=0" in values:
                # Older functions containers predate this opt-in. Missing and 0
                # both select the default. Reject duplicates and any other value.
                values.remove(RemovalAccounts.FLAG + "=0")
            self.require(sorted(values) == sorted(k + "=" + v for k, v in expected.items()))


# Native releases contain no login material. A separate operator opt-in binds
# this controller to existing systemd units and their dedicated database roles.
class NativeRelease:
    PREFIX = "deploy/hostinger/rust/"
    WEBSITE_ENQUIRY = "deploy/hostinger/finance/luminovia-website-enquiry"
    WEBSITE_ENQUIRY_UNIT = "luminovia-website-enquiry.service"
    WEBSITE_PROXY_SOCKET = "luminovia-website-proxy.socket"
    WEBSITE_PROXY_SERVICE = "luminovia-website-proxy.service"
    INTEGRATION_SOCKET = "luminovia-integration-proxy.socket"
    INTEGRATION_SERVICE = "luminovia-integration-proxy.service"
    LTI_SOCKET = "luminovia-lti-proxy.socket"
    LTI_SERVICE = "luminovia-lti-proxy.service"
    LTI_DROPIN = "luminovia-worker@launch.service.d/lti.conf"
    MAIL_ADMIN_DROPIN = "luminovia-finance.service.d/mail-admin.conf"
    LOGIN_DROPIN = "luminovia-worker@entry.service.d/login.conf"
    LOGIN_SOCKET = "luminovia-login-proxy.socket"
    LOGIN_SERVICE = "luminovia-login-proxy.service"
    INVITE_HTTP_UNIT = "luminovia-invite-http.service"
    INVITE_PROXY_SOCKET = "luminovia-invite-proxy.socket"
    INVITE_PROXY_SERVICE = "luminovia-invite-proxy.service"
    INVITE_CREATION_DROPIN = "luminovia-invite-http.service.d/creation.conf"
    DELETIONS_HTTP_UNIT = "luminovia-deletions-http.service"
    DELETIONS_PROXY_SOCKET = "luminovia-deletions-proxy.socket"
    DELETIONS_PROXY_SERVICE = "luminovia-deletions-proxy.service"
    DOCUMENTS_PROXY_SOCKET = "luminovia-documents-proxy.socket"
    DOCUMENTS_PROXY_SERVICE = "luminovia-documents-proxy.service"
    DOCUMENTS_DROPIN = "luminovia-worker@files.service.d/documents.conf"
    BRANDING_PROXY_SOCKET = "luminovia-branding-proxy.socket"
    BRANDING_PROXY_SERVICE = "luminovia-branding-proxy.service"
    BRANDING_DROPIN = "luminovia-worker@platform.service.d/branding.conf"
    BINS = ("academy", "api", "maintenance", "reader", "worker")
    EDGE = ("entry", "files", "identity", "integration", "launch", "platform")
    API = "luminovia-finance.service"
    SOCKET = "luminovia-finance-proxy.socket"
    SCHEDULES = ("maintenance", "publication", "alerts", "auth_events")
    # Capability check only. Never use an archive to construct argv or to
    # enable a worker. Old controllers run this same reader with old flags.
    PROJECTIONS = {
        "format": "luminovia-projections-v1",
        "refresh": ["reader", "command", "--chat-keys", "--calendar", "--deletion-all",
                    "--mail-writer", "--entry-worker", "--files-worker", "--identity-worker",
                    "--integration-worker", "--launch-worker", "--mail-worker", "--webhook-worker"],
        "operatorOnly": ["--deletion-review-only", "--identity-worker-profiles",
                         "--identity-worker-no-profiles", "--removal-worker", "--removal-account-worker",
                         "--removal-storage", "--removal-account-storage", "--removal-pin"],
    }

    @staticmethod
    def mail_relay(env):
        enabled = env.get("PORTAL_RUST_MAIL_WORKER", "0")
        if enabled == "0":
            return False
        if enabled != "1" or env.get("PORTAL_RUST_RUNTIME") != "1":
            raise UpdateError("invalid_native_mail_flag")
        try:
            gid = grp.getgrnam("luminovia-mail").gr_gid
            key = Path("/etc/luminovia/mail-relay/ipc.key")
            for directory in key.parents:
                info = directory.lstat()
                if (not stat.S_ISDIR(info.st_mode) or info.st_uid != 0 or info.st_mode & 0o022
                        or directory == key.parent and stat.S_IMODE(info.st_mode) != 0o700):
                    raise UpdateError("unsafe_native_relay_directory")
            info = key.lstat()
        except (KeyError, OSError) as error:
            raise UpdateError("native_relay_provisioning_required") from error
        if (gid == 0 or env.get("PORTAL_RUST_MAIL_GID") != str(gid)
                or os.environ.get("PORTAL_RUST_MAIL_GID", str(gid)) != str(gid)
                or not stat.S_ISREG(info.st_mode) or info.st_uid != 10001 or info.st_nlink != 1
                or stat.S_IMODE(info.st_mode) != 0o600 or info.st_size not in (64, 65)):
            raise UpdateError("unsafe_native_relay_configuration")
        return True

    @staticmethod
    def database_socket(env):
        value = env.get("PORTAL_RUST_DB_SOCKET", "0")
        if value not in ("0", "1") or (value == "1" and env.get("PORTAL_RUST_RUNTIME") != "1"):
            raise UpdateError("invalid_native_database_socket_flag")
        return value == "1"

    @classmethod
    def prepare(cls, host, env, stage, manifest, recovering):
        cls.database_socket(env)
        host.native_only = NativeOnly.load(host, env)
        if host.state.get("nativeFunctionOwner") == "native-functions-v1" and (
            not host.native_only or not host.native_only.no_edge
        ):
            raise UpdateError("native_function_handoff_required")
        cls.mail_relay(env)
        required = env.get("PORTAL_RUST_RUNTIME", "0")
        if required not in ("0", "1"):
            raise UpdateError("invalid_native_runtime_flag")
        if required == "0":
            paths = {item["path"] for item in manifest["files"]}
            if cls.PREFIX + "build.json" in paths and not paths.intersection(LEGACY_DELIVERY_ENTRYPOINTS):
                raise UpdateError("native_delivery_requires_runtime")
            return None
        if host.root != Path("/opt/luminovia-portal") or os.uname().machine != "x86_64":
            raise UpdateError("unsupported_native_host")
        release = cls(host, env)
        release.strict = host.native_only
        if release.website_ingress and (
            not release.strict or not release.strict.storage_only or "entry" not in release.workers
        ):
            raise UpdateError("native_website_ingress_requires_storage_entry")
        if release.integration_ingress:
            if not release.strict or not release.strict.storage_only or "integration" not in release.workers:
                raise UpdateError("native_integration_requires_storage_worker")
            release.proxy_units(stage, manifest, (cls.INTEGRATION_SERVICE, cls.INTEGRATION_SOCKET))
        if release.lti_ingress:
            if not release.strict or not release.strict.storage_only or "launch" not in release.workers:
                raise UpdateError("native_lti_requires_storage_launch_worker")
            release.proxy_units(stage, manifest, (cls.LTI_SERVICE, cls.LTI_SOCKET))
        if release.lti_full_ingress:
            if not release.lti_ingress or not release.strict or not release.strict.storage_only \
                    or "launch" not in release.workers:
                raise UpdateError("native_lti_full_requires_lti_ingress")
            release.proxy_units(stage, manifest, (cls.LTI_DROPIN,))
        if release.login_ingress:
            if not release.strict or not release.strict.storage_only or "entry" not in release.workers:
                raise UpdateError("native_login_requires_storage_worker")
            release.proxy_units(stage, manifest, (cls.LOGIN_SERVICE, cls.LOGIN_SOCKET, cls.LOGIN_DROPIN))
        if release.invite_ingress:
            if not release.strict or not release.strict.storage_only or "identity" not in release.workers:
                raise UpdateError("native_invite_requires_storage_identity_worker")
            release.proxy_units(stage, manifest, (cls.INVITE_HTTP_UNIT, cls.INVITE_PROXY_SERVICE,
                                                   cls.INVITE_PROXY_SOCKET))
        if release.deletions_ingress:
            if (not release.strict or not release.strict.storage_only
                    or not release.strict.accounts or "removal" not in release.workers):
                raise UpdateError("native_deletions_requires_storage_removal_account")
            release.proxy_units(stage, manifest, (cls.DELETIONS_HTTP_UNIT, cls.DELETIONS_PROXY_SERVICE,
                                                   cls.DELETIONS_PROXY_SOCKET))
        if release.account_create_ingress:
            if (not release.strict or not release.strict.storage_only or not release.account_invites_ingress
                    or "entry" not in release.workers):
                raise UpdateError("native_account_create_requires_invite_and_entry_workers")
            release.proxy_units(stage, manifest, (cls.INVITE_CREATION_DROPIN,))
        if release.branding_ingress:
            if not release.strict or not release.strict.storage_only or not release.documents_ingress or "platform" not in release.workers:
                raise UpdateError("native_branding_requires_storage_platform")
            release.proxy_units(stage, manifest, (cls.BRANDING_PROXY_SERVICE, cls.BRANDING_PROXY_SOCKET, cls.BRANDING_DROPIN))
        if release.documents_ingress:
            if not release.strict or not release.strict.storage_only or "files" not in release.workers:
                raise UpdateError("native_documents_requires_storage_files_worker")
            release.proxy_units(stage, manifest, (cls.DOCUMENTS_PROXY_SERVICE, cls.DOCUMENTS_PROXY_SOCKET,
                                                   cls.DOCUMENTS_DROPIN))
        if env.get(NativeOnly.MAIL_ADMIN) == "1":
            if not release.strict or not release.strict.storage_only or "mail" not in release.workers:
                raise UpdateError("native_mail_admin_requires_mail_worker")
            release.proxy_units(stage, manifest, (cls.MAIL_ADMIN_DROPIN,))
        release.inventory(stage, manifest)
        if release.deliveries:
            if not release.strict or not release.strict.storage_only:
                raise UpdateError("native_delivery_requires_storage_only")
            release.delivery_units(stage)
        if "removal" in release.workers:
            if not release.strict:
                raise UpdateError("native_removal_strict_profile_required")
            release.strict.removal_host(manifest)
        overlays = ["native-mail.yml"] if "mail" in release.workers else []
        if env.get(NativeOnly.MAIL_ADMIN) == "1":
            overlays.append("native-mail-admin.yml")
        for overlay_name in overlays:
            name = "deploy/hostinger/finance/" + overlay_name
            entry = next((f for f in manifest["files"] if f["path"] == name), None)
            overlay = Path(stage) / name
            if (not entry or overlay.is_symlink() or not overlay.is_file()
                    or digest(overlay) != entry["sha256"]):
                raise UpdateError("native_relay_overlay_required")
        # Also bind locally supplied packages to the approved published bytes.
        if recovering:
            host.verify_forward_retry_identity(manifest)
        else:
            host.verify_reviewed_release_identity(manifest)
        if release.strict and release.strict.storage_only:
            release.verification_stage = stage
            release.verify_baseline(stage, manifest)
        if release.socket_logins:
            release.verify_socket_release(stage, manifest)
        if not recovering:
            release.require_active()
            release.verify_process(cls.API, "api")
            for family in release.workers:
                release.verify_process("luminovia-worker@" + family + ".service", "worker")
            if release.website_ingress:
                release.verify_process(cls.WEBSITE_ENQUIRY_UNIT, "website-enquiry")
            if "webhook" in release.deliveries:
                release.verify_process("luminovia-webhook.service", "webhook")
            if release.strict:
                release.strict.running()
                release.verify_schedules()
        return release

    def __init__(self, host, env):
        self.strict = None
        self.host = host
        self.units = [self.API, self.SOCKET]
        self.workers = []
        self.installers = []
        self.projection_plan = False
        roles = set()

        def dedicated(family):
            role = env.get("PORTAL_RUST_" + family.upper() + "_LOGIN", "")
            if not re.fullmatch(r"[a-z][a-z0-9_]{0,62}", role) or role in roles or role.startswith("pg_") or role in {
                "postgres", "anon", "authenticated", "authenticator", "service_role", "supabase_admin"
            }:
                raise UpdateError("native_dedicated_login_required")
            roles.add(role)
            return role

        def enabled(flag):
            value = env.get("PORTAL_RUST_" + flag.upper(), "0")
            if value not in ("0", "1"):
                raise UpdateError("invalid_native_option")
            return value == "1"

        self.native_compose = False
        self.native_relay = False
        self.function_only = False
        self.delivery_only = False
        self.delivery_plan = False
        self.integration_ingress = enabled("integration_ingress")
        self.lti_ingress = enabled("lti_ingress")
        self.lti_full_ingress = enabled("lti_full_ingress")
        if self.lti_full_ingress and not self.lti_ingress:
            raise UpdateError("native_lti_full_requires_lti_ingress")
        self.login_ingress = enabled("login_ingress")
        self.invite_ingress = enabled("invite_ingress")
        self.account_invites_ingress = enabled("account_invites_ingress")
        self.account_create_ingress = enabled("account_create_ingress")
        self.deletions_ingress = enabled("deletions_ingress")
        self.documents_ingress = enabled("documents_ingress")
        self.branding_ingress = enabled("branding_ingress")
        if self.branding_ingress and not (self.documents_ingress and enabled("uploads_ingress")):
            raise UpdateError("native_branding_requires_documents_uploads")
        self.website_ingress = enabled("website_ingress")
        self.deliveries = {name for name, flag in (("notices", "notice_delivery"), ("webhook", "webhook_delivery"),
                                                   ("push", "push_delivery"))
                           if enabled(flag)}

        installer = [dedicated("reader")]
        if env.get("PORTAL_RUST_COMMAND_LOGIN"):
            installer.append(dedicated("command"))
        self.installers.append(installer)
        # Operator-only key custody. Preflight the dedicated role and HBA
        # without adding a key installer to automatic projection refresh.
        self.reserved_profiles = env.get("PORTAL_RUST_RESERVED_PROFILES") == "1"
        self.identity_login = env.get("PORTAL_RUST_IDENTITY_LOGIN", "")
        self.xapi = bool(env.get("PORTAL_RUST_XAPI_LOGIN"))
        if self.xapi:
            dedicated("xapi")
        removal = enabled("removal_worker")
        for family, option in (("chat", "--chat-keys"), ("calendar", "--calendar"), ("deletion", "--deletion-all")):
            if env.get("PORTAL_RUST_" + family.upper() + "_LOGIN"):
                role = dedicated(family)
                # Reserve and validate the login even when the reviewer and
                # executor must remain operator-managed as one pinned pair.
                if family != "deletion" or not removal:
                    self.installers.append([option, role])
        if env.get("PORTAL_RUST_MAIL_WRITER_LOGIN"):
            if len(installer) != 2 or installer[1] != env["PORTAL_RUST_MAIL_WRITER_LOGIN"]:
                raise UpdateError("mail_writer_requires_command_login")
            self.installers.append(["--mail-writer", installer[1]])
        for family in (*self.EDGE, "mail", "webhook"):
            if enabled(family + "_worker"):
                if family == "platform":
                    if len(installer) != 2:
                        raise UpdateError("platform_worker_requires_command_login")
                else:
                    self.installers.append(["--" + family + "-worker", dedicated(family)])
                self.units.append("luminovia-worker@" + family + ".service")
                self.workers.append(family)
        if self.website_ingress:
            self.units.extend((self.WEBSITE_ENQUIRY_UNIT, self.WEBSITE_PROXY_SOCKET))
        if self.integration_ingress:
            self.units.append(self.INTEGRATION_SOCKET)
        if self.lti_ingress:
            self.units.append(self.LTI_SOCKET)
        if self.login_ingress:
            self.units.append(self.LOGIN_SOCKET)
        if self.invite_ingress:
            self.units.extend((self.INVITE_HTTP_UNIT, self.INVITE_PROXY_SOCKET))
        if self.deletions_ingress:
            self.units.extend((self.DELETIONS_HTTP_UNIT, self.DELETIONS_PROXY_SOCKET))
        if self.documents_ingress:
            self.units.append(self.DOCUMENTS_PROXY_SOCKET)
        if self.branding_ingress:
            self.units.append(self.BRANDING_PROXY_SOCKET)
        # Only supervise this separately provisioned worker. Its approved
        # fence, Storage policy and executor grants are outside release DDL.
        if removal:
            if not env.get("PORTAL_RUST_DELETION_LOGIN"):
                raise UpdateError("native_removal_reviewer_required")
            dedicated("removal")
            self.units.append(NativeOnly.REMOVAL_UNIT)
            self.workers.append("removal")
        self.auth_events = enabled("auth_events")
        if self.auth_events and "luminovia_auth_events" in roles:
            raise UpdateError("native_dedicated_login_required")
        self.timers = ["luminovia-" + name.replace("_", "-") + ".timer"
                       for name in self.SCHEDULES if enabled(name)]
        self.delivery_timers = ["luminovia-" + name + ".timer" for name in ("notices", "push")
                                if name in self.deliveries]
        self.timers.extend(self.delivery_timers)
        self.units.extend(self.timers)
        if "webhook" in self.deliveries:
            self.units.append("luminovia-webhook.service")
        self.guard_digest = env.get("PORTAL_RUST_DB_GUARD_SHA256", "")
        self.socket_logins = ()
        if self.database_socket(env):
            for name in self.SCHEDULES:
                if enabled(name):
                    role = "luminovia_" + name
                    if role in roles:
                        raise UpdateError("native_dedicated_login_required")
                    roles.add(role)
            self.socket_logins = tuple(sorted(roles))

    def verify_socket_release(self, stage, manifest):
        # The operator installs the guard separately. A release must never
        # supply its own replacement for the program executed as root.
        files = {f["path"]: f["sha256"] for f in manifest["files"]}
        prefix = "deploy/hostinger/finance/native-database."
        overlay = self.host.source / (prefix + "yml")
        if (not re.fullmatch(r"[a-f0-9]{64}", self.guard_digest) or overlay.is_symlink() or not overlay.is_file()
                or digest(overlay) != files.get(prefix + "yml")):
            raise UpdateError("native_database_socket_review_required")
        self.check_socket()

        # Ignore only the different staging root. Even the base command
        # hidden by Compose command replacement must still match.
        args = ["config", "--no-path-resolution", "--format", "json"]
        current = json.loads(self.host.compose("backend", args))["services"]["db"]
        candidate = json.loads(self.host.compose("backend", args, tree=stage))["services"]["db"]
        base = json.loads(self.host.compose("backend", args, tree=stage, base_database=True))["services"]["db"]
        live = json.loads(self.host.command(["docker", "inspect", "--type=container", "--format",
                                            "{{json .Config.Cmd}}", DB]))
        image = self.host.command(["docker", "inspect", "--type=container", "--format",
                                   "{{.Config.Image}}", DB]).decode().strip()
        extra = ["-c", "unix_socket_directories=/var/run/postgresql,/run/luminovia-postgres"]
        if (current != candidate or candidate.get("image") != image or candidate.get("command") != live
                or live != base.get("command", []) + extra):
            raise UpdateError("native_database_socket_review_required")

    @staticmethod
    def database_guard(expected):
        guard = Path("/usr/local/libexec/luminovia-native-database")
        try:
            for directory in guard.parents:
                info = directory.lstat()
                if not stat.S_ISDIR(info.st_mode) or info.st_uid != 0 or info.st_mode & 0o022:
                    raise UpdateError("unsafe_native_database_guard")
            info = guard.lstat()
            if (not stat.S_ISREG(info.st_mode) or info.st_uid != 0 or info.st_nlink != 1
                    or stat.S_IMODE(info.st_mode) != 0o700 or not HASH.fullmatch(expected) or digest(guard) != expected):
                raise UpdateError("unsafe_native_database_guard")
            return str(guard)
        except OSError as error:
            raise UpdateError("unsafe_native_database_guard") from error

    def check_socket(self):
        if not self.socket_logins:
            return
        try:
            guard = self.database_guard(self.guard_digest)
            result = self.host.command([str(guard), "--database-socket", "--check", *self.socket_logins], timeout=120)
            if result != b"native-database-socket-v1\n":
                raise UpdateError("invalid_native_database_guard_response")
        except (OSError, UpdateError) as error:
            raise UpdateError("native_database_socket_check_failed") from error

    def inventory(self, stage, manifest):
        files = {f["path"]: f for f in manifest["files"] if f["path"].startswith(self.PREFIX)}
        paths = [self.PREFIX + "luminovia-" + name for name in self.BINS]
        meta = self.PREFIX + "build.json"
        if set(files) != {*paths, meta} or not 1 <= files[meta]["size"] <= 16384:
            raise UpdateError("native_package_incomplete")
        try:
            build = json.loads((stage / meta).read_bytes())
        except (ValueError, UnicodeError) as error:
            raise UpdateError("invalid_native_build") from error
        # Schema 2 retires delivery entry points. Older native controllers
        # only accept schema 1 and must first take a compatibility update.
        if not isinstance(build, dict) or type(build.get("schemaVersion")) is not int:
            raise UpdateError("invalid_native_build")
        # Schema 3 is irreversible on a mixed host. An older controller
        # rejects it before copying the application or stopping any writers.
        self.native_compose = build["schemaVersion"] == 5
        if self.host.state.get("nativeComposeOwner") == "native-compose-v1" and not self.native_compose:
            raise UpdateError("native_compose_downgrade")
        self.native_relay = self.native_compose or build["schemaVersion"] == 4
        no_edge = self.native_relay or build["schemaVersion"] == 3
        if self.host.state.get("nativeRelayOwner") == "native-relay-v1" and not self.native_relay:
            raise UpdateError("native_relay_handoff_required")
        if not no_edge and self.host.state.get("nativeFunctionOwner") == "native-functions-v1":
            raise UpdateError("native_function_handoff_required")
        self.function_only = no_edge
        self.delivery_only = no_edge or build["schemaVersion"] == 2
        if "retirementPlan" in build:
            if not self.delivery_only or build["retirementPlan"] != "native-delivery-v1":
                raise UpdateError("invalid_native_retirement_profile")
            self.delivery_plan = True
        incoming = {item["path"] for item in manifest["files"]}
        if self.native_compose:
            if (build.get("composeOwner") != "native-compose-v1"
                    or "deploy/hostinger/finance/native-compose.yml" in incoming
                    or any(i["service"] == "functions" for i in manifest["runtime"]["images"])):
                raise UpdateError("native_compose_required")
        elif "composeOwner" in build:
            raise UpdateError("invalid_native_compose_profile")
        if self.native_relay:
            if build.get("relayOwner") != "native-relay-v1" or incoming.intersection(LEGACY_RELAY_INPUTS):
                raise UpdateError("native_relay_handoff_required")
            # Accept the previous all-static layout for signed forward retries.
            # New packages require both notices and no top-level Supabase tree.
            notices = {item["path"]: item for item in manifest["files"]
                       if item["path"].startswith(PDF_NOTICES)}
            if notices and (any(name.startswith("supabase/") for name in incoming)
                            or notices.get(PDF_NOTICES + "LICENSE-DejaVu.txt", {}).get("sha256") != PDF_LICENSE_HASH
                            or not notices.get(PDF_NOTICES + "README.md", {}).get("size")):
                raise UpdateError("invalid_native_pdf_notices")
            if not notices and not LEGACY_PDF_ASSETS.keys() <= incoming:
                raise UpdateError("missing_native_pdf_notices")
            self.host.verify_relay = True
        elif "relayOwner" in build:
            raise UpdateError("invalid_native_relay_profile")
        if no_edge:
            if (not self.strict or not self.strict.no_edge or not self.strict.all_edge_handlers_native
                    or build.get("functionOwner") != "native-functions-v1"
                    or any(name.startswith("deploy/hostinger/selfhost/runtime/")
                           or name == "deploy/hostinger/supabase/upstream/volumes/functions/deno.jsonc"
                           or (name.startswith("supabase/functions/") and not name.endswith((".md", ".txt", ".ttf")))
                           for name in incoming)):
                raise UpdateError("native_function_handoff_required")
        elif "functionOwner" in build:
            raise UpdateError("invalid_native_function_profile")
        if self.delivery_only:
            if (build.get("deliveryOwner") != "native-delivery-v1" or not self.strict
                    or not self.strict.storage_only or self.deliveries != {"notices", "webhook", "push"}
                    or not {"mail", "webhook"}.issubset(self.workers)
                    or incoming.intersection(LEGACY_DELIVERY_FILES)):
                raise UpdateError("native_delivery_handoff_required")
        elif "deliveryOwner" in build:
            raise UpdateError("invalid_native_delivery_profile")
        expected = {
            "schemaVersion": 5 if self.native_compose else 4 if self.native_relay else 3 if no_edge else 2 if self.delivery_only else 1, "commit": manifest["commit"], "toolchain": "1.100.1",
            "target": "x86_64-unknown-linux-gnu", "profile": "release",
            "features": ["calendar-api", "finance-db"],
            "binaries": [{k: files[p][k] for k in ("path", "size", "sha256")} for p in paths],
        }
        if (not isinstance(build, dict) or any(build.get(k) != v for k, v in expected.items())
                or not SHA.fullmatch(str(build.get("sourceTree", "")))
                or not HASH.fullmatch(str(build.get("cargoLockSha256", "")))):
            raise UpdateError("native_package_identity_mismatch")
        # A downgrade to a reader without these guards can close existing
        # gates. A host using neither selector can still take older bundles.
        protected = "identity" in self.workers or "removal" in self.workers or any(
            args[0] == "--deletion-all" for args in self.installers
        )
        if "projectionPlan" in build:
            if build["projectionPlan"] != "native-projections-v1":
                raise UpdateError("invalid_native_projection_protocol")
            self.projection_plan = True
        if (protected or self.projection_plan or "projections" in build) and build.get("projections") != self.PROJECTIONS:
            raise UpdateError("native_projection_inventory_required")
        if self.strict and self.strict.storage_only and build.get("scheduleOwner") != "native-schedules-v2":
            raise UpdateError("native_scheduler_upgrade_required")
        if self.strict and self.strict.storage_only and build.get("ingress") != "native-ingress-v1":
            raise UpdateError("native_gateway_verifier_required")
        if self.strict and self.strict.storage_only and build.get("storageBaseline") != "storage-d9d0bed6-v1":
            raise UpdateError("native_baseline_verifier_required")
        if self.auth_events and build.get("authEvents") != "auth-audit-v1":
            raise UpdateError("native_auth_event_projection_required")
        if self.reserved_profiles and build.get("profileHandoff") != "reserved-identity-v1":
            raise UpdateError("native_profile_handoff_required")
        if self.xapi and build.get("xapiIdentity") != "operator-xapi-key-v1":
            raise UpdateError("native_xapi_identity_required")
        self.binaries = expected["binaries"]
        # Keep the systemd directory closed to additional binaries. The
        # bridge has exactly one separate, fixed bind source and build record.
        # A five-binary bundle remains valid only outside the account profile.
        bridge = str(RemovalAccounts.FINANCE / RemovalAccounts.BINARY)
        entry = next((f for f in manifest["files"] if f["path"] == bridge), None)
        active = self.strict and self.strict.accounts
        if active or entry is not None or "removalAuth" in build:
            if not entry or build.get("removalAuth") != {k: entry[k] for k in ("path", "size", "sha256")}:
                raise UpdateError("native_account_removal_binary_required")
            paths.append(bridge)
            if active:
                self.binaries.append(entry)
        # Older packages may omit both sides. A staged auxiliary must have
        # an exact build record. Only explicitly provisioned services join managed updates.
        for key, path, error in (
            ("websiteEnquiry", self.WEBSITE_ENQUIRY, "native_website_enquiry_binary_required"),
            ("pushDelivery", "deploy/hostinger/finance/luminovia-push", "native_push_binary_required"),
            ("notices", "deploy/hostinger/finance/luminovia-notices", "native_notices_binary_required"),
            ("webhook", "deploy/hostinger/finance/luminovia-webhook", "native_webhook_binary_required"),
        ):
            entry = next((f for f in manifest["files"] if f["path"] == path), None)
            service_name = "push" if key == "pushDelivery" else key
            managed = service_name in self.deliveries or (key == "websiteEnquiry" and self.website_ingress)
            if entry is None and key not in build and not managed:
                continue
            record = build.get(key)
            if (entry is None or not isinstance(record, dict)
                    or type(record.get("size")) is not int
                    or record != {k: entry[k] for k in ("path", "size", "sha256")}):
                raise UpdateError(error)
            paths.append(path)
            if managed:
                self.binaries.append(entry)
        for path in paths:
            with (stage / path).open("rb") as binary:
                head = binary.read(64)
            if len(head) != 64 or head[:7] != b"\x7fELF\x02\x01\x01" or head[16:20] != b"\x03\x00\x3e\x00":
                raise UpdateError("invalid_native_binary")

    def delivery_units(self, stage):
        # The updater may refresh approved binaries but never installs units,
        # creates identities or takes ownership of an existing delivery queue.
        root = Path("/etc/systemd/system")
        source = Path(stage) / "deploy/hostinger/finance"
        for name in sorted(self.deliveries):
            unit = "luminovia-" + name + ".service"
            dropin = unit + ".d/managed-runtime.conf"
            files = [unit, dropin]
            if name in ("notices", "push"):
                files.append("luminovia-" + name + ".timer")
                old_worker = "mail" if name == "notices" else "push"
                for extension in ("timer", "service"):
                    legacy = "luminovia-notification-" + old_worker + "." + extension
                    state = self.host.command(["systemctl", "show", legacy, "-p", "ActiveState",
                                               "--value"], timeout=10).strip()
                    policy = self.host.command(["systemctl", "show", legacy, "-p", "UnitFileState",
                                                "--value"], timeout=10).strip()
                    if state != b"inactive" or policy not in (b"", b"disabled", b"masked", b"static"):
                        raise UpdateError("legacy_" + old_worker + "_delivery_not_drained")
            for filename in files:
                installed = root / filename
                info = installed.lstat()
                if (not stat.S_ISREG(info.st_mode) or info.st_uid != 0 or info.st_mode & 0o022
                        or digest(installed) != digest(source / filename)):
                    raise UpdateError("native_delivery_unit_mismatch")
                self.strict.files[installed] = digest(installed)
            for service in (u for u in files if u.endswith((".service", ".timer"))):
                for key, expected in (("FragmentPath", str(root / service)),
                                      ("DropInPaths", str(root / dropin) if service == unit else ""),
                                      ("NeedDaemonReload", "no")):
                    actual = self.host.command(["systemctl", "show", service, "-p", key,
                                                "--value"], timeout=10).decode().strip()
                    if actual != expected:
                        raise UpdateError("native_delivery_unit_mismatch")

    def require_active(self):
        for unit in self.units:
            self.host.command(["systemctl", "is-active", "--quiet", unit], timeout=10)

    def proxy_units(self, stage, manifest, units):
        paths = {f["path"]: f["sha256"] for f in manifest["files"]}
        for unit in units:
            name = "deploy/hostinger/finance/" + unit
            installed = Path("/etc/systemd/system") / unit
            for path in (installed, Path(stage) / name):
                info = path.lstat()
                if (not stat.S_ISREG(info.st_mode) or info.st_uid != 0 or info.st_mode & 0o022
                        or digest(path) != paths.get(name)):
                    raise UpdateError("native_proxy_unit_mismatch")
            self.strict.files[installed] = paths[name]
            if unit in (self.LOGIN_DROPIN, self.MAIL_ADMIN_DROPIN, self.LTI_DROPIN, self.DOCUMENTS_DROPIN, self.BRANDING_DROPIN,
                        self.INVITE_CREATION_DROPIN):
                if unit == self.MAIL_ADMIN_DROPIN:
                    unit = self.API
                elif unit == self.LTI_DROPIN:
                    unit = "luminovia-worker@launch.service"
                elif unit == self.DOCUMENTS_DROPIN:
                    unit = "luminovia-worker@files.service"
                elif unit == self.BRANDING_DROPIN:
                    unit = "luminovia-worker@platform.service"
                elif unit == self.INVITE_CREATION_DROPIN:
                    unit = self.INVITE_HTTP_UNIT
                else:
                    unit = "luminovia-worker@entry.service"
                properties = (("DropInPaths", str(installed)), ("NeedDaemonReload", "no"))
            else:
                dropin = (str(installed.parent / self.INVITE_CREATION_DROPIN)
                          if unit == self.INVITE_HTTP_UNIT and self.account_create_ingress else "")
                properties = (("FragmentPath", str(installed)), ("DropInPaths", dropin), ("NeedDaemonReload", "no"))
            for key, expected in properties:
                actual = self.host.command(["systemctl", "show", unit, "-p", key, "--value"], timeout=10)
                if actual.decode().strip() != expected:
                    raise UpdateError("native_proxy_unit_mismatch")

    def verify_proxy_sockets(self, family, filename):
        try:
            proxy = (self.host.www / filename).lstat()
            directory = Path("/run/luminovia-edge") / family
            http = (directory / "http.sock").lstat()
            ipc = (directory / f"{family}.sock").lstat()
            if (not all(stat.S_ISSOCK(s.st_mode) and s.st_nlink == 1 for s in (proxy, http, ipc))
                    or proxy.st_uid != 0 or stat.S_IMODE(proxy.st_mode) != 0o600
                    or http.st_uid != pwd.getpwnam(f"luminovia-{family}").pw_uid
                    or http.st_gid != grp.getgrnam(f"luminovia-{family}").gr_gid
                    or stat.S_IMODE(http.st_mode) != 0o660 or http.st_uid != ipc.st_uid):
                raise UpdateError("native_proxy_not_ready")
        except (OSError, KeyError) as error:
            raise UpdateError("native_proxy_not_ready") from error

    def verify_invite_sockets(self):
        try:
            proxy = (self.host.www / ".invite-lecturer.sock").lstat()
            ingress = Path("/run/luminovia-invite-http/http.sock").lstat()
            account = pwd.getpwnam("luminovia-invite-http")
            group = grp.getgrnam("luminovia-invite-http")
            if (not all(stat.S_ISSOCK(info.st_mode) and info.st_nlink == 1 for info in (proxy, ingress))
                    or proxy.st_uid != 0 or stat.S_IMODE(proxy.st_mode) != 0o600
                    or ingress.st_uid != account.pw_uid or ingress.st_gid != group.gr_gid
                    or stat.S_IMODE(ingress.st_mode) != 0o660):
                raise UpdateError("native_invite_proxy_not_ready")
        except (OSError, KeyError) as error:
            raise UpdateError("native_invite_proxy_not_ready") from error

    def verify_deletions_sockets(self):
        try:
            proxy = (self.host.www / ".deletions.sock").lstat()
            ingress = Path("/run/luminovia-deletions-http/http.sock").lstat()
            account = pwd.getpwnam("luminovia-deletions-http")
            group = grp.getgrnam("luminovia-deletions-http")
            if (not all(stat.S_ISSOCK(info.st_mode) and info.st_nlink == 1 for info in (proxy, ingress))
                    or proxy.st_uid != 0 or stat.S_IMODE(proxy.st_mode) != 0o600
                    or ingress.st_uid != account.pw_uid or ingress.st_gid != group.gr_gid
                    or stat.S_IMODE(ingress.st_mode) != 0o660):
                raise UpdateError("native_deletions_proxy_not_ready")
        except (OSError, KeyError) as error:
            raise UpdateError("native_deletions_proxy_not_ready") from error

    def verify_website_sockets(self):
        try:
            proxy = (self.host.www / ".website-enquiry.sock").lstat()
            ingress = Path("/run/luminovia-website-enquiry/http.sock").lstat()
            entry = Path("/run/luminovia-edge/entry/entry.sock").lstat()
            expected = self.strict.services[self.WEBSITE_ENQUIRY_UNIT]
            if (not all(stat.S_ISSOCK(info.st_mode) for info in (proxy, ingress, entry))
                    or proxy.st_uid != 0 or stat.S_IMODE(proxy.st_mode) != 0o600
                    or ingress.st_uid != pwd.getpwnam("luminovia-website-enquiry").pw_uid
                    or ingress.st_gid != grp.getgrnam("luminovia-website-gateway").gr_gid
                    or stat.S_IMODE(ingress.st_mode) != 0o660
                    or str(entry.st_uid) != expected["LUMINOVIA_WEBSITE_ENQUIRY_WORKER_UID"]):
                raise UpdateError("native_website_proxy_not_ready")
        except (OSError, KeyError) as error:
            raise UpdateError("native_website_proxy_not_ready") from error

    def drain_delivery(self):
        # Drain delivery before stopping the IPC workers that finalize leases.
        if self.delivery_timers:
            self.host.command(["systemctl", "stop", *self.delivery_timers], timeout=30)
            batches = [timer.removesuffix(".timer") + ".service" for timer in self.delivery_timers]
            self.host.command(["systemctl", "stop", *batches], timeout=285)
        if "webhook" in self.deliveries:
            self.host.command(["systemctl", "stop", "luminovia-webhook.service"], timeout=80)

    def stop(self):
        units = [*self.units, "luminovia-finance-proxy.service"]
        if self.website_ingress:
            units.append(self.WEBSITE_PROXY_SERVICE)
        if self.integration_ingress:
            units.append(self.INTEGRATION_SERVICE)
        if self.lti_ingress:
            units.append(self.LTI_SERVICE)
        if self.login_ingress:
            units.append(self.LOGIN_SERVICE)
        if self.invite_ingress:
            units.append(self.INVITE_PROXY_SERVICE)
        if self.documents_ingress:
            units.append(self.DOCUMENTS_PROXY_SERVICE)
        if self.branding_ingress:
            units.append(self.BRANDING_PROXY_SERVICE)
        if self.deletions_ingress:
            units.append(self.DELETIONS_PROXY_SERVICE)
        units.extend(timer.removesuffix(".timer") + ".service" for timer in self.timers)
        self.host.command(["systemctl", "stop", *units], timeout=90)

    def install(self):
        for binary in self.binaries:
            path = self.host.source / binary["path"]
            info = path.lstat()
            if (not stat.S_ISREG(info.st_mode) or info.st_uid != 0 or info.st_nlink != 1
                    or info.st_mode & 0o022 or digest(path) != binary["sha256"]):
                raise UpdateError("unsafe_native_binary")
            path.chmod(0o755)
        if self.website_ingress or self.deliveries:
            directory = (self.host.source / self.WEBSITE_ENQUIRY).parent
            info = directory.lstat()
            if (not stat.S_ISDIR(info.st_mode) or info.st_uid != 0 or info.st_mode & 0o022
                    or info.st_mode & 0o7000):
                raise UpdateError("unsafe_native_website_directory")
            directory.chmod(0o755)
        # Keep the host-side source tree private. The service receives only a
        # read-only bind of the executable directory in its own mount namespace.
        directory = self.host.source / self.PREFIX
        if directory.is_symlink() or directory.stat().st_uid != 0:
            raise UpdateError("unsafe_native_directory")
        directory.chmod(0o755)
        def render(args, data=None):
            sql = self.host.command([
                "systemd-run", "--wait", "--pipe", "--quiet", "--collect",
                "-p", "DynamicUser=yes", "-p", "PrivateNetwork=yes",
                "-p", "PrivateTmp=yes", "-p", "NoNewPrivileges=yes",
                "-p", "ProtectSystem=strict", "-p", "ProtectHome=yes",
                "-p", "CapabilityBoundingSet=", "-p", "MemoryMax=128M",
                "-p", "RuntimeMaxSec=25", "-p", "InaccessiblePaths=/opt/luminovia-portal/private",
                "-p", "BindReadOnlyPaths=" + str(directory) + ":/run/luminovia-install",
                "/run/luminovia-install/luminovia-reader", *args,
            ], data=data, timeout=40)
            if not 0 < len(sql) <= 32 * 1024 * 1024:
                raise UpdateError("invalid_native_installation_plan")
            return sql

        if self.projection_plan:
            # Only locally selected role names and selectors enter the sandbox.
            # Validate the complete output before applying the first script.
            payload = json.dumps(self.installers, separators=(",", ":")).encode("ascii")
            output = render(["--refresh-plan"], payload)
            scripts = output.split(b"\0", len(self.installers) + 1)
            if (not self.installers or scripts.pop() != b"" or len(scripts) != len(self.installers)
                    or not all(script.strip() for script in scripts)):
                raise UpdateError("invalid_native_installation_plan")
            try:
                plans = [script.decode("utf-8") for script in scripts]
            except UnicodeError as error:
                raise UpdateError("invalid_native_installation_plan") from error
            for plan in plans:
                self.host.sql(plan)
        else:
            # Prior signed readers support only individual selectors.
            for args in self.installers:
                self.host.sql(render(args).decode("utf-8"))

    def verify_process(self, unit, name):
        pid = self.host.command(["systemctl", "show", "--property=MainPID", "--value", unit], timeout=10).decode().strip()
        if unit == "luminovia-webhook.service":
            binary = self.host.source / "deploy/hostinger/finance/luminovia-webhook"
        elif unit == self.WEBSITE_ENQUIRY_UNIT:
            binary = self.host.source / self.WEBSITE_ENQUIRY
        elif unit == self.INVITE_HTTP_UNIT:
            binary = self.host.source / self.PREFIX / "luminovia-worker"
        elif unit == self.DELETIONS_HTTP_UNIT:
            binary = self.host.source / self.PREFIX / "luminovia-worker"
        else:
            binary = self.host.source / self.PREFIX / ("luminovia-" + name)
        if not re.fullmatch(r"[1-9][0-9]*", pid) or not binary.samefile("/proc/" + pid + "/exe"):
            raise UpdateError("native_service_binary_mismatch")
        if self.strict:
            self.strict.process(unit, pid)
        if self.integration_ingress and unit == "luminovia-worker@integration.service":
            self.verify_proxy_sockets("integration", ".company-integration.sock")
        if self.lti_ingress and unit == "luminovia-worker@launch.service":
            self.verify_proxy_sockets("launch", ".learning-lti.sock")
        if self.login_ingress and unit == "luminovia-worker@entry.service":
            self.verify_proxy_sockets("entry", ".human-login.sock")
        if self.documents_ingress and unit == "luminovia-worker@files.service":
            self.verify_proxy_sockets("files", ".documents.sock")
        if self.branding_ingress and unit == "luminovia-worker@platform.service":
            self.verify_proxy_sockets("platform", ".branding.sock")
        if self.invite_ingress and unit == self.INVITE_HTTP_UNIT:
            self.verify_invite_sockets()
        if self.deletions_ingress and unit == self.DELETIONS_HTTP_UNIT:
            self.verify_deletions_sockets()
        if unit == self.WEBSITE_ENQUIRY_UNIT:
            self.verify_website_sockets()
        if unit == NativeOnly.REMOVAL_UNIT:
            # Rust binds only after validating the operator's existing fence
            # and Storage policy. A stale socket alone cannot attest readiness.
            # Never sign a request, consume a permit or compute a new pin.
            try:
                with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as probe:
                    probe.settimeout(2)
                    probe.connect("/run/luminovia-edge/removal/removal.sock")
                    peer = probe.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, struct.calcsize("iII"))
                    if struct.unpack("iII", peer)[0] != int(pid):
                        raise UpdateError("native_removal_not_ready")
            except OSError as error:
                raise UpdateError("native_removal_not_ready") from error

    def start(self):
        self.check_socket()
        self.host.command(["systemctl", "start", *[u for u in self.units if u not in self.timers and u != "luminovia-webhook.service"]], timeout=90)
        deadline = time.monotonic() + 30
        sockets = [self.host.www / ".platform-finance.sock"]
        for family in self.workers:
            directory = Path("/run/luminovia-" + family) if family in ("mail", "webhook") else Path("/run/luminovia-edge") / family
            sockets.append(directory / (family + ".sock"))
        if self.integration_ingress:
            sockets.extend((Path("/run/luminovia-edge/integration/http.sock"), self.host.www / ".company-integration.sock"))
        if self.lti_ingress:
            sockets.extend((Path("/run/luminovia-edge/launch/http.sock"), self.host.www / ".learning-lti.sock"))
        if self.login_ingress:
            sockets.extend((Path("/run/luminovia-edge/entry/http.sock"), self.host.www / ".human-login.sock"))
        if self.documents_ingress:
            sockets.extend((Path("/run/luminovia-edge/files/http.sock"), self.host.www / ".documents.sock"))
        if self.branding_ingress:
            sockets.extend((Path("/run/luminovia-edge/platform/http.sock"), self.host.www / ".branding.sock"))
        if self.invite_ingress:
            sockets.extend((Path("/run/luminovia-invite-http/http.sock"), self.host.www / ".invite-lecturer.sock"))
        if self.deletions_ingress:
            sockets.extend((Path("/run/luminovia-deletions-http/http.sock"), self.host.www / ".deletions.sock"))
        if self.website_ingress:
            sockets.extend((
                Path("/run/luminovia-website-enquiry/http.sock"),
                self.host.www / ".website-enquiry.sock",
            ))
        while time.monotonic() < deadline:
            connection = http.client.HTTPConnection("127.0.0.1", 18765, timeout=2)
            try:
                connection.request("GET", "/health/live")
                response = connection.getresponse()
                if (response.status == 200 and response.read(4) == b"ok\n"
                        and all(p.is_socket() and not p.is_symlink() for p in sockets)):
                    self.verify_process(self.API, "api")
                    for family in self.workers:
                        self.verify_process("luminovia-worker@" + family + ".service", "worker")
                    if self.invite_ingress:
                        self.verify_process(self.INVITE_HTTP_UNIT, "worker")
                    if self.deletions_ingress:
                        self.verify_process(self.DELETIONS_HTTP_UNIT, "worker")
                    if self.website_ingress:
                        self.verify_process(self.WEBSITE_ENQUIRY_UNIT, "website-enquiry")
                    return
            except (OSError, http.client.HTTPException):
                pass
            finally:
                connection.close()
            time.sleep(0.5)
        raise UpdateError("native_process_health_failed")

    def verify_storage_facts(self, tree, facts, *args):
        return self.host.command(self.verifier_command(tree, *args), data=facts.encode(), timeout=25)

    def verifier_command(self, tree, *args):
        # Use only the hash-bound candidate, after validating the release
        # identity. A previously installed verifier may predate this protocol.
        name = self.PREFIX + "luminovia-maintenance"
        verifier = Path(tree) / name
        item = next((item for item in self.binaries if item["path"] == name), None)
        info = verifier.lstat()
        if (not item or not stat.S_ISREG(info.st_mode) or info.st_nlink != 1 or info.st_uid != 0
                or info.st_mode & 0o022 or digest(verifier) != item["sha256"]):
            raise UpdateError("invalid_storage_verifier")
        if not info.st_mode & 0o001:
            verifier.chmod(0o755)
        return [
            "systemd-run", "--wait", "--pipe", "--quiet", "--collect",
            "-p", "DynamicUser=yes", "-p", "PrivateNetwork=yes", "-p", "NoNewPrivileges=yes",
            "-p", "ProtectSystem=strict", "-p", "ProtectHome=yes", "-p", "CapabilityBoundingSet=",
            "-p", "PrivateTmp=yes", "-p", "MemoryMax=128M", "-p", "RuntimeMaxSec=180" if args == ("--fingerprint-preflight",) else "RuntimeMaxSec=15",
            "-p", "InaccessiblePaths=/opt/luminovia-portal/private",
            "-p", "BindReadOnlyPaths=" + str(verifier) + ":/run/luminovia-storage-verifier",
            "/run/luminovia-storage-verifier", *args,
        ]

    def verify_monitor_unit(self, stage):
        facts = self.host.command([
            "systemctl", "show", "--all", "--property=LoadState,NeedDaemonReload,ExecStart",
            "luminovia-deployment-monitor.service",
        ], timeout=10)
        if self.verify_storage_facts(stage, facts.decode("utf-8"), "--verify-monitor-unit") != b"native-monitor-unit-v1\n":
            raise UpdateError("native_monitor_unit_review_required")

    def verify_baseline(self, stage, manifest):
        if manifest["migrations"] or not check_prefix(manifest, ()):
            raise UpdateError("storage_only_requires_migration_free_release")
        inputs = {item["path"] for item in manifest["files"]}
        if MONITOR_SERVICE in inputs and MONITOR_SCRIPT not in inputs:
            self.verify_monitor_unit(stage)
        # Bind the deployed Caddyfile to the candidate API's own registry.
        # Reject missing, unhandled or misrouted calls before any downtime.
        gateway = (Path(stage) / "deploy/hostinger/Caddyfile").read_text(encoding="utf-8")
        if not gateway or len(gateway) > 512 * 1024:
            raise UpdateError("invalid_native_gateway")
        result = self.verify_storage_facts(stage, gateway, "--verify-storage-routes")
        if result.strip() != b"native-ingress-v1":
            raise UpdateError("native_gateway_route_mismatch")
        if self.strict and self.strict.no_edge:
            envoy = Path(stage) / "deploy/hostinger/selfhost/envoy"
            clusters = (envoy / "cds.yaml").read_text(encoding="utf-8")
            native = self.verify_storage_facts(stage, clusters, "--render-native-clusters")
            if not native or native != (envoy / "cds.native.yaml").read_bytes():
                raise UpdateError("native_cluster_mismatch")
            if self.native_relay:
                compose = (envoy.parent / "compose.yml").read_text(encoding="utf-8")
                if len(compose) > 512 * 1024:
                    raise UpdateError("invalid_native_compose")
                if self.native_compose:
                    expected = "native-compose-v1 {} {}".format(
                        digest(envoy.parent / "compose.native.yml"),
                        digest(envoy.parent.parent / "finance/native-mail-admin.yml"))
                    if self.verify_storage_facts(stage, compose, "--verify-native-compose").strip() != expected.encode():
                        raise UpdateError("native_compose_mismatch")
                elif self.verify_storage_facts(stage, compose, "--verify-native-relay").strip() != b"native-relay-v1":
                    raise UpdateError("native_relay_mismatch")
        # Storage-only upgrades neither parse nor execute historic SQL. Read
        # signed source bytes as data and hash one record at a time in Rust.
        query = self.verify_storage_facts(stage, "", "--emit-storage-history")
        if not isinstance(query, bytes) or hashlib.sha256(query).hexdigest() != STORAGE_HISTORY_QUERY_SHA256:
            raise UpdateError("unverified_storage_history_query")
        # Keep the transaction profile independent of the candidate. A single
        # input file (-f -) makes psql apply --single-transaction to stdin.
        facts = self.host.command([
            "docker", "exec", "-i", "-e",
            "PGOPTIONS=-c default_transaction_read_only=on -c search_path=pg_catalog -c statement_timeout=10000",
            DB, "psql", "-U", "postgres", "-d", "postgres", "-X", "-qAt",
            "-v", "ON_ERROR_STOP=1", "--single-transaction", "-f", "-",
        ], data=query).decode("utf-8").strip()
        if not facts or len(facts) > 64 * 1024 * 1024:
            raise UpdateError("storage_history_missing")
        result = self.verify_storage_facts(stage, facts, "--verify-storage-history")
        if result.strip() != b"storage-d9d0bed6-v1":
            raise UpdateError("installed_migration_prefix_mismatch")

    def verify_schedules(self):
        if not self.strict or not self.strict.storage_only:
            return
        # Collect catalog facts including the Auth hook definition. No user data
        # or pg_cron commands are returned to the updater.
        # Probe the same read-only identity scope the reservation handler
        # actually sees. Use validated deployment fields only, never HTTP data.
        if (not re.fullmatch(r"[a-z][a-z0-9_]{0,62}", self.identity_login)
                or not re.fullmatch(r"[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}", self.strict.installation)):
            raise UpdateError("invalid_native_identity_scope")
        query = self.verify_storage_facts(self.verification_stage, "", "--emit-schedule-facts")
        if not isinstance(query, bytes) or hashlib.sha256(query).hexdigest() != SCHEDULE_QUERY_SHA256:
            raise UpdateError("unverified_schedule_query")
        # psql quotes the login as an identifier and the installation as a value.
        # All checks, including the restricted identity, share one snapshot.
        facts = self.host.command([
            "docker", "exec", "-i", "-e",
            "PGOPTIONS=-c default_transaction_read_only=on -c default_transaction_isolation=serializable "
            "-c search_path=pg_catalog -c statement_timeout=5000",
            DB, "psql", "-U", "supabase_admin", "-d", "postgres", "-X", "-qAt",
            "-v", "ON_ERROR_STOP=1", "-v", "identity_login=" + self.identity_login,
            "-v", "installation=" + self.strict.installation, "--single-transaction", "-f", "-",
        ], data=query)
        if not facts or len(facts) > 8192:
            raise UpdateError("native_schedule_state_missing")
        # This version requires the actual definition, not an asserted digest.
        result = self.verify_storage_facts(self.verification_stage, facts.decode("utf-8"),
                                           "--verify-schedule-sources", self.strict.installation)
        if result.strip() != b"native-schedules-v3":
            raise UpdateError("native_schedule_conflict")

    def resume(self):
        self.check_socket()
        self.verify_schedules()
        if self.integration_ingress:
            self.verify_process("luminovia-worker@integration.service", "worker")
        if self.lti_ingress:
            self.verify_process("luminovia-worker@launch.service", "worker")
        if self.documents_ingress:
            self.verify_process("luminovia-worker@files.service", "worker")
        if self.branding_ingress:
            self.verify_process("luminovia-worker@platform.service", "worker")
        if self.login_ingress:
            self.verify_process("luminovia-worker@entry.service", "worker")
        if self.invite_ingress:
            self.verify_process(self.INVITE_HTTP_UNIT, "worker")
        if self.deletions_ingress:
            self.verify_process(self.DELETIONS_HTTP_UNIT, "worker")
        if self.website_ingress:
            self.verify_process(self.WEBSITE_ENQUIRY_UNIT, "website-enquiry")
        if "removal" in self.workers:
            # Also validate the restored stack on a fenced rollback. Never
            # replay, finish or transfer a pending receipt during an update.
            self.verify_process(NativeOnly.REMOVAL_UNIT, "worker")
            self.strict.running()
        if self.deliveries:
            self.strict.unchanged()
        if "webhook" in self.deliveries:
            self.host.command(["systemctl", "start", "luminovia-webhook.service"], timeout=30)
            self.verify_process("luminovia-webhook.service", "webhook")
        if self.timers:
            self.host.command(["systemctl", "start", *self.timers], timeout=30)
        self.require_active()


class DatabaseProbes:
    """Bind the two read-only queries to the verified storage release."""
    def __init__(self, release):
        self.release = release
        batch = self.verify("", "--emit-database-probes")
        if not isinstance(batch, bytes) or hashlib.sha256(batch).hexdigest() != DATABASE_PROBES_SHA256:
            raise UpdateError("unverified_database_probes")
        self.size, self.inventory = batch.decode("ascii").splitlines()

    def verify(self, facts, command):
        return self.release.verify_storage_facts(self.release.verification_stage, facts, command)

    def changes(self, sql):
        facts = sql(self.inventory, user="supabase_admin")
        names = json.loads(self.verify(facts, "--check-database-collations"))
        if (not isinstance(names, list) or len(names) > 4096
                or any(not isinstance(name, str) or not re.fullmatch(r"[a-zA-Z0-9_-]{1,63}", name) for name in names)
                or len(set(names)) != len(names)):
            raise UpdateError("invalid_database_inventory")
        return names


# Own only state, processes and source under the explicit installation root; mutate them under maintenance locking.
class Updater:
    # Bind instance paths and private operational files to the supplied installation root.
    def __init__(self, root=Path("/opt/luminovia-portal")):
        self.root = Path(root).absolute()
        self.private = self.root / "private"
        self.control = self.private / "updates"
        self.source = self.root / "source"
        self.www = self.root / "www"
        self.state_file = self.control / "state.json"
        self.state = json.loads(self.state_file.read_text()) if self.state_file.exists() else {}
        self.opener = urllib.request.build_opener(SafeRedirect())
        self.maintenance = self.www / "maintenance.enabled"
        self.database_probes = None
        self.checkpoint_pin = None
        self._queries = None
        self.native_only = None
        self.verify_relay = False

    # Run the supplied process without a shell and preserve a real failure status.
    def command(self, arguments, *, data=None, output=None, timeout=300):
        try:
            result = subprocess.run(arguments, input=data, stdout=output if output is not None else subprocess.PIPE, stderr=subprocess.PIPE, check=True, timeout=timeout)
            return b"" if output is not None else result.stdout
        except (subprocess.SubprocessError, OSError) as error:
            raise UpdateError("subprocess_" + Path(arguments[0]).name + "_failed") from error

    # Run SQL through the known database container with ON_ERROR_STOP, not an arbitrary remote connection.
    def sql(self, source, *, database="postgres", user="postgres"):
        return self.command(["docker", "exec", "-i", DB, "psql", "-U", user, "-d", database, "-X", "-qAt", "-v", "ON_ERROR_STOP=1"], data=source.encode()).decode().strip()

    @staticmethod
    def native_compose_tree(tree):
        # Staging, installed source and rollback can have different profiles.
        # Derive each invocation from its own tree, never from the pending release.
        path = Path(tree) / NativeRelease.PREFIX / "build.json"
        if not os.path.lexists(path):
            return False
        if path.is_symlink() or not path.is_file() or path.stat().st_size > 16384:
            raise UpdateError("invalid_native_compose_identity")
        try:
            build = json.loads(path.read_bytes())
        except (ValueError, UnicodeError) as error:
            raise UpdateError("invalid_native_compose_identity") from error
        if not isinstance(build, dict) or type(build.get("schemaVersion")) is not int:
            raise UpdateError("invalid_native_compose_identity")
        if build["schemaVersion"] in (1, 2, 3, 4) and "composeOwner" not in build:
            return False
        if build["schemaVersion"] != 5 or build.get("composeOwner") != "native-compose-v1":
            raise UpdateError("invalid_native_compose_identity")
        return True

    # Render/start only the known web/backend projects using their private environment files.
    def compose(self, kind, arguments, *, tree=None, base_database=False):
        tree = Path(tree or self.source)
        directory = tree / "deploy/hostinger" / ("selfhost" if kind == "backend" else "")
        env = self.private / ("selfhost.env" if kind == "backend" else "web.env")
        configs = ["-f", str(directory / "compose.yml")]
        if kind == "backend" and env.is_file():
            config = read_environment(env)
            edge_free = self.native_compose_tree(tree)
            if edge_free and not (self.native_only and self.native_only.no_edge and self.native_only.all_edge_handlers_native):
                raise UpdateError("native_compose_handoff_required")
            if not edge_free and config.get("PORTAL_RUST_RUNTIME") == "1" and (
                config.get("PORTAL_RUST_EDGE_USERS") == "1"
                or any(config.get("PORTAL_RUST_" + family.upper() + "_WORKER") == "1" for family in NativeRelease.EDGE)
            ):
                configs.extend(["-f", str(directory.parent / "finance/native-compose.yml")])
            if RemovalAccounts.enabled(config):
                configs.extend(["-f", str(directory.parent / "finance/native-removal-auth.yml")])
            if NativeRelease.mail_relay(config):
                configs.extend(["-f", str(directory.parent / "finance/native-mail.yml")])
                if config.get(NativeOnly.MAIL_ADMIN) == "1":
                    configs.extend(["-f", str(directory.parent / "finance/native-mail-admin.yml")])
            if self.native_only and self.native_only.no_edge:
                configs.extend(["-f", str(directory / "compose.native.yml")])
                # Inspect the inactive service too for image and credential checks.
                if not edge_free and arguments[0] == "config":
                    configs.extend(["--profile", "deno"])
            if NativeRelease.database_socket(config) and not base_database:
                configs.extend(["-f", str(directory.parent / "finance/native-database.yml")])
        return self.command(["docker", "compose", "--project-directory", str(directory), "--env-file", str(env), *configs, *arguments], timeout=600)

    def detach_removal_auth(self):
        # The namespace belongs to GoTrue. Detach before replacing its
        # container, including when reverting a partially started candidate.
        if self.native_only and self.native_only.accounts:
            self.compose("backend", ["rm", "--force", "--stop", RemovalAccounts.SERVICE])

    def writers(self):
        if self.native_only and self.native_only.no_edge:
            return [service for service in WRITERS if service != "functions"]
        return WRITERS

    def start_writers(self):
        # Wait for the new GoTrue namespace before attaching the bridge.
        # The maintenance fence stays in place through both health checks.
        start = ["up", "-d", "--wait", "--force-recreate", "--no-deps"]
        self.compose("backend", [*start, *self.mail_relay(), *self.writers()])
        if self.native_only and self.native_only.accounts:
            self.compose("backend", [*start, RemovalAccounts.SERVICE])

    def mail_relay(self, tree=None):
        """Read the optional stateless relay from trusted Compose source."""
        path = Path(tree or self.source) / "deploy/hostinger/selfhost/compose.yml"
        return ["mail-relay"] if path.is_file() and re.search(r"(?m)^  mail-relay:\s*$", path.read_text()) else []

    # Pull runtime images before mutation; only this early failure qualifies for a network retry.
    def pull_runtime_images(self, tree):
        # Configuration/manifest validation happens separately before this narrow
        # wrapper. No stop, backup, file promotion or data mutation belongs here.
        try:
            self.compose("backend", ["pull", "--quiet"], tree=tree)
            self.compose("web", ["pull", "--quiet"], tree=tree)
        except UpdateError as error:
            raise RuntimeImagePullError("runtime_image_pull_failed") from error

    # Read bounded GitHub JSON; treat only an explicitly allowed 404 as a missing release.
    def api(self, path, *, missing_ok=False):
        request = urllib.request.Request(API + path, headers={"Accept": "application/vnd.github+json", "User-Agent": "Luminovia-Development-Updater/1", "X-GitHub-Api-Version": "2026-03-10"})
        try:
            with self.opener.open(request, timeout=20) as response:
                data = response.read(2 * 1024 * 1024 + 1)
                if len(data) > 2 * 1024 * 1024:
                    raise UpdateError("github_response_too_large")
                return json.loads(data)
        except UpdateError:
            raise
        except urllib.error.HTTPError as error:
            if missing_ok and error.code == 404:
                return None
            raise UpdateError("github_request_failed") from error
        except (OSError, ValueError, urllib.error.URLError) as error:
            raise UpdateError("github_request_failed") from error

    # Resolve the current branch independently of release listing order.
    def main_commit(self):
        branch = self.api("/branches/main")
        record = branch.get("commit") if isinstance(branch, dict) else None
        commit = record.get("sha") if isinstance(record, dict) else None
        if not isinstance(commit, str) or not SHA.fullmatch(commit):
            raise UpdateError("invalid_github_main_response")
        return commit

    # The publisher attests acceptance. The updater independently verifies
    # exact Git and package identity before installing an immutable release.
    def candidate(self):
        commit = self.main_commit()
        if commit == self.state.get("currentCommit"):
            return {"status": "current", "commit": commit}
        if commit == self.state.get("failedCommit"):
            return {"status": "failed_release_suppressed", "commit": commit}
        # Three API calls only for a new release; normal polls use one.
        return self.release_for_commit(commit) or {"status": "waiting_for_main_release", "commit": commit}

    def release_for_commit(self, commit, *, require_prerelease=False):
        if not isinstance(commit, str) or not SHA.fullmatch(commit):
            raise UpdateError("invalid_release_commit")
        tag_name = CMS_RELEASE_PREFIX + commit
        release = self.api("/releases/tags/" + tag_name, missing_ok=True)
        if release is None or isinstance(release, dict) and release.get("draft"):
            return None
        if not isinstance(release, dict) or release.get("tag_name") != tag_name:
            raise UpdateError("release_tag_identity_mismatch")
        if release.get("immutable") is not True:
            raise UpdateError("automatic_release_must_be_immutable")
        if require_prerelease and (release.get("prerelease") is not True or release.get("draft") is not False):
            raise UpdateError("forward_recovery_requires_release_prerelease")
        tag = self.api("/git/ref/tags/" + release["tag_name"])
        if tag.get("object", {}).get("type") != "commit" or tag.get("object", {}).get("sha") != commit:
            raise UpdateError("release_tag_commit_mismatch")
        assets = {}
        prefix = "https://github.com/" + REPOSITORY + "/releases/download/" + release["tag_name"] + "/"
        for name in ("cms-release.tar.gz", "cms-release.json"):
            matches = [item for item in release.get("assets", []) if item.get("name") == name and item.get("state") == "uploaded"]
            if len(matches) != 1 or matches[0].get("browser_download_url") != prefix + name:
                raise UpdateError("missing_or_unsafe_release_asset")
            assets[name] = matches[0]["browser_download_url"]
        return {"status": "candidate", "commit": commit, "assets": assets}

    # Download to an exclusive private file within the size limit; do not overwrite existing files.
    def download(self, url, path, limit):
        request = urllib.request.Request(url, headers={"User-Agent": "Luminovia-Development-Updater/1"})
        descriptor = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        try:
            with os.fdopen(descriptor, "wb") as output, self.opener.open(request, timeout=60) as response:
                count = 0
                for chunk in iter(lambda: response.read(1024 * 1024), b""):
                    count += len(chunk)
                    if count > limit:
                        raise UpdateError("release_download_too_large")
                    output.write(chunk)
        except UpdateError:
            raise
        except (OSError, urllib.error.URLError, http.client.HTTPException) as error:
            raise UpdateError("release_download_failed") from error

    # Record bounded exponential retry timing without permanently suppressing a transiently failed candidate.
    def defer_network_retry(self, code, commit=None):
        attempts = min(int(self.state.get("networkRetryAttempts", 0)) + 1, 10)
        deadline = dt.datetime.now(dt.timezone.utc) + dt.timedelta(seconds=min(3600, 300 * 2 ** (attempts - 1)))
        if commit and self.state.get("failedCommit") == commit:
            self.state["failedCommit"] = None
        self.state.update({"status": "waiting_for_network_retry", "networkRetryAttempts": attempts, "nextNetworkRetryAt": deadline.isoformat(), "lastTransientFailureCode": code, "lastTransientFailureAt": now()})
        atomic_json(self.state_file, self.state)
        return {"status": "waiting_for_network_retry", "commit": commit, "retryAt": deadline.isoformat()}

    # Match the public build URL and publishable-key digest to this instance's configuration.
    def verify_public_build(self, manifest):
        env = read_environment(self.private / "selfhost.env", unique=("PORTAL_RUST_CHECKPOINT_SHA256", "PORTAL_RUST_DB_GUARD_SHA256", "PORTAL_RUST_REMOVAL_", *NativeOnly.INGRESS, *NativeOnly.DELIVERY_FLAGS))
        expected = env.get("SUPABASE_PUBLISHABLE_KEY", "")
        url = env.get("SUPABASE_PUBLIC_URL", "")
        if not expected.startswith("sb_publishable_") or not url.startswith("https://"):
            raise UpdateError("invalid_instance_public_configuration")
        build = manifest["publicBuild"]
        if build.get("apiUrl") != url or build["publishableKeySha256"] != hashlib.sha256(expected.encode()).hexdigest():
            raise UpdateError("release_public_configuration_mismatch")
        return env

    @property
    def updater_queries(self):
        if self._queries is None:
            self._queries = installed_queries(self.source)
        return self._queries

    # Read actual stored migration source, not merely version numbers.
    def current_history(self):
        # Both release writers persist one source per version. Avoid discarding
        # additional statements or silently coalescing duplicate versions.
        return Updater.parse_history(self.sql(self.updater_queries["history"]))

    @staticmethod
    def parse_history(raw):
        history = {}
        try:
            for line in raw.split("\n") if raw else ():
                row = json.loads(line)
                version, sources = row["version"], row["statements"]
                if (not isinstance(version, str) or not re.fullmatch(r"[0-9]{14}", version)
                        or version in history or len(history) >= 4096
                        or not isinstance(sources, list) or len(sources) != 1
                        or not isinstance(sources[0], str)):
                    raise ValueError()
                history[version] = sources[0]
        except (ValueError, KeyError, TypeError) as error:
            raise UpdateError("invalid_installed_migration_history") from error
        return history

    # Preserve released source byte-for-byte and accept only compatible forward migrations.
    def migration_inventory(self, tree, manifest, applied, *, operator_reviewed=False):
        """Review can permit exact new SQL, never reorder or rewrite history."""
        candidates = {item["version"]: item for item in manifest["migrations"]}
        prefix = {}
        if check_prefix(manifest, candidates):
            prefix = {v: source for v, source in applied.items() if v <= KVM_PREFIX["through"]}
            if len(prefix) != KVM_PREFIX["count"] or canonical_digest(history_inventory(prefix)) != KVM_PREFIX["sha256"]:
                raise UpdateError("installed_migration_prefix_mismatch")
        if set(applied) - set(candidates) - set(prefix):
            raise UpdateError("release_would_remove_applied_migration")
        pending = []
        for version in sorted(candidates):
            item = candidates[version]
            # Do not translate CRLF: history and the approved digest bind bytes.
            source = (Path(tree) / item["path"]).read_bytes().decode("utf-8")
            if version in applied:
                if source != applied[version]:
                    raise UpdateError("applied_migration_source_drift")
            else:
                if applied and version <= max(applied):
                    raise UpdateError("out_of_order_migration")
                if operator_reviewed:
                    reviewed_transaction(source)
                else:
                    compatible_migration(source)
                pending.append((version, Path(item["path"]).name[15:-4], source))
        return pending

    def plan_migrations(self, tree, manifest):
        return self.migration_inventory(tree, manifest, self.current_history())

    def reviewed_pending_inventory(self, tree, manifest, history):
        """Report each pending source and why normal unattended policy rejects it."""
        pending = self.migration_inventory(tree, manifest, history, operator_reviewed=True)
        by_version = {item["version"]: item for item in manifest["migrations"]}
        result = []
        for version, _name, source in pending:
            reason = None
            try:
                compatible_migration(source)
            except UpdateError as error:
                if str(error) != "migration_requires_operator_review":
                    raise
                reason = str(error)
            result.append({"version": version, "path": by_version[version]["path"], "sha256": hashlib.sha256(source.encode()).hexdigest(), "reviewRequired": reason is not None, "reviewReason": reason})
        return pending, result

    def make_reviewed_migration_plan(self, archive, manifest, *, history=None, installed_commit=None, ttl_seconds=3600):
        """Read verified bytes/history; never alter running services or data."""
        validate_manifest(manifest)
        if isinstance(ttl_seconds, bool) or not isinstance(ttl_seconds, int) or not 60 <= ttl_seconds <= REVIEWED_PLAN_MAX_TTL:
            raise UpdateError("invalid_reviewed_plan_ttl")
        installed_commit = installed_commit if installed_commit is not None else self.state.get("currentCommit")
        if not SHA.fullmatch(str(installed_commit or "")) or installed_commit == manifest["commit"]:
            raise UpdateError("reviewed_plan_requires_distinct_installed_commit")
        history = self.current_history() if history is None else history
        applied = history_inventory(history)
        with tempfile.TemporaryDirectory(prefix="luminovia-reviewed-plan-") as directory:
            unpack_verified(archive, manifest, directory)
            _pending, inventory = self.reviewed_pending_inventory(directory, manifest, history)
        if not inventory:
            raise UpdateError("reviewed_plan_requires_pending_migrations")
        stamp = dt.datetime.now(dt.timezone.utc)
        return {"format": REVIEWED_PLAN_FORMAT, "id": str(uuid.uuid4()), "root": str(self.root), "repository": REPOSITORY, "branch": BRANCH,
                "fromCommit": installed_commit, "targetCommit": manifest["commit"], "manifestSha256": canonical_digest(manifest), "archiveSha256": manifest["archiveSha256"],
                "applied": applied, "historySha256": canonical_digest(applied), "pending": inventory,
                "createdAt": stamp.isoformat(), "expiresAt": (stamp + dt.timedelta(seconds=ttl_seconds)).isoformat()}

    def checked_reviewed_plan_path(self, path):
        """Require a direct private root-owned file, with no writable ancestors."""
        path = Path(path).absolute()
        directory = self.control / "reviewed-migrations"
        if path.parent != directory or not re.fullmatch(r"[a-zA-Z0-9_-][a-zA-Z0-9_.-]{0,150}\.json", path.name):
            raise UpdateError("reviewed_plan_requires_private_updates_directory")
        for parent in (directory, self.control, self.private, self.root):
            info = parent.lstat()
            if not stat.S_ISDIR(info.st_mode) or info.st_uid != REVIEWED_ROOT_UID or info.st_mode & 0o022:
                raise UpdateError("unsafe_reviewed_plan_directory")
        return path

    def write_reviewed_migration_plan(self, path, plan):
        """Create a reviewable file exclusively; never replace an existing grant."""
        private_directory(self.control / "reviewed-migrations")
        path = self.checked_reviewed_plan_path(path)
        try:
            descriptor = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
        except OSError as error:
            raise UpdateError("reviewed_plan_output_already_exists_or_unsafe") from error
        with os.fdopen(descriptor, "w", encoding="utf8") as stream:
            os.fchmod(stream.fileno(), 0o600)
            json.dump(plan, stream, sort_keys=True, indent=2, allow_nan=False)
            stream.write("\n")
            stream.flush()
            os.fsync(stream.fileno())
        fsync_directory(path.parent)
        fsync_directory(self.control)
        return canonical_digest(plan)

    def read_reviewed_migration_plan(self, path):
        """Reject links, permissive modes, duplicate fields, expired/replayed grants."""
        try:
            path = self.checked_reviewed_plan_path(path)
            descriptor = os.open(path, os.O_RDONLY | os.O_NOFOLLOW)
            with os.fdopen(descriptor, "r", encoding="utf8") as stream:
                info = os.fstat(stream.fileno())
                if not stat.S_ISREG(info.st_mode) or stat.S_IMODE(info.st_mode) != 0o600 or info.st_uid != REVIEWED_ROOT_UID or info.st_nlink != 1 or not 1 <= info.st_size <= 2 * 1024 * 1024:
                    raise UpdateError("unsafe_reviewed_plan_file")

                def unique_object(pairs):
                    result = {}
                    for key, value in pairs:
                        if key in result:
                            raise ValueError("duplicate key")
                        result[key] = value
                    return result

                def finite_constant(_value):
                    raise ValueError("nonfinite value")

                plan = json.loads(stream.read(2 * 1024 * 1024 + 1), object_pairs_hook=unique_object, parse_constant=finite_constant)
        except (OSError, ValueError, UnicodeError) as error:
            raise UpdateError("unsafe_or_invalid_reviewed_plan") from error
        fields = {"format", "id", "root", "repository", "branch", "fromCommit", "targetCommit", "manifestSha256", "archiveSha256", "applied", "historySha256", "pending", "createdAt", "expiresAt"}
        try:
            if not isinstance(plan, dict) or set(plan) != fields or plan["format"] != REVIEWED_PLAN_FORMAT or str(uuid.UUID(plan["id"])) != plan["id"]:
                raise ValueError()
        except (ValueError, TypeError, AttributeError) as error:
            raise UpdateError("invalid_reviewed_plan_format") from error
        validate_reviewed_plan_time(plan)
        consumed = self.control / "reviewed-migrations" / "used" / (plan["id"] + ".json")
        if consumed.exists() or consumed.is_symlink():
            raise UpdateError("reviewed_plan_already_consumed")
        return plan

    def validate_reviewed_migration_plan(self, path, tree, manifest):
        """Rebind the file to this live instance and the entire verified release."""
        plan = self.read_reviewed_migration_plan(path)
        if plan["root"] != str(self.root) or plan["repository"] != REPOSITORY or plan["branch"] != BRANCH:
            raise UpdateError("reviewed_plan_target_instance_mismatch")
        if plan["fromCommit"] != self.state.get("currentCommit") or not SHA.fullmatch(str(plan["fromCommit"])) or plan["targetCommit"] != manifest["commit"]:
            raise UpdateError("reviewed_plan_commit_mismatch")
        if plan["manifestSha256"] != canonical_digest(manifest) or plan["archiveSha256"] != manifest["archiveSha256"]:
            raise UpdateError("reviewed_plan_manifest_mismatch")
        history = self.current_history()
        applied = history_inventory(history)
        pending, inventory = self.reviewed_pending_inventory(tree, manifest, history)
        if plan["applied"] != applied or plan["historySha256"] != canonical_digest(applied):
            raise UpdateError("reviewed_plan_history_drift")
        if not inventory or plan["pending"] != inventory:
            raise UpdateError("reviewed_plan_pending_mismatch")
        return plan, pending

    def consume_reviewed_migration_plan(self, plan):
        """Durably reserve the UUID before mutation, even if physical rollback runs."""
        directory = self.control / "reviewed-migrations" / "used"
        private_directory(directory)
        path = directory / (plan["id"] + ".json")
        value = {"format": "luminovia-consumed-migration-plan-v1", "id": plan["id"], "planSha256": canonical_digest(plan), "fromCommit": plan["fromCommit"], "targetCommit": plan["targetCommit"], "manifestSha256": plan["manifestSha256"], "historySha256": plan["historySha256"], "consumedAt": now()}
        try:
            # A slow last release check must not extend approval lifetime. Only
            # the exclusive local reservation follows this check, no network.
            validate_reviewed_plan_time(plan)
            descriptor = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
        except OSError as error:
            raise UpdateError("reviewed_plan_already_consumed_or_unsafe") from error
        with os.fdopen(descriptor, "w", encoding="utf8") as stream:
            os.fchmod(stream.fileno(), 0o600)
            json.dump(value, stream, sort_keys=True, indent=2)
            stream.write("\n")
            stream.flush()
            os.fsync(stream.fileno())
        # Persist both the record and the `used` directory's parent entry before
        # any SQL. Physical rollback only swaps data mounts, never these files.
        fsync_directory(directory)
        fsync_directory(directory.parent)
        fsync_directory(self.control)
        self.state["lastReviewedMigrationPlan"] = value
        atomic_json(self.state_file, self.state)

    def require_fresh_complete_backup(self, tree):
        """Require the separate encrypted recovery set before entering downtime."""
        path = Path(tree) / "deploy/hostinger/backups/complete_backup.py"
        if not path.is_file() or path.is_symlink():
            raise UpdateError("missing_verified_complete_backup_helper")
        spec = importlib.util.spec_from_file_location("luminovia_reviewed_backup_" + digest(path), path)
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        if not module.CompleteBackup(root=self.root).fresh(max_age_hours=26):
            raise UpdateError("reviewed_migration_requires_fresh_complete_backup")

    def verify_reviewed_release_identity(self, manifest):
        """Local bytes must equal the immutable, green, current-main release."""
        candidate = self.candidate()
        if candidate.get("status") != "candidate" or candidate.get("commit") != manifest["commit"]:
            raise UpdateError("reviewed_release_requires_eligible_current_main")
        self.verify_published_manifest(manifest, candidate)

    def verify_forward_retry_identity(self, manifest):
        # A fenced retry recovers an already activated release after user writes.
        # Confirm its original release directly if main has since moved.
        release = self.release_for_commit(manifest["commit"], require_prerelease=True)
        if release is None:
            raise UpdateError("forward_recovery_requires_published_failed_release")
        self.verify_published_manifest(manifest, release)

    def verify_published_manifest(self, manifest, release):
        # The validated published manifest also binds the local archive hash and size.
        private_directory(self.control / "downloads")
        with tempfile.TemporaryDirectory(prefix="reviewed-identity-", dir=self.control / "downloads") as directory:
            path = Path(directory) / "manifest.json"
            self.download(release["assets"]["cms-release.json"], path, 4 * 1024 * 1024)
            try:
                published = json.loads(path.read_text(encoding="utf8"))
                validate_manifest(published)
            except (ValueError, UnicodeError) as error:
                raise UpdateError("invalid_reviewed_published_manifest") from error
            if canonical_digest(published) != canonical_digest(manifest):
                raise UpdateError("reviewed_local_manifest_differs_from_release")

    @contextlib.contextmanager
    def reviewed_host_lock(self):
        """Use the same host lock as backup/OS/systemd, retaining inherited locks."""
        descriptor = None
        inherited = False
        try:
            if MAINTENANCE_LOCK.parent.is_symlink() or not MAINTENANCE_LOCK.parent.is_dir():
                raise UpdateError("unsafe_maintenance_lock_directory")
            descriptor = os.open(MAINTENANCE_LOCK, os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW, 0o600)
            info = os.fstat(descriptor)
            if not stat.S_ISREG(info.st_mode) or info.st_uid != REVIEWED_ROOT_UID or info.st_mode & 0o022 or info.st_nlink != 1:
                raise UpdateError("unsafe_maintenance_lock")
            for raw in os.listdir("/proc/self/fd"):
                try:
                    other = int(raw)
                    if other == descriptor:
                        continue
                    candidate = os.fstat(other)
                    if (candidate.st_dev, candidate.st_ino) == (info.st_dev, info.st_ino):
                        details = Path("/proc/self/fdinfo") / raw
                        held = details.read_text(encoding="ascii")
                        if not any(line.startswith("lock:") and "FLOCK" in line and "WRITE" in line for line in held.splitlines()):
                            continue
                        fcntl.flock(other, fcntl.LOCK_EX | fcntl.LOCK_NB)
                        inherited = True
                        break
                except (OSError, ValueError):
                    continue
            if not inherited:
                try:
                    fcntl.flock(descriptor, fcntl.LOCK_EX | fcntl.LOCK_NB)
                except BlockingIOError as error:
                    raise UpdateError("another_host_maintenance_running") from error
            self._reviewed_global_lock_held = True
            yield
        finally:
            self._reviewed_global_lock_held = False
            if descriptor is not None:
                os.close(descriptor)

    # Read actual images from rendered Compose configuration and require immutable digests.
    def rendered_images(self, tree):
        images = {}
        for kind in ("backend", "web"):
            configuration = json.loads(self.compose(kind, ["config", "--format", "json"], tree=tree))
            if self.native_only:
                self.native_only.rendered(tree, kind, configuration, edge_free=self.native_compose_tree(tree))
            elif kind == "backend":
                functions = configuration.get("services", {}).get("functions", {}).get("environment", {})
                NativeOnly.require(functions.get("PORTAL_RUST_REMOVAL_WORKER", "0") == "0")
                RemovalAccounts.disabled(configuration.get("services", {}))
            elif kind == "web":
                flag = configuration.get("services", {}).get("web", {}).get("environment", {}).get("PORTAL_RUST_NATIVE_ONLY", "0")
                NativeOnly.require(flag == "0")
            if kind == "backend" and self.verify_relay and Path(tree) != self.source:
                relay = configuration.get("services", {}).get("mail-relay", {})
                executable = "/app/luminovia-worker"
                binds = [v for v in relay.get("volumes", []) if v.get("target") == executable]
                NativeOnly.require(
                    relay.get("entrypoint") == [executable] and relay.get("command") == ["--mail-relay"]
                    and relay.get("healthcheck", {}).get("test") == ["CMD", executable, "--mail-relay-health"]
                    and relay.get("network_mode") == "service:auth" and relay.get("read_only") is True
                    and len(binds) == 1 and binds[0].get("read_only") is True and binds[0].get("type") == "bind"
                    and Path(binds[0]["source"]).resolve() == (Path(tree) / NativeRelease.PREFIX / "luminovia-worker").resolve()
                )
            for service, settings in configuration.get("services", {}).items():
                image = settings.get("image", "")
                if not IMAGE.fullmatch(image) or service in images:
                    raise UpdateError("runtime_images_must_be_immutable")
                images[service] = image
        return images

    # Match rendered images to the release contract; keep PostgreSQL major upgrades outside automatic deployment.
    def verify_runtime(self, tree, manifest, *, native=None):
        images = self.rendered_images(tree)
        runtime = manifest["runtime"]
        declared = {item["service"]: item["image"] for item in runtime["images"]}
        accounts = bool(self.native_only and self.native_only.accounts)
        expected = declared.copy()
        if accounts:
            # The host independently binds the optional service to the reviewed image.
            NativeOnly.require(RemovalAccounts.SERVICE not in declared and "api-gw" in declared)
            expected[RemovalAccounts.SERVICE] = declared["api-gw"]
        if images != expected:
            raise UpdateError("runtime_image_manifest_mismatch")
        if not re.fullmatch(r"supabase/postgres:17\.[^@]+@sha256:[a-f0-9]{64}", images.get("db", "")):
            raise UpdateError("postgres_major_requires_manual_migration")
        current = self.rendered_images(self.source)
        reviewed = runtime.get("reviewed") is True
        if images != current and not reviewed:
            raise UpdateError("runtime_change_requires_reviewed_bundle")
        if not (self.native_only and self.native_only.storage_only):
            return images != current, images["db"] != current.get("db")

        # Only send immutable public image references. Compose configuration
        # can contain secrets and must never cross the sandbox boundary.
        if not native:
            raise UpdateError("invalid_storage_verifier")
        payload = json.dumps({
            "declared": list(declared.items()), "candidate": list(images.items()),
            "installed": list(current.items()), "reviewed": reviewed,
            "removal_accounts": accounts,
        }, separators=(",", ":"))
        if len(payload) > 1024 * 1024:
            raise UpdateError("invalid_runtime_image_inventory")
        result = native.verify_storage_facts(tree, payload, "--plan-runtime-images")
        plan = re.fullmatch(rb"runtime-images-v1 ([01]) ([01]) ([a-z0-9,-]*)\n", result)
        if not plan:
            raise UpdateError("invalid_native_runtime_plan")
        changed, database = plan[1] == b"1", plan[2] == b"1"
        services = plan[3].decode("ascii").split(",") if plan[3] else []
        # Never use candidate-provided names as command arguments. Require
        # exact coverage of additions, replacements AND removals, so neither
        # a full restart nor the database preflight can be silently skipped.
        delta = sorted(name for name in current.keys() | images.keys()
                       if current.get(name) != images.get(name))
        if services != delta or changed != bool(delta) or database != ("db" in delta):
            raise UpdateError("inconsistent_native_runtime_plan")
        self.changed_image_services = services
        return changed, database

    def direct_edge_modules(self, stage, native):
        if not (self.native_only and self.native_only.storage_only):
            return frozenset()
        if not native:
            raise UpdateError("invalid_storage_verifier")
        flags = [name for name in EDGE_GROUP_DIGESTS if getattr(self.native_only, name)]
        # Delivery groups are requested only after inventory() and delivery_units()
        # have verified the handoff. Older signed candidates understand Edge only.
        delivery = {}
        modules = set()
        if native.delivery_only:
            delivery["delivery"] = LEGACY_DELIVERY_FILES
            if native.native_relay:
                delivery["relay"] = LEGACY_RELAY_INPUTS
            if native.delivery_plan:
                flags.extend(delivery)
            else:
                for paths in delivery.values():
                    modules.update(paths)
        if not flags:
            return frozenset(modules)
        result = native.verify_storage_facts(stage, json.dumps(flags), "--edge-retirement")
        if len(result) > 32768:
            raise UpdateError("invalid_native_edge_plan")
        try:
            groups = json.loads(result)
        except (ValueError, RecursionError) as error:
            raise UpdateError("invalid_native_edge_plan") from error
        # Canonical wire form also rejects duplicate JSON keys. A candidate
        # cannot introduce an extra path, enable a group or name a host file.
        if (not isinstance(groups, dict) or set(groups) != set(flags)
                or json.dumps(groups, sort_keys=True, separators=(",", ":")).encode() != result):
            raise UpdateError("invalid_native_edge_plan")
        for name, paths in groups.items():
            if (not isinstance(paths, list)
                    or any(not isinstance(path, str) or not path.isascii()
                           or "\n" in path or not allowed_path(path) for path in paths)
                    or paths != sorted(set(paths))
                    or (paths != sorted(delivery[name]) if name in delivery else
                        hashlib.sha256("\n".join(paths).encode()).hexdigest() != EDGE_GROUP_DIGESTS[name])):
                raise UpdateError("invalid_native_edge_group")
            modules.update(paths)
        return frozenset(modules)

    def retirement_target(self, name):
        target = self.source / name
        if target.is_symlink() or any(parent.is_symlink() for parent in target.parents):
            raise UpdateError("unsafe_existing_source_path")
        try:
            info = target.lstat()
        except FileNotFoundError:
            return target, None
        if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1 or info.st_size > MAX_FILE:
            raise UpdateError("unsafe_existing_source_path")
        return target, info

    def guard_reintroduced_file(self, item):
        # A later release may reintroduce a previously retired source. Do
        # not silently overwrite an operator's change during that transition.
        previous = self.state.get("deferredEdgeHashes", {})
        name = item["path"]
        if not isinstance(previous, dict):
            raise UpdateError("invalid_installed_edge_inventory")
        if name not in previous:
            return
        expected = previous[name]
        if (not isinstance(expected, str) or not HASH.fullmatch(expected)
                or (name in NATIVE_COMPOSE_RETIREMENTS and expected != NATIVE_COMPOSE_RETIREMENTS[name])):
            raise UpdateError("invalid_installed_edge_inventory")
        target, info = self.retirement_target(name)
        if info and digest(target) not in (expected, item["sha256"]):
            raise UpdateError("reintroduced_runtime_file_locally_modified")

    def deferred_edge_files(self, omitted, incoming, native_compose):
        # A local edit is never permission to delete. Recheck only previously
        # recorded hashes still covered by this installation's handoff.
        previous = self.state.get("deferredEdgeHashes", {})
        if not isinstance(previous, dict) or len(previous) > 4096:
            raise UpdateError("invalid_installed_edge_inventory")
        deferred, observations = {}, []
        if self.native_only and self.native_only.storage_only:
            eligible = RETIRED_EDGE_MODULES | omitted
            if native_compose:
                eligible = eligible.union(NATIVE_COMPOSE_RETIREMENTS)
            for name in sorted(eligible.intersection(previous) - incoming):
                expected = previous[name]
                if (not isinstance(expected, str) or not HASH.fullmatch(expected)
                        or (name in NATIVE_COMPOSE_RETIREMENTS and expected != NATIVE_COMPOSE_RETIREMENTS[name])):
                    raise UpdateError("invalid_installed_edge_inventory")
                target, info = self.retirement_target(name)
                if info is None:
                    continue
                deferred[name] = expected
                observations.append((name, digest(target) == expected))
        return deferred, observations

    # Distinguish runtime changes from site/controller changes using actual bytes and the prior inventory.
    def release_facts(self, manifest, omitted, *, native_compose=False):
        files = {}
        for item in manifest["files"]:
            name = item["path"]
            if name in omitted or name.startswith("site/"):
                continue
            self.guard_reintroduced_file(item)
            controller = name == CONTROLLER
            target = self.root / "control/updater.py" if controller else self.source / name
            if target.is_symlink() or any(parent.is_symlink() for parent in target.parents):
                raise UpdateError("unsafe_existing_source_path")
            matches = target.is_file() and target.stat().st_size == item["size"] and digest(target) == item["sha256"]
            files[name] = matches
        previous_files = self.state.get("installedRuntimeFiles", [])
        if (not isinstance(previous_files, list)
                or any(not isinstance(name, str) or not allowed_path(name) or name.startswith("site/")
                       or name == CONTROLLER for name in previous_files)
                or len(previous_files) != len(set(previous_files))):
            raise UpdateError("invalid_installed_runtime_inventory")
        deferred, observations = self.deferred_edge_files(omitted, files.keys(), native_compose)
        if not deferred.keys().isdisjoint(previous_files):
            raise UpdateError("invalid_installed_edge_inventory")
        return (files, sorted(previous_files), observations), deferred

    @staticmethod
    def owned_runtime_paths(runtime_files):
        # Trusted host boundary for the candidate's ownership claims. Mixed
        # releases also use it directly because they have no native planner.
        delivery = LEGACY_DELIVERY_FILES | LEGACY_RELAY_INPUTS
        vendor = "supabase/functions/course-documents/vendor/pdf-runtime.js"
        return {
            "delivery": [name for name in runtime_files if name in delivery],
            "edge": [name for name in runtime_files if name in EDGE_RUNTIME or name == vendor
                     or (name.startswith("supabase/functions/") and name.endswith(".ts"))],
        }

    @staticmethod
    def activation_inventory(result, runtime_files):
        if not isinstance(result, bytes) or len(result) > 10 * 1024 * 1024:
            raise UpdateError("invalid_native_activation_plan")
        try:
            record = json.loads(result)
            if (not isinstance(record, dict) or set(record) != {"delivery", "edge", "plan"}
                    or not isinstance(record["plan"], str)
                    or json.dumps(record, sort_keys=True, ensure_ascii=False, separators=(",", ":")).encode() != result):
                raise UpdateError("invalid_native_activation_plan")
        except (ValueError, RecursionError, UnicodeError) as error:
            raise UpdateError("invalid_native_activation_plan") from error
        plan = re.fullmatch(r"activation-v1 (full|site_controller) ([01]) ([01])", record.pop("plan"))
        if not plan or record != Updater.owned_runtime_paths(runtime_files):
            raise UpdateError("invalid_native_activation_plan")
        return plan[1], plan[2] == "1", plan[3] == "1", record

    def activation_plan(self, stage, native, facts, recovering, pending, runtime_changed, old_target):
        files, previous, observations = facts
        runtime_files = sorted(name for name in files if name != CONTROLLER)
        if self.native_only and self.native_only.storage_only:
            # Only the verified candidate can decide. It receives no credentials,
            # source bytes or host paths, and cannot name a service to restart.
            if pending or not native:
                raise UpdateError("storage_only_disallows_migration_plan")
            payload = json.dumps({
                "files": list(files.items()), "previous": previous, "deferred": observations,
                "recovering": recovering, "images_changed": runtime_changed,
                "site_installed": bool(old_target),
            }, ensure_ascii=False, separators=(",", ":"))
            result = native.verify_storage_facts(stage, payload, "--plan-activation-v2")
            mode, controller, recreate, inventory = self.activation_inventory(result, runtime_files)
            # A sandbox response must never authorize skipping reconciliation
            # with a missing target, unhandled removals or mismatched bytes.
            web = "deploy/hostinger/Caddyfile"
            if (controller != (files.get(CONTROLLER) is False)
                    or recreate != (files.get(web) is False or (web in previous and web not in files))
                    or (mode == "site_controller" and (
                        recovering or runtime_changed or not old_target or recreate
                        or not all(files[name] for name in runtime_files)
                        or any(matches for _, matches in observations)
                        or not set(previous).issubset(files)))):
                raise UpdateError("inconsistent_native_activation_plan")
            return mode, controller, recreate, runtime_files, inventory

        # Older mixed packages have no native planner and may include migrations.
        changed = {name for name in runtime_files if not files[name]}
        changed.update(set(previous) - set(runtime_files))
        mode = "full" if recovering or changed or pending or runtime_changed or not old_target else "site_controller"
        return (mode, files.get(CONTROLLER) is False, "deploy/hostinger/Caddyfile" in changed,
                runtime_files, self.owned_runtime_paths(runtime_files))

    # Reconcile web services; force recreation only when changed file bind mounts would otherwise retain an old inode.
    def activate_web(self, recreate):
        arguments = ["up", "-d", "--remove-orphans", "--wait"]
        if recreate:
            # File bind mounts keep their old inode after atomic source copying.
            arguments.extend(["--force-recreate", "--no-deps"])
        self.compose("web", [*arguments, "web"])

    # Replace the updater with a verified private copy only after successful activation.
    def install_controller(self, tree):
        updater = Path(tree) / CONTROLLER
        if updater.exists():
            destination = self.root / "control/updater.py"
            if destination.is_symlink() or any(parent.is_symlink() for parent in destination.parents):
                raise UpdateError("unsafe_existing_controller_path")
            private_directory(destination.parent)
            temporary = destination.with_name(".updater-" + uuid.uuid4().hex + ".py")
            shutil.copy2(updater, temporary)
            temporary.chmod(0o700)
            os.replace(temporary, destination)

    # Account for Storage, database copies, staging and reserve space before a full update.
    def preflight_space(self, tree):
        data = self.root / "data/storage"
        object_bytes = 0
        for path in data.rglob("*"):
            if path.is_symlink():
                raise UpdateError("unsafe_storage_symlink")
            if path.is_file():
                object_bytes += path.stat().st_size
        db_bytes = self.database_bytes()
        stage_bytes = sum(path.stat().st_size for path in Path(tree).rglob("*") if path.is_file())
        required = object_bytes + 2 * db_bytes + 2 * stage_bytes + MIN_FREE
        if shutil.disk_usage(self.root).free < required:
            raise UpdateError("insufficient_free_disk_for_safe_update")

    # Recheck the filesystem that actually holds PGDATA after backups/copies
    # have consumed space. Reserve room for a database-sized rewrite and the
    # existing operational floor. The expected bind mount is verified by the
    # checkpoint helper before this check can permit migration writes.
    def require_migration_headroom(self):
        postgres_data = self.root / "data/postgres"
        if postgres_data.is_symlink() or not postgres_data.is_dir():
            raise UpdateError("unexpected_migration_data_directory")
        if shutil.disk_usage(postgres_data).free < MIN_FREE + self.database_bytes():
            raise UpdateError("insufficient_database_migration_headroom")

    def database_bytes(self):
        if self.native_only and self.native_only.storage_only and self.database_probes is None:
            raise UpdateError("missing_database_probes")
        query = self.database_probes.size if self.database_probes else self.updater_queries["probes"].splitlines()[0]
        size = self.sql(query)
        if not re.fullmatch(r"[1-9][0-9]{0,18}", size):
            raise UpdateError("migration_database_size_unavailable")
        return int(size)

    # Start the batch clock immediately before pending SQL. The database-side
    # timeout also bounds a statement already executing at the end of the batch.
    def apply_pending_migrations(self, pending, *, operator_reviewed=False):
        if not pending:
            return
        if self.native_only and self.native_only.storage_only:
            raise UpdateError("storage_only_disallows_migration_execution")
        deadline = time.monotonic() + MIGRATION_BATCH_TIMEOUT_SECONDS
        for version, name, source in pending:
            self.require_migration_headroom()
            remaining_ms = int((deadline - time.monotonic()) * 1000)
            if remaining_ms <= 0:
                raise UpdateError("migration_batch_timeout")
            self.sql(migration_sql(
                source, version, name, queries=self.updater_queries, operator_reviewed=operator_reviewed,
                transaction_timeout_ms=min(remaining_ms, MIGRATION_TRANSACTION_TIMEOUT_MS),
            ))

    # Read actual systemd state before application and OS maintenance could overlap.
    def os_updates_busy(self):
        state = self.command(["systemctl", "show", "apt-daily-upgrade.service", "--property=ActiveState", "--value"], timeout=10).decode().strip()
        return state in {"activating", "active", "reloading", "deactivating"}

    # Create this attempt's fresh bounded recovery backup; remove incomplete artifacts.
    def backup(self, commit):
        if self.checkpoint_pin is not None:
            guard = NativeRelease.database_guard(self.checkpoint_pin)
            request = {"commit": commit, "no_edge": "functions" not in self.writers()}
            receipt = json.loads(self.command([guard, "--update-backup"],
                                              data=json.dumps(request).encode(), timeout=6000))
            if (not isinstance(receipt, dict) or receipt.get("status") != "complete"
                    or receipt.get("commit") != commit or not isinstance(receipt.get("directory"), str)
                    or not re.fullmatch(r"[0-9]{8}T[0-9]{6}Z-" + re.escape(commit[:12]) + r"-[a-f0-9]{8}", receipt["directory"])):
                raise UpdateError("invalid_native_backup_receipt")
            return self.private / "update-backups" / receipt["directory"]
        return self.legacy_backup(commit)

    def legacy_backup(self, commit):
        root = self.private / "update-backups"
        private_directory(root)
        complete = sorted((path for path in root.iterdir() if path.is_dir() and not path.is_symlink() and (path / "manifest.json").is_file()), key=lambda path: path.name)
        # Keep at most one older complete backup before creating the next (two total).
        for old in complete[:-1]:
            metadata = json.loads((old / "manifest.json").read_text())
            if metadata.get("format") == "luminovia-automatic-update-backup-v1" and metadata.get("status") == "complete":
                shutil.rmtree(old)
        path = root / (dt.datetime.now(dt.timezone.utc).strftime("%Y%m%dT%H%M%SZ") + "-" + commit[:12] + "-" + uuid.uuid4().hex[:8])
        private_directory(path)
        artifacts = {}
        try:
            commands = {
                "database.dump": ["docker", "exec", DB, "pg_dump", "-U", "postgres", "-d", "postgres", "--format=custom", "--no-password"],
                "roles.sql": ["docker", "exec", DB, "pg_dumpall", "-U", "postgres", "--roles-only", "--no-role-passwords"],
                "storage.tar": ["tar", "--create", "--file=-", "--directory=" + str(self.root / "data/storage"), "."],
            }
            for name, arguments in commands.items():
                descriptor = os.open(path / name, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
                with os.fdopen(descriptor, "wb") as output:
                    self.command(arguments, output=output, timeout=1800)
                artifacts[name] = {"sha256": digest(path / name), "size": (path / name).stat().st_size}
            atomic_json(path / "manifest.json", {"format": "luminovia-automatic-update-backup-v1", "status": "complete", "commit": commit, "createdAt": now(), "quiescence": "backend writer services stopped", "offSite": False, "configurationSecretsIncluded": False, "artifacts": artifacts})
            return path
        except Exception:
            shutil.rmtree(path)
            raise

    # Reject unreviewed collation changes; confirm explicitly approved reindexing in the actual catalog.
    def collation_changes(self):
        if self.database_probes:
            return self.database_probes.changes(self.sql)
        if self.native_only and self.native_only.storage_only:
            raise UpdateError("missing_database_probes")
        # Compatibility profiles have no verified native maintenance binary.
        inventory = self.updater_queries["probes"].splitlines()[1]
        return compatibility_collations(self.sql(inventory, user="supabase_admin"))

    def collation_guard(self, manifest):
        names = self.collation_changes()
        if not names:
            return
        runtime = manifest["runtime"]
        permitted = runtime.get("collationDatabases", [])
        if (runtime.get("collationReindexApproved") is not True or not isinstance(permitted, list)
                or any(name not in permitted or not re.fullmatch(r"[a-zA-Z0-9_-]{1,63}", name) for name in names)):
            raise UpdateError("collation_rebuild_requires_operator_review")
        for name in names:
            identifier = '"' + name + '"'
            self.sql("REINDEX DATABASE " + identifier + ";", database=name, user="supabase_admin")
            self.sql("ALTER DATABASE " + identifier + " REFRESH COLLATION VERSION;", user="supabase_admin")
        if self.collation_changes():
            raise UpdateError("collation_rebuild_not_confirmed")

    def legacy_pdf_assets(self, installed, incoming):
        # Only retire a complete reviewed set. Leave the licence beside the
        # font if any file is absent, unrecorded or locally modified.
        if (not self.native_only.no_edge or not LEGACY_PDF_ASSETS.keys() <= installed
                or not LEGACY_PDF_ASSETS.keys().isdisjoint(incoming)
                or not {PDF_NOTICES + "LICENSE-DejaVu.txt", PDF_NOTICES + "README.md"} <= incoming):
            return {}
        assets = {}
        for name, pins in LEGACY_PDF_ASSETS.items():
            target, info = self.retirement_target(name)
            if info is None:
                return {}
            fingerprint = digest(target)
            if fingerprint not in pins:
                return {}
            assets[name] = fingerprint
        return assets

    # Capture the complete rollback map before atomically replacing any runtime source.
    def copy_runtime(self, tree, manifest, rollback, original, *, omitted, deferred, delivery_only=False, native=None):
        retirements = []
        if self.native_only and self.native_only.storage_only:
            previous = self.state.get("installedEdgeHashes", {})
            if not isinstance(previous, dict):
                raise UpdateError("invalid_installed_edge_inventory")
            incoming = {item["path"] for item in manifest["files"]} - omitted
            installed = set(self.state.get("installedRuntimeFiles", []))
            # Keep ownership domains separate even when a deferred worker
            # shares the same retry protocol as a retired Edge adapter.
            edge = (RETIRED_EDGE_MODULES | omitted) - LEGACY_DELIVERY_FILES - LEGACY_RELAY_INPUTS
            candidates = {name: previous[name] for name in edge.intersection(installed, previous)}
            candidates.update(self.legacy_pdf_assets(installed, incoming))
            # The signed release replaces this generated file only for a
            # recorded installation. Local changes never match the old pin.
            if CAPTURE_PLAN in incoming and OLD_SUMMARY in installed:
                candidates[OLD_SUMMARY] = OLD_SUMMARY_HASH
            for path, pin in RETIRED_DATABASE_HELPERS.items():
                if path in installed and path not in incoming and CAPTURE_PLAN in incoming:
                    candidates[path] = pin
            if MONITOR_SCRIPT in installed and MONITOR_SCRIPT not in incoming and MONITOR_SERVICE in incoming:
                # Check the effective unit again under the update lock before
                # retiring only the known launcher, never an edited monitor.
                if not native:
                    raise UpdateError("native_monitor_unit_review_required")
                native.verify_monitor_unit(tree)
                candidates[MONITOR_SCRIPT] = MONITOR_LAUNCHER_HASH
            native_compose = self.native_compose_tree(tree)
            for name, expected in deferred.items():
                if name in NATIVE_COMPOSE_RETIREMENTS and (
                        not native_compose or expected != NATIVE_COMPOSE_RETIREMENTS[name]):
                    raise UpdateError("invalid_installed_edge_inventory")
                candidates.setdefault(name, expected)
            deferred.clear()
            if native_compose:
                # Older controllers kept paths but no hashes for these files.
                # Only retire unchanged upstream bytes from a recorded install.
                for path, pin in NATIVE_COMPOSE_RETIREMENTS.items():
                    if path in installed:
                        candidates[path] = pin
            if delivery_only:
                old_delivery = self.state.get("installedDeliveryHashes", {})
                if not isinstance(old_delivery, dict):
                    raise UpdateError("invalid_installed_delivery_inventory")
                eligible = (LEGACY_DELIVERY_FILES | LEGACY_RELAY_INPUTS).intersection(omitted)
                for name in eligible.intersection(installed, old_delivery):
                    if not isinstance(old_delivery[name], str) or not HASH.fullmatch(old_delivery[name]):
                        raise UpdateError("invalid_installed_delivery_inventory")
                    candidates[name] = old_delivery[name]
            for name in sorted(candidates.keys() - incoming):
                target, info = self.retirement_target(name)
                if info is None:
                    if name in LEGACY_PDF_ASSETS:
                        raise UpdateError("retired_pdf_asset_changed")
                    continue
                # Never remove a locally edited module or infer ownership from a filename.
                if digest(target) != candidates[name]:
                    if name in LEGACY_PDF_ASSETS:
                        raise UpdateError("retired_pdf_asset_changed")
                    if name in RETIRED_EDGE_MODULES or name in omitted or name in NATIVE_COMPOSE_RETIREMENTS:
                        expected = candidates[name]
                        if not isinstance(expected, str) or not HASH.fullmatch(expected):
                            raise UpdateError("invalid_installed_edge_inventory")
                        deferred[name] = expected
                    continue
                saved = rollback / name
                saved.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(target, saved)
                if digest(saved) != candidates[name]:
                    raise UpdateError("retired_edge_module_changed")
                original[name] = True
                retirements.append((target, info))
        replacements = []
        for item in manifest["files"]:
            name = item["path"]
            if name in omitted or name.startswith("site/") or name == CONTROLLER:
                continue
            self.guard_reintroduced_file(item)
            source, target = Path(tree) / name, self.source / name
            if target.is_symlink() or any(parent.is_symlink() for parent in target.parents if parent != self.source.parent):
                raise UpdateError("unsafe_existing_source_path")
            if target.exists():
                saved = rollback / name
                saved.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(target, saved)
            original[name] = target.exists()
            replacements.append((source, target))
        # Keep the entire recovery map and old files with the data backup, before
        # replacing any source. Staging is removed even after a failed update.
        atomic_json(rollback.parent / "runtime-original-map.json", {
            "format": "luminovia-runtime-recovery-v1",
            "capturedAt": now(),
            "sourceRoot": str(self.source),
            "files": original,
        })
        for target, info in retirements:
            current = target.lstat()
            if not os.path.samestat(info, current) or current.st_ctime_ns != info.st_ctime_ns:
                raise UpdateError("retired_edge_module_changed")
            target.unlink()
        for source, target in replacements:
            target.parent.mkdir(parents=True, exist_ok=True)
            temporary = target.with_name(target.name + ".cms-update-" + uuid.uuid4().hex)
            shutil.copy2(source, temporary)
            os.replace(temporary, target)
        return original

    # Restore captured old files and remove only files newly introduced by this attempt.
    def rollback_runtime(self, original, rollback):
        for name, existed in original.items():
            target = self.source / name
            if existed:
                shutil.copy2(rollback / name, target)
            elif target.is_file() and not target.is_symlink():
                target.unlink()

    # Prepare a new static release without overwriting active or differently populated hashed assets.
    def prepare_site(self, tree, commit):
        release = self.www / "releases" / commit
        if release.exists():
            if (self.www / "current").is_symlink() and release.resolve() == (self.www / "current").resolve():
                raise UpdateError("refusing_to_overwrite_active_release")
            shutil.rmtree(release)
        release.parent.mkdir(parents=True, exist_ok=True)
        shutil.copytree(Path(tree) / "site", release)
        for path in release.rglob("*"):
            path.chmod(0o755 if path.is_dir() else 0o644)
        release.chmod(0o755)
        assets = release / "assets"
        shared = [(source, self.www / "assets" / source.relative_to(assets)) for source in assets.rglob("*") if source.is_file()] if assets.exists() else []
        shared += [(source, self.www / source.name) for source in release.glob("workbox-*.js") if source.is_file() and re.fullmatch(r"workbox-[A-Za-z0-9_-]+\.js", source.name)]
        for source, target in shared:
            if not source.is_file():
                continue
            target.parent.mkdir(parents=True, exist_ok=True)
            if target.exists():
                if digest(target) != digest(source):
                    raise UpdateError("immutable_asset_collision")
            else:
                shutil.copy2(source, target)
                target.chmod(0o644)
        return release

    # Switch the current static release through an atomically replaced symlink.
    def promote(self, target):
        if (self.www / "current").exists() and not (self.www / "current").is_symlink():
            raise UpdateError("static_current_must_be_release_symlink")
        temporary = self.www / (".current-" + uuid.uuid4().hex)
        os.symlink(target, temporary)
        os.replace(temporary, self.www / "current")

    # Load only the named verified recovery helper from the validated candidate tree.
    def runtime_helper(self, tree, name):
        path = Path(tree) / "deploy/hostinger/maintenance" / (name + ".py")
        specification = importlib.util.spec_from_file_location("luminovia_" + name, path)
        if specification is None or specification.loader is None:
            raise UpdateError("missing_verified_runtime_helper")
        module = importlib.util.module_from_spec(specification)
        specification.loader.exec_module(module)
        return module

    def checkpoint_owner(self, env):
        # A previous controller still imports the v1 adapter from its release.
        # Once the operator pins v2 there is no downgrade on error or retry.
        pin = env.get("PORTAL_RUST_CHECKPOINT_SHA256")
        if self.state.get("checkpointOwner", "runtime-checkpoint-v2") != "runtime-checkpoint-v2":
            raise UpdateError("unknown_checkpoint_owner")
        if pin is None:
            if "checkpointOwner" in self.state:
                raise UpdateError("native_checkpoint_required")
            return None
        guard = NativeRelease.database_guard(pin)
        if self.command([guard, "--runtime-checkpoint-version"], timeout=15) != b"runtime-checkpoint-v2\n":
            raise UpdateError("native_checkpoint_program_required")
        if self.command([guard, "--update-backup-version"], timeout=15) != b"update-backup-v1\n":
            raise UpdateError("native_update_backup_program_required")
        return pin

    def checkpoint_step(self, action, expected, identity=None):
        guard = NativeRelease.database_guard(self.checkpoint_pin)
        request = {"action": action, "id": identity, "backup": self.state["lastBackup"],
                   "no_edge": "functions" not in self.writers(), "public_unblocked": False}
        result = json.loads(self.command([guard, "--runtime-checkpoint"],
                                         data=json.dumps(request).encode(), timeout=1200))
        if (not isinstance(result, dict) or result.get("status") != expected
                or not isinstance(result.get("id"), str) or not re.fullmatch(r"[a-f0-9]{32}", result["id"])
                or (identity is not None and result["id"] != identity)):
            raise UpdateError("invalid_native_checkpoint_receipt")
        return result["id"]

    def create_checkpoint(self, tree):
        if self.checkpoint_pin is None:
            return self.runtime_helper(tree, "atomic_recovery").create_checkpoint(self)
        return self.checkpoint_step("capture", "complete")

    def restore_checkpoint(self, tree, checkpoint, *, public_unblocked, restart_old_runtime, verify_health):
        if public_unblocked is not False:
            raise UpdateError("automatic_data_restore_forbidden_after_public_unblock")
        if self.checkpoint_pin is None:
            return self.runtime_helper(tree, "atomic_recovery").restore_checkpoint(
                self, checkpoint, public_unblocked=False, restart_old_runtime=restart_old_runtime,
                verify_health=verify_health)
        self.compose("backend", ["stop", *self.writers(), "db", "mailpit"])
        self.compose("web", ["stop", "web"])
        self.checkpoint_step("restore", "data_restored_pending_health", checkpoint)
        if restart_old_runtime() is False or verify_health() is False:
            raise UpdateError("old_runtime_private_health_failed")
        self.checkpoint_step("confirm", "restored", checkpoint)

    def verify_postgres_guard(self, tree, pin):
        guard = NativeRelease.database_guard(pin)
        if self.command([guard, "--postgres-preflight-plan", str(tree)], timeout=15) != b"postgres-preflight-v1\n":
            raise UpdateError("postgres_preflight_program_required")

    # The reviewed operator binary owns the isolated rehearsal. Never run
    # staged release code as root or put Compose secrets on the command line.
    def postgres_preflight(self, tree, manifest, pin):
        image = next(item["image"] for item in manifest["runtime"]["images"] if item["service"] == "db")
        settings = json.loads(self.compose("backend", ["config", "--format", "json"], tree=tree))["services"]["db"]
        request = {"image": image, "tree": str(tree), "backup": self.state["lastBackup"],
                   "no_edge": "functions" not in self.writers(), "settings": settings}
        guard = NativeRelease.database_guard(pin)
        result = json.loads(self.command([guard, "--postgres-preflight"], data=json.dumps(request).encode(), timeout=1250))
        if not isinstance(result, dict) or result.get("status") != "passed" or result.get("candidateImage") != image:
            raise UpdateError("invalid_postgres_preflight_result")
        return result

    # Check container state, public JWKS and exact index bytes; use only the owned private gateway during maintenance.
    def native_container_facts(self):
        relay = self.mail_relay()
        services = [*self.writers(), *relay, "db", "mailpit"]
        names = ["luminovia-supabase-" + service + "-1" for service in services]
        names.append("luminovia-portal-web-1")
        # A single inspection returns only the health fields, never Docker logs or environment.
        template = ('{"name":{{json .Name}},"running":{{.State.Running}},"paused":{{.State.Paused}},'
                    '"oom":{{.State.OOMKilled}},"restarting":{{.State.Restarting}},'
                    '"health":{{with .State.Health}}{{json .Status}}{{else}}""{{end}}}')
        output = self.command(["docker", "inspect", "--type", "container", "--format", template, *names])
        if len(output) > 16384:
            raise UpdateError("runtime_container_health_failed")
        try:
            states = [json.loads(line) for line in output.splitlines()]
        except ValueError as error:
            raise UpdateError("runtime_container_health_failed") from error
        return {"edge": not self.native_only.no_edge, "relay": bool(relay), "containers": states}

    def health(self, env, expected_index=None, *, private_api=False, candidate=None):
        if candidate is not None:
            evidence = self.native_container_facts()
            # Do not forward the publishable key via a proxy or a redirect.
            fetch = urllib.request.build_opener(urllib.request.ProxyHandler({}), NoHealthRedirect()).open
        else:
            fetch = urllib.request.urlopen
            for project, services in (("luminovia-supabase", (*self.writers(), *self.mail_relay(), "db", "mailpit")), ("luminovia-portal", ("web",))):
                for service in services:
                    state = json.loads(self.command(["docker", "inspect", "--format", "{{json .State}}", project + "-" + service + "-1"]))
                    if state.get("Running") is not True or state.get("Paused") is True or state.get("OOMKilled") is True or (service != "web" and state.get("Health", {}).get("Status") != "healthy"):
                        raise UpdateError("runtime_container_health_failed")
        api_url = env["SUPABASE_PUBLIC_URL"]
        if private_api:
            network = json.loads(self.command(["docker", "inspect", "--format", "{{json .NetworkSettings.Networks}}", "luminovia-supabase-api-gw-1"]))
            address = network.get("luminovia-portal-backend", {}).get("IPAddress", "")
            try:
                parsed = ipaddress.ip_address(address)
                if parsed.version != 4 or not parsed.is_private:
                    raise ValueError()
            except ValueError as error:
                raise UpdateError("unsafe_private_gateway_address") from error
            api_url = "http://" + address + ":8000"
        for endpoint in ("/auth/v1/health", "/auth/v1/.well-known/jwks.json"):
            request = urllib.request.Request(api_url + endpoint, headers={"apikey": env["SUPABASE_PUBLISHABLE_KEY"], "Cache-Control": "no-cache"})
            try:
                with fetch(request, timeout=20) as response:
                    body = response.read(2 * 1024 * 1024 + 1)
                    if response.status != 200 or len(body) > 2 * 1024 * 1024:
                        raise UpdateError("public_api_health_failed")
                    if endpoint.endswith("jwks.json"):
                        if candidate is not None:
                            evidence["jwks"] = body.decode("utf-8")
                            continue
                        data = json.loads(body)
                        keys = data.get("keys") if isinstance(data, dict) else None
                        if not isinstance(keys, list) or not keys or any(not isinstance(key, dict) or key.get("kty") not in {"EC", "RSA", "OKP"} or any(part in key for part in ("d", "k", "p", "q", "dp", "dq", "qi", "oth")) for key in keys):
                            raise UpdateError("private_signing_material_in_public_jwks")
            except UpdateError:
                raise
            except Exception as error:
                raise UpdateError("public_api_health_failed") from error
        # While Caddy is fenced, probe the same native handler directly.
        # The private gateway still owns Auth and JWKS.
        runtime = env.get("PORTAL_RUST_RUNTIME", "0")
        if runtime not in ("0", "1"):
            raise UpdateError("invalid_native_runtime_flag")
        capabilities_url = api_url
        open_capabilities = fetch
        if private_api and runtime == "1":
            capabilities_url = "http://127.0.0.1:18765"
            open_capabilities = urllib.request.build_opener(
                urllib.request.ProxyHandler({}), NoHealthRedirect(),
            ).open
        request = urllib.request.Request(capabilities_url + "/rest/v1/rpc/installation_capabilities", headers={
            "apikey": env["SUPABASE_PUBLISHABLE_KEY"], "Cache-Control": "no-cache", "Accept": "application/json",
        })
        try:
            with open_capabilities(request, timeout=8) as response:
                body = response.read(4097)
                if response.status != 200 or len(body) > 4096:
                    raise UpdateError("public_rest_health_failed")
                if candidate is not None:
                    evidence["capabilities"] = body.decode("utf-8")
                else:
                    data = json.loads(body)
                    if (not isinstance(data, dict) or data.get("edition") != "internal"
                            or data.get("licence_status") != "not-required"):
                        raise UpdateError("public_rest_health_failed")
        except UpdateError:
            raise
        except Exception as error:
            raise UpdateError("public_rest_health_failed") from error
        if candidate is not None:
            verdict = candidate.verify_storage_facts(candidate.verification_stage, json.dumps(evidence, ensure_ascii=False),
                                                     "--check-release-health").strip()
            if verdict in (b"runtime_container_health_failed", b"private_signing_material_in_public_jwks",
                           b"public_rest_health_failed"):
                raise UpdateError(verdict.decode("ascii"))
            if verdict != b"native-health-v1":
                raise UpdateError("invalid_native_health_verdict")
        if expected_index is not None:
            request = urllib.request.Request(env["PORTAL_APP_ORIGIN"], headers={"Cache-Control": "no-cache"})
            try:
                with fetch(request, timeout=20) as response:
                    if response.status != 200 or response.read(MAX_FILE + 1) != expected_index:
                        raise UpdateError("static_release_health_failed")
            except UpdateError:
                raise
            except Exception as error:
                raise UpdateError("static_release_health_failed") from error

    # Validate first, separate site/runtime paths, and reopen writers only after backup, migrations and private health checks.
    def apply(self, archive, manifest, *, reviewed_migration_plan=None):
        validate_manifest(manifest)
        if reviewed_migration_plan is not None and not getattr(self, "_reviewed_global_lock_held", False):
            raise UpdateError("reviewed_migration_requires_host_maintenance_lock")
        commit = manifest["commit"]
        env = self.verify_public_build(manifest)
        stage_reserve = 2 * sum(item["size"] for item in manifest["files"]) + MAX_ARCHIVE + MIN_FREE
        if shutil.disk_usage(self.root).free < stage_reserve:
            raise UpdateError("insufficient_free_disk_for_release_staging")
        private_directory(self.control / "staging")
        stage = Path(tempfile.mkdtemp(prefix=commit + "-", dir=self.control / "staging"))
        rollback = stage / ".rollback"
        original = {}
        runtime_changed = False
        runtime_mutated = False
        stopped = False
        promoted = False
        checkpoint = None
        public_unblocked = False
        recovering = self.state.get("manualRecoveryRequired") is True
        mode = "validation"
        reviewed = None
        native = None
        previous_relay = self.mail_relay()
        old_target = os.readlink(self.www / "current") if (self.www / "current").is_symlink() else None
        if old_target and (PurePosixPath(old_target).is_absolute() or ".." in PurePosixPath(old_target).parts or not old_target.startswith("releases/")):
            raise UpdateError("unsafe_previous_release_target")
        try:
            unpack_verified(archive, manifest, stage)
            self.database_probes = None
            native = NativeRelease.prepare(self, env, stage, manifest, recovering)
            if self.native_only and self.native_only.storage_only:
                if not native or reviewed_migration_plan is not None:
                    raise UpdateError("storage_only_disallows_migration_plan")
                pending = []
            elif reviewed_migration_plan is not None:
                reviewed, pending = self.validate_reviewed_migration_plan(reviewed_migration_plan, stage, manifest)
                self.require_fresh_complete_backup(stage)
            else:
                pending = self.plan_migrations(stage, manifest)
            if recovering and pending:
                raise UpdateError("forward_recovery_requires_applied_migrations")
            omitted = self.direct_edge_modules(stage, native)
            facts, deferred = self.release_facts(manifest, omitted, native_compose=bool(native and native.native_compose))
            if self.native_only and self.native_only.storage_only:
                runtime_changed, database_changed = self.verify_runtime(stage, manifest, native=native)
            else:
                runtime_changed, database_changed = self.verify_runtime(stage, manifest)
            if database_changed:
                self.verify_postgres_guard(stage, env.get("PORTAL_RUST_DB_GUARD_SHA256", ""))
            if (self.www / "current").exists() and not (self.www / "current").is_symlink():
                raise UpdateError("static_current_must_be_release_symlink")
            mode, controller_changed, recreate_web, runtime_files, inventory = self.activation_plan(
                stage, native, facts, recovering, pending, runtime_changed, old_target)
            if mode == "full":
                self.checkpoint_pin = self.checkpoint_owner(env)
                if self.native_only and self.native_only.storage_only:
                    self.database_probes = DatabaseProbes(native)
                self.preflight_space(stage)
                self.pull_runtime_images(stage)
                self.preflight_space(stage)
            if self.native_only:
                self.native_only.unchanged()
            self.prepare_site(stage, commit)
            if mode == "full":
                self.www.mkdir(parents=True, exist_ok=True, mode=0o755)
                self.maintenance.write_text("Development update in progress.\n", encoding="utf-8")
                self.maintenance.chmod(0o644)
                stopped = True
                self.detach_removal_auth()
                if native and native.deliveries:
                    native.drain_delivery()
                self.compose("backend", ["stop", *self.writers(), *previous_relay])
                if native:
                    native.stop()
                backup = self.backup(commit)
                self.state["lastBackup"] = str(backup)
                if self.checkpoint_pin is not None:
                    self.state["checkpointOwner"] = "runtime-checkpoint-v2"
                atomic_json(self.state_file, self.state)
                rollback = backup / "runtime-before"
                private_directory(rollback)
                checkpoint = self.create_checkpoint(stage)
                if database_changed:
                    self.state["lastPostgresPreflight"] = self.postgres_preflight(stage, manifest, env.get("PORTAL_RUST_DB_GUARD_SHA256", ""))
                    atomic_json(self.state_file, self.state)
                if pending:
                    self.require_migration_headroom()
                if reviewed is not None:
                    # Writers are stopped and the complete physical checkpoint
                    # has been validated. Recheck live source history immediately
                    # before consuming this exact, single-use authorisation.
                    current_plan, current_pending = self.validate_reviewed_migration_plan(reviewed_migration_plan, stage, manifest)
                    if canonical_digest(current_plan) != canonical_digest(reviewed) or current_pending != pending:
                        raise UpdateError("reviewed_plan_changed_during_preflight")
                    # Long backups may outlive a main promotion. Refuse a stale
                    # candidate before spending this one-shot authorisation.
                    self.verify_reviewed_release_identity(manifest)
                    self.consume_reviewed_migration_plan(reviewed)
                if self.native_only:
                    self.native_only.unchanged()
                runtime_mutated = True
                self.copy_runtime(stage, manifest, rollback, original, omitted=omitted, deferred=deferred,
                                  delivery_only=bool(native and native.delivery_only), native=native)
                # Reconcile both services that remained running while writers
                # stopped; normal up preserves unchanged containers.
                self.compose("backend", ["up", "-d", "--wait", "db", "mailpit"])
                if native:
                    native.check_socket()
                # Inspect actual catalog versions, not filesystem ICU guesses or image tags.
                self.collation_guard(manifest)
                if pending:
                    self.apply_pending_migrations(pending, operator_reviewed=reviewed is not None)
                if native:
                    native.install()
                    native.start()
                self.sql("NOTIFY pgrst, 'reload schema';")
                self.start_writers()
                self.activate_web(recreate_web)
            if self.native_only:
                self.native_only.running()
            self.promote("releases/" + commit)
            promoted = True
            # The staged verifier applies only to the candidate, never the older recovery tree.
            health_options = {"candidate": native} if self.native_only and self.native_only.storage_only else {}
            if mode == "full":
                # Keep all external writers fenced until candidate checks pass.
                self.health(env, (stage / "site/index.html").read_bytes(), private_api=True, **health_options)
                if native:
                    native.resume()
                if self.native_only:
                    self.native_only.unchanged()
                if self.checkpoint_pin is not None:
                    self.checkpoint_step("release", "released", checkpoint)
                public_unblocked = True
                self.maintenance.unlink(missing_ok=True)
            self.health(env, (stage / "site/index.html").read_bytes(), **health_options)
            if controller_changed:
                self.install_controller(stage)
            # Bind ownership only to selected runtime files. The verifier
            # never supplies a digest or a path outside the checked manifest.
            hashes = {item["path"]: item["sha256"] for item in manifest["files"]}
            self.state["installedDeliveryHashes"] = {name: hashes[name] for name in inventory["delivery"]}
            self.state["installedEdgeHashes"] = {name: hashes[name] for name in inventory["edge"]}
            self.state["deferredEdgeHashes"] = deferred
            if self.native_only and self.native_only.storage_only:
                self.state["lastChangedImageServices"] = self.changed_image_services
            else:
                self.state.pop("lastChangedImageServices", None)
            if native and native.native_compose:
                self.state["nativeComposeOwner"] = "native-compose-v1"
            if native and native.native_relay:
                self.state["nativeRelayOwner"] = "native-relay-v1"
            if native and native.function_only:
                self.state["nativeFunctionOwner"] = "native-functions-v1"
            self.state.update(
                {"status": "updated", "currentCommit": commit, "previousCommit": self.state.get("currentCommit"), "lastSuccessAt": now(), "failedCommit": None, "failureCode": None, "manualRecoveryRequired": False, "forwardRetryAvailable": False, "bootstrapApproved": False, "appliedMigrationVersions": [item[0] for item in pending], "lastUpdateMode": mode, "lastAttemptMode": mode, "backupCreatedForCurrentUpdate": mode == "full", "installedRuntimeFiles": runtime_files, "networkRetryAttempts": 0, "nextNetworkRetryAt": None})
            atomic_json(self.state_file, self.state)
            return {"status": "updated", "commit": commit, "mode": mode}
        except Exception as error:
            code = str(error) if isinstance(error, UpdateError) else "unexpected_update_failure"
            if stopped and public_unblocked:
                # Fence new writes immediately. No physical data rollback is
                # allowed once the candidate has admitted external requests.
                self.maintenance.write_text("Operator recovery required.\n", encoding="utf-8")
                self.maintenance.chmod(0o644)
            recovered = not stopped
            if promoted and old_target:
                try:
                    self.promote(old_target)
                except Exception:
                    recovered = False
            if stopped and checkpoint is not None and not public_unblocked:
                try:
                    if native:
                        if native.deliveries:
                            native.drain_delivery()
                        native.stop()
                    self.detach_removal_auth()
                    if runtime_mutated and not previous_relay and self.mail_relay():
                        self.compose("backend", ["rm", "--force", "--stop", "mail-relay"])
                    self.rollback_runtime(original, rollback)

                    # Restore the previous runtime in dependency order while public writers remain fenced.
                    def restart_old_runtime():
                        self.compose("backend", ["up", "-d", "--wait", "--force-recreate", "db", "mailpit"])
                        if native:
                            native.start()
                        self.start_writers()
                        self.compose("web", ["up", "-d", "--wait", "--force-recreate", "--no-deps", "web"])

                    self.restore_checkpoint(stage, checkpoint, public_unblocked=False, restart_old_runtime=restart_old_runtime, verify_health=lambda: self.health(env, private_api=True))
                    if not recovering:
                        if native:
                            native.resume()
                        self.maintenance.unlink(missing_ok=True)
                        self.health(env)
                    recovered = True
                except Exception:
                    recovered = False
            elif stopped and not runtime_mutated:
                try:
                    self.detach_removal_auth()
                    self.rollback_runtime(original, rollback)
                    # A checkpoint/preflight failure can leave db/mailpit
                    # stopped or the web paused, even before copying
                    # source. Reconcile these before restarting API writers.
                    self.compose("backend", ["up", "-d", "--wait", "db", "mailpit"])
                    if native:
                        native.start()
                    self.start_writers()
                    self.compose("web", ["up", "-d", "--wait", "--force-recreate", "--no-deps", "web"])
                    self.health(env, private_api=True)
                    if not recovering:
                        if native:
                            native.resume()
                        self.maintenance.unlink(missing_ok=True)
                        self.health(env)
                    recovered = True
                except Exception:
                    recovered = False
            if recovering or not recovered:
                self.maintenance.write_text("Operator recovery required.\n", encoding="utf-8")
                self.maintenance.chmod(0o644)
            self.state.update({"status": "failed", "failedCommit": commit, "failureCode": code, "lastFailureAt": now(), "manualRecoveryRequired": recovering or not recovered, "forwardRetryAvailable": public_unblocked or (recovering and recovered), "lastAttemptMode": mode})
            self.state["automaticRollbackCompleted"] = bool(recovered and not recovering and checkpoint is not None and not public_unblocked)
            atomic_json(self.state_file, self.state)
            if isinstance(error, RuntimeImagePullError) and not stopped and not runtime_mutated and not promoted:
                raise RuntimeImagePullError(code) from error
            raise UpdateError(code) from error
        finally:
            # The staged directory is unique and owned; application data are elsewhere.
            shutil.rmtree(stage, ignore_errors=True)

    # Acquire the updater lock, respect OS/recovery fences, and attempt at most one eligible release.
    def once(self, *, package=None, manifest_path=None, retry_failed=False, reviewed_migration_plan=None):
        local = package is not None and manifest_path is not None
        if reviewed_migration_plan is not None and not local:
            raise UpdateError("reviewed_migration_requires_explicit_local_release")
        if reviewed_migration_plan is not None or (retry_failed and local):
            if not getattr(self, "_reviewed_global_lock_held", False):
                with self.reviewed_host_lock():
                    return self.once(package=package, manifest_path=manifest_path, retry_failed=retry_failed, reviewed_migration_plan=reviewed_migration_plan)
        private_directory(self.control)
        lock = os.open(self.control / "updater.lock", os.O_WRONLY | os.O_CREAT, 0o600)
        try:
            try:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                return {"status": "another_update_running"}
            self.state = json.loads(self.state_file.read_text()) if self.state_file.exists() else {}
            if REBOOT_PENDING.exists():
                return {"status": "operating_system_reboot_pending"}
            recovering = self.state.get("manualRecoveryRequired") is True
            if recovering and not (retry_failed and local and self.state.get("forwardRetryAvailable") is True):
                return {"status": "operator_recovery_required", "commit": self.state.get("failedCommit")}
            if recovering and reviewed_migration_plan is not None:
                raise UpdateError("forward_recovery_requires_applied_migrations")
            if self.os_updates_busy():
                return {"status": "operating_system_security_update_running"}
            if self.maintenance.exists() and not recovering:
                return {"status": "maintenance_already_active"}
            failed_commit = self.state.get("failedCommit")
            verify_local_release = reviewed_migration_plan is not None or recovering
            if retry_failed:
                self.state["failedCommit"] = None
            elif self.state.get("nextNetworkRetryAt"):
                try:
                    if dt.datetime.fromisoformat(self.state["nextNetworkRetryAt"]) > dt.datetime.now(dt.timezone.utc):
                        return {"status": "waiting_for_network_retry", "retryAt": self.state["nextNetworkRetryAt"]}
                except (ValueError, TypeError):
                    raise UpdateError("invalid_network_retry_state")
            if package is not None:
                manifest = json.loads(Path(manifest_path).read_text())
                validate_manifest(manifest)
                if retry_failed and verify_local_release and manifest["commit"] != failed_commit:
                    raise UpdateError("reviewed_retry_requires_exact_failed_commit")
                if not recovering and manifest["commit"] == self.state.get("currentCommit"):
                    return {"status": "current", "commit": manifest["commit"]}
                if manifest["commit"] == self.state.get("failedCommit"):
                    return {"status": "failed_release_suppressed", "commit": manifest["commit"]}
                if recovering:
                    self.verify_forward_retry_identity(manifest)
                elif verify_local_release:
                    self.verify_reviewed_release_identity(manifest)
                if reviewed_migration_plan is not None:
                    return self.apply(Path(package), manifest, reviewed_migration_plan=reviewed_migration_plan)
                return self.apply(Path(package), manifest)
            if not self.state.get("currentCommit") and self.state.get("bootstrapApproved") is not True:
                return {"status": "not_initialized"}
            try:
                candidate = self.candidate()
            except UpdateError as error:
                if str(error) == "github_request_failed":
                    return self.defer_network_retry(str(error))
                raise
            if candidate["status"] != "candidate":
                return candidate
            downloads = self.control / "downloads"
            private_directory(downloads)
            try:
                if shutil.disk_usage(self.root).free < MAX_ARCHIVE + MIN_FREE:
                    raise UpdateError("insufficient_free_disk_for_release_download")
                with tempfile.TemporaryDirectory(prefix=candidate["commit"] + "-", dir=downloads) as directory:
                    manifest_file, archive = Path(directory) / "manifest.json", Path(directory) / "release.tar.gz"
                    self.download(candidate["assets"]["cms-release.json"], manifest_file, 4 * 1024 * 1024)
                    try:
                        manifest = json.loads(manifest_file.read_text())
                    except (ValueError, UnicodeError) as error:
                        raise UpdateError("incomplete_release_metadata_download") from error
                    validate_manifest(manifest)
                    if manifest["commit"] != candidate["commit"]:
                        raise UpdateError("release_manifest_commit_mismatch")
                    self.download(candidate["assets"]["cms-release.tar.gz"], archive, MAX_ARCHIVE)
                    # Download can outlive a main push. Leave the installed
                    # version alone and let the next check resolve the new head.
                    head = self.main_commit()
                    if head != candidate["commit"]:
                        return {"status": "main_advanced_during_download", "commit": head}
                    return self.apply(archive, manifest)
            except Exception as error:
                code = str(error) if isinstance(error, UpdateError) else "invalid_release_download"
                if (code in {"github_request_failed", "release_download_failed", "incomplete_release_metadata_download", "archive_hash_or_size_mismatch"} or isinstance(error, RuntimeImagePullError)) and not self.state.get("manualRecoveryRequired"):
                    return self.defer_network_retry(code, candidate["commit"])
                if self.state.get("failedCommit") != candidate["commit"]:
                    self.state.update({"status": "failed", "failedCommit": candidate["commit"], "failureCode": code, "lastFailureAt": now()})
                    atomic_json(self.state_file, self.state)
                raise
        finally:
            os.close(lock)


@contextlib.contextmanager
def open_installation_evidence(path):
    """Read only private, operator-owned regular files; never follow a final symlink."""
    descriptor = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(descriptor, "rb") as stream:
        metadata = os.fstat(stream.fileno())
        if not stat.S_ISREG(metadata.st_mode) or metadata.st_uid != os.geteuid() or metadata.st_mode & 0o077:
            raise UpdateError("installation_evidence_not_private")
        yield stream


def installed_release(root):
    """Project matching local updater and frontend evidence without querying GitHub or the runtime."""
    private = root / "private"
    control = private / "updates"
    www = root / "www"
    try:
        for directory in (private, control):
            metadata = directory.lstat()
            if not stat.S_ISDIR(metadata.st_mode) or metadata.st_uid != os.geteuid() or metadata.st_mode & 0o077:
                raise UpdateError("installation_evidence_not_private")
        # Hold the same lock as once() while comparing state and the live link;
        # do not create the lock or wait on an active writer.
        with open_installation_evidence(control / "updater.lock") as lock:
            try:
                fcntl.flock(lock, fcntl.LOCK_SH | fcntl.LOCK_NB)
            except BlockingIOError as error:
                raise UpdateError("installation_update_running") from error
            with open_installation_evidence(control / "state.json") as stream:
                limit = 4 * 1024 * 1024
                raw = stream.read(limit + 1)
            if len(raw) > limit:
                raise UpdateError("installation_state_invalid")
            try:
                state = json.loads(raw)
            except (ValueError, RecursionError) as error:
                raise UpdateError("installation_state_invalid") from error
            if not isinstance(state, dict):
                raise UpdateError("installation_state_invalid")
            if state.get("manualRecoveryRequired") is True:
                raise UpdateError("installation_recovery_required")
            if os.path.lexists(www / "maintenance.enabled"):
                raise UpdateError("installation_maintenance_active")
            commit = state.get("currentCommit")
            if commit is None:
                raise UpdateError("installation_not_initialized")
            if not isinstance(commit, str) or not SHA.fullmatch(commit):
                raise UpdateError("installation_state_invalid")
            current = www / "current"
            if not current.is_symlink() or os.readlink(current) != "releases/" + commit:
                raise UpdateError("installation_release_mismatch")
            releases = www / "releases"
            release = releases / commit
            try:
                if any(not stat.S_ISDIR(path.lstat().st_mode) for path in (www, releases, release)):
                    raise UpdateError("installation_release_missing")
                index = (release / "index.html").lstat()
                if not stat.S_ISREG(index.st_mode) or index.st_size == 0:
                    raise UpdateError("installation_release_missing")
            except FileNotFoundError as error:
                raise UpdateError("installation_release_missing") from error
            return {"status": "installed", "version": CMS_RELEASE_PREFIX + commit, "commit": commit}
    except FileNotFoundError as error:
        raise UpdateError("installation_not_initialized") from error
    except OSError as error:
        raise UpdateError("installation_evidence_unavailable") from error


# Separate the documented operating modes and expose stable results/error codes without private process details.
def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--check", action="store_true", help="Read-only GitHub/current-release inspection")
    mode.add_argument("--installed", action="store_true", help="Read-only local installed CMS version and commit")
    mode.add_argument("--once", action="store_true", help="Apply an eligible release once")
    mode.add_argument("--plan-migrations", action="store_true", help="Read-only exact migration plan; does not authorise or apply it")
    parser.add_argument("--root", type=Path, default=Path("/opt/luminovia-portal"))
    parser.add_argument("--package", type=Path, help="Operator-approved local bootstrap/test package")
    parser.add_argument("--manifest", type=Path, help="External manifest for the local package")
    parser.add_argument("--retry-failed", action="store_true", help="Explicit operator retry of the failed SHA")
    parser.add_argument("--reviewed-migration-plan", type=Path, help="Explicit operator-reviewed private one-shot plan; requires --once and local release")
    parser.add_argument("--plan-output", type=Path, help="Create a new private root-owned plan file instead of printing it")
    parser.add_argument("--history-file", type=Path, help="Read-only JSON version/source snapshot for offline plan construction")
    parser.add_argument("--installed-commit", help="Installed SHA matching --history-file; apply rechecks live state")
    parser.add_argument("--plan-ttl-seconds", type=int, help="Plan lifetime, 60–7200 seconds (default 3600)")
    arguments = parser.parse_args()
    if bool(arguments.package) != bool(arguments.manifest):
        parser.error("Local packages require --package and --manifest together")
    if (arguments.check or arguments.installed) and (arguments.package or arguments.retry_failed or arguments.reviewed_migration_plan):
        parser.error("Read-only inspection cannot apply a local release or reviewed plan")
    if arguments.plan_migrations:
        if not arguments.package or arguments.retry_failed or arguments.reviewed_migration_plan:
            parser.error("--plan-migrations requires a local release and cannot apply or retry")
        if bool(arguments.history_file) != bool(arguments.installed_commit):
            parser.error("Offline planning requires --history-file and --installed-commit together")
    elif arguments.plan_output or arguments.history_file or arguments.installed_commit or arguments.plan_ttl_seconds is not None:
        parser.error("Plan construction options require --plan-migrations")
    if arguments.reviewed_migration_plan and (not arguments.once or not arguments.package):
        parser.error("Reviewed application requires --once --package --manifest --reviewed-migration-plan")
    try:
        if arguments.installed:
            print(json.dumps(installed_release(arguments.root), sort_keys=True))
            return 0
        updater = Updater(arguments.root)
        if arguments.plan_migrations:
            manifest = json.loads(arguments.manifest.read_text(encoding="utf8"))
            history = imported_history(arguments.history_file) if arguments.history_file else None
            plan = updater.make_reviewed_migration_plan(arguments.package, manifest, history=history, installed_commit=arguments.installed_commit, ttl_seconds=arguments.plan_ttl_seconds if arguments.plan_ttl_seconds is not None else 3600)
            plan_hash = updater.write_reviewed_migration_plan(arguments.plan_output, plan) if arguments.plan_output else canonical_digest(plan)
            result = {"status": "migration_plan", "planSha256": plan_hash, "plan": plan}
        elif arguments.check:
            result = updater.candidate()
        else:
            result = updater.once(package=arguments.package, manifest_path=arguments.manifest, retry_failed=arguments.retry_failed, reviewed_migration_plan=arguments.reviewed_migration_plan)
        print(json.dumps(result, sort_keys=True))
        return 0
    except Exception as error:
        code = str(error) if isinstance(error, UpdateError) else "unexpected_update_failure"
        print(json.dumps({"status": "failed", "failureCode": code}, sort_keys=True))
        return 1


if __name__ == "__main__":
    sys.exit(main())
