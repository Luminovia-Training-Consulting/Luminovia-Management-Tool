#!/usr/bin/env python3
"""Check the development CMS release and optionally recover a verified stateless container."""

import argparse
import contextlib
import datetime as dt
import fcntl
import json
import os
from pathlib import Path
import re
import smtplib
import ssl
import stat
import subprocess
import sys
import tempfile
import urllib.request
from email.message import EmailMessage

ROOT = Path("/opt/luminovia-portal")
ORIGIN = "https://cms.luminovia.org"
MAINTENANCE_LOCK = Path("/run/lock/luminovia-maintenance.lock")
REBOOT_PENDING = Path("/run/luminovia-reboot-pending")
DOCKER = ("/usr/bin/docker", "--host", "unix:///var/run/docker.sock")
SHA = re.compile(r"[0-9a-f]{40}")
DOCKER_ID = re.compile(r"[0-9a-f]{64}")
EMAIL = re.compile(r"[A-Za-z0-9_+.%-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}")
SMTP_HOST = re.compile(r"(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z]{2,63}")
MAX_BYTES = 2 * 1024 * 1024
ALERT_AFTER = 3
DRIFT_AFTER = dt.timedelta(hours=2)
RESTART_COOLDOWN = dt.timedelta(hours=6)
STATE_NAME = "status.json"
RECOVERY_CONTAINER = "luminovia-supabase-api-gw-1"
RECOVERABLE_RELEASE_STATES = {"current", "waiting_for_install", "waiting_for_release"}


class MonitorError(Exception):
    """Report a stable operational code without including exception details."""


class NoRedirect(urllib.request.HTTPRedirectHandler):
    """Never pass a probe header to any redirect target."""

    def redirect_request(self, request, response, code, message, headers, new_url):
        return None


def timestamp(value):
    """Parse only persisted timezone-aware timestamps."""
    if not isinstance(value, str):
        raise MonitorError("monitor_state_invalid")
    try:
        result = dt.datetime.fromisoformat(value)
    except ValueError as error:
        raise MonitorError("monitor_state_invalid") from error
    if result.tzinfo is None:
        raise MonitorError("monitor_state_invalid")
    return result


def commit(value):
    """Accept only a full public source identity from the updater."""
    return value if isinstance(value, str) and SHA.fullmatch(value) else None


def limited_file(path, *, private=True, limit=MAX_BYTES):
    """Read an owned regular file without following its final path component."""
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, "rb") as stream:
        metadata = os.fstat(stream.fileno())
        forbidden = 0o077 if private else 0o022
        if (
            not stat.S_ISREG(metadata.st_mode)
            or metadata.st_uid != os.geteuid()
            or metadata.st_mode & forbidden
        ):
            raise MonitorError("unsafe_monitor_input")
        value = stream.read(limit + 1)
    if len(value) > limit:
        raise MonitorError("monitor_input_too_large")
    return value


def read_object(path, *, missing=False):
    """Load bounded JSON, treating only a genuinely absent optional file as absent."""
    try:
        raw = limited_file(path)
    except FileNotFoundError:
        if missing:
            return {}
        raise
    try:
        data = json.loads(raw)
    except (ValueError, RecursionError) as error:
        raise MonitorError("monitor_state_invalid") from error
    if not isinstance(data, dict):
        raise MonitorError("monitor_state_invalid")
    return data


