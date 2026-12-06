/**
 * Database-only point-in-time recovery rehearsal. One networkless container
 * owns the source cluster, its physical base backup, its archived WAL and the
 * restored cluster. No storage objects, server paths or accounts are inputs.
 */
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { candidateDatabaseImage } from "../restore-check.mjs";

const replayFixtureImage = "luminovia-pg-replay:17.12";
const image = process.env.PITR_REHEARSAL_IMAGE ?? candidateDatabaseImage;
if (image !== candidateDatabaseImage && image !== replayFixtureImage) {
    throw new Error("Use the pinned recovery image or the isolated 17.12 replay fixture.");
}
const owner = randomUUID();
const name = `luminovia-pitr-${owner}`;
const label = "org.luminovia.portal.pitr-rehearsal";

/** Run only bounded Docker commands. Log output contains fictional data or no data. */
function docker(args, { input, timeout = 15_000 } = {}) {
    return execFileSync("docker", args, {
        input,
        encoding: "utf8",
        timeout,
        maxBuffer: 64 * 1024,
        stdio: ["pipe", "pipe", "pipe"],
    }).trim();
}

const rehearsal = String.raw`
set -eu
umask 077
export PATH="/usr/lib/postgresql/17/bin:$PATH"
export LC_ALL=C
export PGHOST=/pitr/run/socket
export PGPORT=55432
export PGUSER=postgres
export PGDATABASE=postgres
mkdir -p /pitr/run/source /pitr/run/socket /pitr/run/wal

source=/pitr/run/source
archive=/pitr/run/wal
base=/pitr/run/base
restored=/pitr/run/restored

sql() {
    psql --no-password -X -qAt -v ON_ERROR_STOP=1 "$@"
}

initdb --no-instructions -D "$source" -U postgres --locale=C --encoding=UTF8 \
    --auth-local=trust --auth-host=reject --wal-segsize=1 >/dev/null

cat >> "$source/postgresql.conf" <<'CONF'
listen_addresses = ''
port = 55432
unix_socket_directories = '/pitr/run/socket'
shared_buffers = '16MB'
max_connections = 8
track_commit_timestamp = on
wal_level = replica
archive_mode = on
# Repeated archive callbacks may only accept identical completed bytes.
archive_command = 'set -e; dest=/pitr/run/wal/%f; if test -f "$dest"; then cmp -s "%p" "$dest"; else cp -- "%p" "$dest.tmp" && mv -- "$dest.tmp" "$dest"; fi'
CONF

pg_ctl -D "$source" -l /pitr/run/source.log -w -t 25 start >/dev/null
test "$(sql -c 'show listen_addresses')" = ""
version="$(sql -c 'show server_version_num')"
case "$version" in
    17[0-9][0-9][0-9][0-9]) ;;
    *) exit 1 ;;
esac
test "$version" -ge 170000
test "$version" -lt 180000

sql -c "create table public.pitr_fixture(id integer primary key, witness text not null); insert into public.pitr_fixture values (1,'base');"
# A detached physical backup without bundled WAL makes the archive mandatory.
# Verify the backup manifest and its WAL range before reusing its bytes.
pg_basebackup --no-password --pgdata="$base" --checkpoint=fast --wal-method=none \
    --manifest-checksums=SHA256
test -s "$base/backup_manifest"
test "$(find "$base/pg_wal" -maxdepth 1 -type f | wc -l)" = 0

sql -c "insert into public.pitr_fixture values (2,'keep');"
sql -c "begin; delete from public.pitr_fixture where id=1; insert into public.pitr_fixture values (3,'discard'); commit;"
test "$(sql -c "select string_agg(witness, ',' order by id) from public.pitr_fixture")" = "keep,discard"

# Pick a strict midpoint between two actual transaction commit timestamps.
# Recovery must replay the insert after the base and stop before the later delete.
target="$(sql -c "
  with commits as (
    select
      pg_xact_commit_timestamp((select xmin from public.pitr_fixture where id=2)) as kept,
      pg_xact_commit_timestamp((select xmin from public.pitr_fixture where id=3)) as discarded
  ), point as (
    select kept, discarded, kept + (discarded-kept)/2 as middle from commits
  )
  select to_char(middle at time zone 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"+00:00\"')
  from point where kept < middle and middle < discarded;
")"
test -n "$target"
case "$target" in
    ????-??-??T??:??:??.??????+00:00) ;;
    *) exit 1 ;;
esac

required_wal="$(sql -c "select pg_walfile_name(pg_current_wal_insert_lsn())")"
sql -c "select pg_switch_wal()" >/dev/null
# Archive publication is asynchronous. Wait only for this exact completed segment.
for attempt in $(seq 1 50); do
    test ! -s "$archive/$required_wal" || break
    sleep 0.2
done
test -s "$archive/$required_wal"
pg_verifybackup --wal-directory="$archive" "$base" >/dev/null
archived_count="$(find "$archive" -maxdepth 1 -type f -name '????????????????????????' | wc -l)"
test "$archived_count" -ge 2

pg_ctl -D "$source" -m fast -w -t 25 stop >/dev/null
cp -a -- "$base" "$restored"
cat >> "$restored/postgresql.conf" <<CONF
archive_mode = off
archive_command = ''
restore_command = 'cp -- /pitr/run/wal/%f %p'
recovery_target_time = '$target'
recovery_target_inclusive = true
recovery_target_action = promote
CONF
touch "$restored/recovery.signal"
pg_ctl -D "$restored" -l /pitr/run/restore.log -w -t 25 start >/dev/null

for attempt in $(seq 1 50); do
    recovered="$(sql -c 'select not pg_is_in_recovery()' 2>/dev/null || true)"
    test "$recovered" != t || break
    sleep 0.2
done
test "$recovered" = "t"
test "$(sql -c "select string_agg(witness, ',' order by id) from public.pitr_fixture")" = "base,keep"
test "$(sql -c "select count(*) from public.pitr_fixture where id=3")" = "0"
pg_ctl -D "$restored" -m fast -w -t 25 stop >/dev/null

printf '{"status":"passed","scope":"database_only","serverVersionNum":%s,"recoveryTargetUtc":"%s","archivedWalSegments":%s,"baseBackupVerified":true,"postBackupCommitReplayed":true,"laterTransactionExcluded":true,"promotedAfterTarget":true,"filesystemReconciled":false}\n' \
    "$version" "$target" "$archived_count"
`;

