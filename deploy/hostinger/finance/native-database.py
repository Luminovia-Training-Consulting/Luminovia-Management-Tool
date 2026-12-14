"""Root-only KVM preflight. Never opens the gate or changes database policy."""
import argparse
import grp
import json
import os
from pathlib import Path
import pwd
import re
import stat
import subprocess
import sys

DB = "luminovia-supabase-db-1"
GATE = Path("/run/luminovia-postgres")
SOCKETS = GATE / "socket"
SOCKET = ".s.PGSQL.5432"
GROUP = "luminovia-db-clients"
INTERNAL = "/var/run/postgresql"
EXTRA = "/run/luminovia-postgres"
IMAGE = "supabase/postgres:17.12.0.000@sha256:8630950b489ecc70563300180287a98c192a4a48f5ae00b4febdaeea1abe85de"
COMMAND = ["postgres", "-c", "config_file=/etc/postgresql/postgresql.conf",
           "-c", "log_min_messages=fatal", "-c", "shared_buffers=128MB",
           "-c", "work_mem=4MB", "-c", "maintenance_work_mem=64MB", "-c", "max_connections=60"]
RESERVED = {"postgres", "supabase_admin", "anon", "authenticated", "authenticator", "service_role"}


class Refused(Exception):
    pass


def require(ok, message):
    if not ok:
        raise Refused(message)


def docker(*args, data=None):
    # The host operator supplies no password or connection string. Never print
    # raw Docker metadata, psql diagnostics or environment variables.
    result = subprocess.run(
        ["/usr/bin/docker", "--host=unix:///var/run/docker.sock", *args],
        env={"PATH": "/usr/bin:/bin", "HOME": "/root", "LC_ALL": "C"},
        input=data, capture_output=True, timeout=15, check=True, text=True,
    )
    return result.stdout.strip()


def inspect(field):
    return json.loads(docker("inspect", "--type=container", "--format", "{{json ." + field + "}}", DB))


def ownership(path, uid, gid, mode, kind=stat.S_ISDIR):
    info = path.lstat()
    require(kind(info.st_mode) and info.st_uid == uid and info.st_gid == gid
            and stat.S_IMODE(info.st_mode) == mode, "unexpected owner, mode or file type")
    require(not {"system.posix_acl_access", "system.posix_acl_default"}.intersection(
        os.listxattr(path, follow_symlinks=False)), "unexpected access control list")


def server(expanded):
    require(inspect("Config.Image") == IMAGE, "review PostgreSQL image before enabling socket")
    expected = COMMAND + (["-c", f"unix_socket_directories={INTERNAL},{EXTRA}"] if expanded else [])
    require(inspect("Config.Cmd") == expected and inspect("State.Health.Status") == "healthy",
            "expected healthy server and reviewed PostgreSQL command")
    require(inspect("Config.Labels").get("com.docker.compose.project") == "luminovia-supabase"
            and inspect("Config.Labels").get("com.docker.compose.service") == "db",
            "unexpected Compose service")
    pid = int(inspect("State.Pid"))
    require(pid > 1, "database unavailable")
    for mapping in ("uid_map", "gid_map"):
        require(Path(f"/proc/{pid}/{mapping}").read_text().split() == ["0", "0", "4294967295"],
                "remapped Docker identities require separate review")
    mounts = [m for m in inspect("Mounts") if m["Destination"] == EXTRA or m["Source"] == str(SOCKETS)]
    if expanded:
        require(len(mounts) == 1 and mounts[0]["Type"] == "bind" and mounts[0]["RW"]
                and mounts[0]["Destination"] == EXTRA and mounts[0]["Source"] == str(SOCKETS),
                "unexpected database socket mount")
    else:
        require(not mounts, "unexpected existing database socket mount")
    uid = int(docker("exec", DB, "id", "-u", "postgres"))
    actual = int(docker("exec", DB, "stat", "-c", "%u", f"{INTERNAL}/{SOCKET}"))
    require(uid == actual and 0 < uid < 65534, "unexpected PostgreSQL process identity")
    return uid, pid