def write_state(directory, value):
    """Persist incident identity and restart attempts before performing side effects."""
    with tempfile.NamedTemporaryFile(mode="w", dir=directory, delete=False) as output:
        temporary = Path(output.name)
        try:
            json.dump(value, output, sort_keys=True)
            output.write("\n")
            output.flush()
            os.fsync(output.fileno())
            os.replace(temporary, directory / STATE_NAME)
        finally:
            temporary.unlink(missing_ok=True)
    fd = os.open(directory, os.O_RDONLY | os.O_DIRECTORY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


@contextlib.contextmanager
def shared_lock(path, *, create=False):
    """Take a finite exclusive lock only on the expected owned regular lock file."""
    flags = os.O_RDWR | os.O_NOFOLLOW | os.O_NONBLOCK
    if create:
        flags |= os.O_CREAT
    try:
        fd = os.open(path, flags, 0o600)
    except FileNotFoundError:
        yield False
        return
    try:
        info = os.fstat(fd)
        if (
            not stat.S_ISREG(info.st_mode)
            or info.st_uid != os.geteuid()
            or info.st_mode & 0o022
            or info.st_nlink != 1
        ):
            raise MonitorError("unsafe_monitor_lock")
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            yield False
        else:
            yield True
    finally:
        os.close(fd)


def updater_status(root, option):
    """Use the installed updater's read-only interface and keep only known fields."""
    controller = root / "control/updater.py"
    if controller.parent.is_symlink():
        raise MonitorError("unsafe_monitor_controller")
    metadata = controller.lstat()
    if (
        not stat.S_ISREG(metadata.st_mode)
        or metadata.st_uid != os.geteuid()
        or metadata.st_mode & 0o022
    ):
        raise MonitorError("unsafe_monitor_controller")
    try:
        process = subprocess.run(
            ["/usr/bin/python3", "-I", str(controller), option, "--root", str(root)],
            capture_output=True, timeout=70,
        )
        obj = json.loads(process.stdout) if len(process.stdout) <= 64 * 1024 else {}
    except (OSError, ValueError, RecursionError, subprocess.SubprocessError):
        return {}
    if not isinstance(obj, dict):
        return {}
    if process.returncode:
        return {"status": "unavailable", "failureCode": obj.get("failureCode")}
    return {"status": obj.get("status"), "commit": commit(obj.get("commit"))}


def probe(url, *, key=None, limit=MAX_BYTES):
    """Read a bounded successful HTTPS response from a fixed development endpoint."""
    headers = {"Cache-Control": "no-cache", "User-Agent": "Luminovia-Deployment-Monitor/1"}
    if key is not None:
        headers["apikey"] = key
    try:
        opener = urllib.request.build_opener(NoRedirect())
        with opener.open(urllib.request.Request(url, headers=headers), timeout=8) as response:
            if response.status == 200:
                body = response.read(limit + 1)
                if len(body) <= limit:
                    return body
    except (OSError, ValueError):
        pass
    return None


def internal_rest_ready(body):
    """Recognize the bounded read-only capability projection of the internal CMS."""
    try:
        result = json.loads(body)
    except (TypeError, ValueError, RecursionError):
        return False
    return (isinstance(result, dict) and result.get("edition") == "internal"
            and result.get("licence_status") == "not-required")


def health(root, installed):
    """Check the exact frontend, Auth and the database-backed REST route."""
    body = probe(ORIGIN)
    frontend = "unreachable" if body is None else "unverified"
    if body is not None and installed:
        try:
            expected = limited_file(root / "www/releases" / installed / "index.html", private=False)
            frontend = "ok" if expected and expected == body else "drift"
        except (MonitorError, OSError):
            frontend = "unverified"
    try:
        env = limited_file(root / "private/selfhost.env").decode("utf-8")
        keys = re.findall(r"^SUPABASE_PUBLISHABLE_KEY=(.*)$", env, re.MULTILINE)
        key = keys[0].strip().strip("\"'") if len(keys) == 1 else ""
        if not re.fullmatch(r"sb_publishable_[A-Za-z0-9_-]+", key):
            raise MonitorError("missing_public_health_configuration")
    except (MonitorError, OSError, UnicodeError):
        api = "unverified"
        rest = "unverified"
    else:
        api = "ok" if probe(ORIGIN + "/backend/auth/v1/health", key=key) is not None else "unreachable"
        capabilities = probe(ORIGIN + "/backend/rest/v1/rpc/installation_capabilities", key=key, limit=4096)
        rest = "ok" if internal_rest_ready(capabilities) else "unreachable"
    return {"frontend": frontend, "auth": api, "rest": rest}


def release_state(installed, candidate, updater):
    """Project release progress without labelling an unmerged, waiting or held SHA installed."""
    if updater.get("manualRecoveryRequired") is True:
        return "operator_recovery_required"
    if installed.get("failureCode") == "installation_release_mismatch":
        return "installed_release_drift"
    status = candidate.get("status")
    if status == "failed_release_suppressed":
        if (
            candidate.get("commit") == updater.get("failedCommit")
            and updater.get("failureCode") == "migration_requires_operator_review"
        ):
            return "waiting_for_migration_review"
        return "update_failed"
    if installed.get("status") != "installed" or not installed.get("commit"):
        return "installation_unverified"
    if not candidate.get("commit"):
        return "release_check_unavailable"
    if status == "current" and candidate["commit"] != installed["commit"]:
        return "installation_unverified"
    return {
        "current": "current",
        "candidate": "waiting_for_install",
        "waiting_for_main_release": "waiting_for_release",
    }.get(status, "release_check_unavailable")


def unhealthy_gateway():
    """Read only the known stateless gateway identity and Docker health fields."""
    fmt = (
        '{{.Id}}\n{{index .Config.Labels "com.docker.compose.project"}}\n'
        '{{index .Config.Labels "com.docker.compose.service"}}\n'
        '{{.State.Status}}\n{{if .State.Health}}{{.State.Health.Status}}{{end}}'
    )
    try:
        out = subprocess.run(
            [*DOCKER, "inspect", "--type", "container", "--format", fmt, RECOVERY_CONTAINER],
            capture_output=True, check=True, text=True, timeout=8,
        ).stdout.split("\n")
    except (OSError, subprocess.SubprocessError):
        return None
    if len(out) != 6 or not DOCKER_ID.fullmatch(out[0]) or out[1:3] != ["luminovia-supabase", "api-gw"]:
        return None
    # Docker's restart policy already handles a process exit. Planned stops,
    # crashes, missing containers and an in-progress restart need inspection.
    if out[3] == "running" and out[4] == "unhealthy":
        return out[0]
    return None


def maintenance_active(root, updater):
    """Recognize the running application's maintenance and host reboot fences."""
    return (
        os.path.lexists(root / "www/maintenance.enabled")
        or os.path.lexists(REBOOT_PENDING)
        or updater.get("manualRecoveryRequired") is True
    )


def auth_gateway_unreachable(checks):
    return checks.get("frontend") == "ok" and checks.get("auth") == "unreachable"


def recover(root, directory, state, now):
    """Restart the exact unhealthy stateless gateway once under the host lock."""
    if (
        root != ROOT or state["installedCommit"] is None
        or state["status"] not in RECOVERABLE_RELEASE_STATES
        or not auth_gateway_unreachable(state["health"])
    ):
        return
    incident_id = state["incident"]["key"] + ":" + state["incident"]["firstSeen"]
    previous = state["lastRecovery"].get("api-gw")
    if previous and (
        previous.get("incident") == incident_id
        or now - timestamp(previous.get("at")) < RESTART_COOLDOWN
    ):
        return
    with shared_lock(MAINTENANCE_LOCK) as locked:
        if not locked or maintenance_active(root, read_object(root / "private/updates/state.json")):
            return
        current = updater_status(root, "--installed")
        if current.get("status") != "installed" or current.get("commit") != state["installedCommit"]:
            return
        if not auth_gateway_unreachable(health(root, state["installedCommit"])):
            return
        target = unhealthy_gateway()
        if not target:
            return
        # Consume the attempt before Docker. A crash or ambiguous response
        # cannot turn the next observation into another restart.
        state["lastRecovery"]["api-gw"] = {
            "at": now.isoformat(),
            "incident": incident_id,
            "result": "requested",
        }
        write_state(directory, state)
        try:
            subprocess.run(
                [*DOCKER, "restart", "--time", "10", target],
                capture_output=True, check=True, timeout=25,
            )
        except (OSError, subprocess.SubprocessError):
            state["lastRecovery"]["api-gw"]["result"] = "restart_failed"


def notify(directory, state):
    """Record a private incident and optionally send one bounded TLS SMTP alert."""
    if not os.path.lexists(directory / "smtp.json"):
        return "journal_only"
    try:
        config = read_object(directory / "smtp.json")
        required = {"host", "username", "password", "recipient"}
        if set(config) != required or not all(
            isinstance(value, str) and 0 < len(value) <= 512 for value in config.values()
        ):
            return "notification_configuration_invalid"
        if not SMTP_HOST.fullmatch(config["host"]) or not all(EMAIL.fullmatch(config[key]) for key in ("username", "recipient")):
            return "notification_configuration_invalid"
        if any(ord(character) < 32 or ord(character) == 127 for character in config["password"]):
            return "notification_configuration_invalid"
        message = EmailMessage()
        message["From"] = config["username"]
        message["To"] = config["recipient"]
        message["Subject"] = (
            "Luminovia CMS migration review required"
            if state["incident"]["kind"] == "waiting_for_migration_review"
            else "Luminovia CMS deployment alert"
        )
        message.set_content(json.dumps({
            "checkedAt": state["checkedAt"],
            "status": state["incident"]["kind"],
            "installedCommit": state["installedCommit"],
            "desiredCommit": state["desiredCommit"],
            "lastFailedCommit": state["lastFailedCommit"],
            "health": state["health"],
        }, sort_keys=True, indent=2))
        with smtplib.SMTP_SSL(config["host"], 465, timeout=8, context=ssl.create_default_context()) as server:
            server.login(config["username"], config["password"])
            server.send_message(message)
    except (MonitorError, OSError, smtplib.SMTPException, UnicodeError, ValueError):
        return "notification_failed"
    return "sent"


def observe(root, previous, now):
    """Compare local evidence, exact GitHub target and independently probed health."""
    journal = read_object(root / "private/updates/state.json", missing=True)
    fenced = maintenance_active(root, journal)
    installed = updater_status(root, "--installed")
    candidate = updater_status(root, "--check") if not fenced else {}
    installed_commit = installed.get("commit") if installed.get("status") == "installed" else None
    release = release_state(installed, candidate, journal)
    checks = {"frontend": "not_checked", "auth": "not_checked", "rest": "not_checked"} if fenced else health(root, installed_commit)
    if fenced and release != "operator_recovery_required":
        release = "maintenance"
    if not fenced and checks["frontend"] == "drift":
        release = "installed_release_drift"

    kind = None
    if release in {"waiting_for_install", "waiting_for_release"}:
        kind = "deployment_behind"
    elif release in {
        "operator_recovery_required",
        "update_failed",
        "installed_release_drift",
        "installation_unverified",
        "release_check_unavailable",
        "waiting_for_migration_review",
    }:
        kind = release
    if not fenced and checks["frontend"] == "unreachable":
        kind = "frontend_unreachable"
    elif not fenced and checks["auth"] == "unreachable":
        kind = "auth_unreachable"
    elif not fenced and checks.get("rest") == "unreachable":
        kind = "rest_unreachable"
    elif not fenced and "unverified" in checks.values() and kind is None:
        kind = "health_unverified"

    desired = candidate.get("commit")
    target = desired if kind in {"waiting_for_migration_review", "update_failed"} else None
    key = f"{kind}:{target or '-'}:{installed_commit or '-'}"
    old = previous.get("incident")
    incident = None
    if kind:
        if isinstance(old, dict) and old.get("key") == key:
            incident = dict(old, count=min(int(old["count"]) + 1, 1000))
        else:
            incident = {
                "key": key, "kind": kind, "firstSeen": now.isoformat(),
                "count": 1, "notification": None,
            }

    last = journal.get("lastSuccessAt")
    try:
        last = timestamp(last).isoformat()
    except MonitorError:
        last = None
    recoveries = previous.get("lastRecovery", {})
    if not isinstance(recoveries, dict) or any(
        service != "api-gw" or not isinstance(attempt, dict)
        for service, attempt in recoveries.items()
    ):
        raise MonitorError("monitor_state_invalid")
    return {
        "checkedAt": now.isoformat(),
        "status": release,
        "installedCommit": installed_commit,
        "desiredCommit": desired,
        "lastFailedCommit": commit(journal.get("failedCommit")),
        "lastSuccessfulInstallAt": last,
        "health": checks,
        "incident": incident,
        "lastRecovery": recoveries,
    }


def once(root, directory, recover_stateless, now):
    """Observe, optionally recover and record one deduplicated alert per incident."""
    previous = read_object(directory / STATE_NAME, missing=True)
    state = observe(root, previous, now)
    incident = state["incident"]
    if incident is not None:
        kind = incident["kind"]
        if recover_stateless and kind == "auth_unreachable" and incident["count"] >= 2:
            recover(root, directory, state, now)
        if kind == "deployment_behind":
            alert = now - timestamp(incident["firstSeen"]) >= DRIFT_AFTER
        else:
            alert = kind in {
                "operator_recovery_required", "waiting_for_migration_review", "update_failed",
            } or incident["count"] >= ALERT_AFTER
        if alert and incident["notification"] is None:
            # Do not retry a possibly accepted SMTP transaction after a crash.
            incident["notification"] = "claimed"
            write_state(directory, state)
            incident["notification"] = notify(directory, state)
            print(json.dumps({
                "event": "deployment_alert",
                "incident": kind,
                "delivery": incident["notification"],
            }), file=sys.stderr)
    write_state(directory, state)
    return state


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--once", action="store_true", help="Run one bounded observation")
    mode.add_argument("--status", action="store_true", help="Print recorded private status without making network calls")
    parser.add_argument("--recover-stateless", action="store_true", help="Allow one safe stateless restart per incident")
    options = parser.parse_args()
    if options.status and options.recover_stateless:
        parser.error("--status cannot recover services")
    directory = ROOT / "private/deployment-monitor"
    try:
        if options.once:
            directory.mkdir(mode=0o700, exist_ok=True)
        for path in (directory.parent, directory):
            metadata = path.lstat()
            if not stat.S_ISDIR(metadata.st_mode) or metadata.st_uid != os.geteuid() or metadata.st_mode & 0o077:
                raise MonitorError("unsafe_monitor_directory")
        if options.status:
            print(json.dumps(read_object(directory / STATE_NAME), sort_keys=True))
        else:
            with shared_lock(directory / "monitor.lock", create=True) as locked:
                result = once(ROOT, directory, options.recover_stateless, dt.datetime.now(dt.timezone.utc)) if locked else {"status": "monitor_busy"}
                print(json.dumps(result, sort_keys=True))
    except (MonitorError, OSError, ValueError, TypeError, KeyError) as error:
        code = str(error) if isinstance(error, MonitorError) else "monitor_evidence_unavailable"
        print(json.dumps({"status": "failed", "failureCode": code}))
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