// Bind the run to the local image ID resolved from the reviewed reference. The
// runner never pulls an image or mounts a host directory/volume.
const imageId = docker(["image", "inspect", "--format", "{{.Id}}", image]);
assert.match(imageId, /^sha256:[0-9a-f]{64}$/);
let evidence;
try {
    evidence = JSON.parse(docker([
        "run", "--rm", "--pull=never", "--name", name,
        "--label", `${label}=${owner}`,
        "--network", "none", "--read-only", "--init",
        "--memory", "512m", "--pids-limit", "64", "--cap-drop", "ALL",
        "--security-opt", "no-new-privileges",
        "--tmpfs", "/pitr:rw,nosuid,nodev,noexec,size=384m,mode=1777",
        "--user", "postgres", "--entrypoint", "/usr/bin/timeout", "-i",
        imageId, "-s", "TERM", "-k", "5", "125", "/bin/sh", "-s",
    ], { input: rehearsal, timeout: 145_000 }));
} finally {
    // A client timeout can leave the daemon's process running. Only remove the
    // exact generated container name with this run's ownership label.
    const leftover = docker([
        "container", "ls", "--all", "--no-trunc", "--format", "{{.ID}}",
        "--filter", `name=^/${name}$`, "--filter", `label=${label}=${owner}`,
    ]);
    if (leftover) {
        assert.match(leftover, /^[0-9a-f]{64}$/);
        docker(["container", "rm", "--force", leftover]);
    }
}
assert.equal(evidence.status, "passed");
assert.equal(evidence.scope, "database_only");
assert.equal(evidence.filesystemReconciled, false);
assert.equal(evidence.baseBackupVerified, true);
assert.equal(evidence.postBackupCommitReplayed, true);
assert.equal(evidence.laterTransactionExcluded, true);
assert.equal(evidence.promotedAfterTarget, true);
assert.ok(Number.isInteger(evidence.archivedWalSegments) && evidence.archivedWalSegments >= 2);
assert.match(evidence.recoveryTargetUtc, /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{6}\+00:00$/);
if (image === replayFixtureImage) assert.equal(evidence.serverVersionNum, 170012);
console.log(JSON.stringify({
    ...evidence,
    imageMode: image === replayFixtureImage ? "local_replay_fixture" : "pinned_recovery_image",
    imageId,
}));