def policy(logins, expanded):
    require(1 <= len(logins) <= 24 and len(set(logins)) == len(logins)
            and all(re.fullmatch(r"[a-z][a-z0-9_]{0,62}", name) and not name.startswith("pg_")
                    and name not in RESERVED for name in logins), "invalid dedicated login inventory")
    # pg_hba_file_rules describes the files on disk. Refuse includes and files
    # modified after startup instead of relying on an unconfirmed reload.
    directories = f"{INTERNAL},{EXTRA}" if expanded else INTERNAL
    sql = f"""
    begin read only;
    set local search_path=pg_catalog;
    select current_database()='postgres' and current_user='supabase_admin'
      and current_setting('server_version_num')::integer between 170000 and 179999
      and current_setting('port')='5432' and current_setting('unix_socket_group')=''
      and current_setting('unix_socket_directories')='{directories}'
      and current_setting('password_encryption')='scram-sha-256'
      and current_setting('cron.use_background_workers',true)='on'
      and (pg_stat_file(current_setting('hba_file'))).modification <= pg_postmaster_start_time()
      and not exists(select from pg_hba_file_rules where error is not null
                     or file_name is distinct from current_setting('hba_file'))
      and exists(select from pg_hba_file_rules where type='local' and database=array['all']
                 and user_name=array['all'] and auth_method='scram-sha-256')
      and not exists(select from pg_hba_file_rules where type='local' and
        (auth_method is distinct from 'scram-sha-256'
         and not (auth_method='reject' and database=array['replication'])))
      and not exists(select from pg_authid where rolname in('postgres','supabase_admin')
          and (not rolcanlogin or coalesce(rolpassword,'') not like 'SCRAM-SHA-256$%'))
      and not exists(select from unnest(string_to_array(:'inventory',',')) requested(name)
        where not exists(select from pg_authid r where r.rolname=requested.name and r.rolcanlogin
          and not(r.rolsuper or r.rolcreatedb or r.rolcreaterole or r.rolreplication or r.rolinherit or r.rolbypassrls)
          and r.rolpassword like 'SCRAM-SHA-256$%' and (r.rolvaliduntil is null or r.rolvaliduntil>now())
          and has_database_privilege(r.oid,current_database(),'CONNECT')
          and not exists(select from pg_auth_members m join pg_roles g on g.oid=m.roleid
             where m.roleid=r.oid or (m.member=r.oid and (m.admin_option or m.inherit_option
                or not m.set_option or g.rolname not in('authenticated','service_role'))))));
    rollback;
    """
    ok = docker("exec", "-i", DB, "psql", "-XwqAt", "-h", INTERNAL, "-p", "5432",
                "-U", "supabase_admin", "-d", "postgres", "-v", "ON_ERROR_STOP=1",
                "-v", "inventory=" + ",".join(logins), data=sql)
    require(ok == "t", "local SCRAM, pg_cron, HBA freshness or login checks failed")


def guard():
    parser = argparse.ArgumentParser(description=__doc__)
    phase = parser.add_mutually_exclusive_group(required=True)
    phase.add_argument("--prepare", action="store_true", help="create a closed runtime directory")
    phase.add_argument("--verify", action="store_true", help="verify the overlay behind the closed gate")
    phase.add_argument("--check", action="store_true", help="audit a previously approved socket")
    parser.add_argument("logins", nargs="+", help="all configured dedicated PostgreSQL login names")
    args = parser.parse_args()
    require(os.geteuid() == 0, "root operator required")
    group = grp.getgrnam(GROUP)
    gid = group.gr_gid
    require(gid not in (0, 65534) and not group.gr_mem and
            not any(p.pw_gid == gid for p in pwd.getpwall()), "use a dedicated empty socket group")
    run = Path("/run").lstat()
    require(stat.S_ISDIR(run.st_mode) and run.st_uid == 0 and not run.st_mode & 0o022,
            "unsafe runtime root")
    uid, pid = server(not args.prepare)
    policy(args.logins, not args.prepare)
    if args.prepare:
        # Never change an existing directory, never unlink stale sockets.
        os.umask(0o077)
        GATE.mkdir(mode=0o700)
        os.chown(GATE, 0, gid, follow_symlinks=False)
        ownership(GATE, 0, gid, 0o700)
        SOCKETS.mkdir(mode=0o700)
        os.chown(SOCKETS, uid, gid, follow_symlinks=False)
        os.chmod(SOCKETS, 0o2710)
    ownership(GATE, 0, gid, 0o710 if args.check else 0o700)
    ownership(SOCKETS, uid, gid, 0o2710)
    entries = {p.name for p in SOCKETS.iterdir()}
    if args.prepare:
        require(not entries, "expected empty socket directory")
    else:
        require(entries == {SOCKET, SOCKET + ".lock"}, "unexpected socket directory contents")
        info = (SOCKETS / SOCKET).lstat()
        require(stat.S_ISSOCK(info.st_mode) and info.st_uid == uid and info.st_gid == gid
                and info.st_mode & stat.S_IWGRP, "invalid socket owner or permissions")
        lock = (SOCKETS / (SOCKET + ".lock")).lstat()
        require(stat.S_ISREG(lock.st_mode) and lock.st_uid == uid and not lock.st_mode & 0o077,
                "invalid PostgreSQL lock file")
        inside = docker("exec", DB, "stat", "-c", "%d:%i", f"{EXTRA}/{SOCKET}")
        require(inside == f"{info.st_dev}:{info.st_ino}", "socket identity changed")
    require(inspect("State.Pid") == pid, "database changed during inspection")
    print("Native database socket checks passed. Client access unchanged.")


if __name__ == "__main__":
    try:
        guard()
    except Refused as failure:
        sys.exit(str(failure))
    except (OSError, KeyError, ValueError, TypeError, subprocess.SubprocessError):
        sys.exit("Socket preflight unavailable. Keep native services stopped.")
