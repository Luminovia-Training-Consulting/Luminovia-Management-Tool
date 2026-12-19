//! Raw DDL and container-piped psql statements for `restore_check` and `pitr`.

// DDL executed via `docker exec ... psql` to create the ephemeral restore operator role.
const CREATE_OPERATOR_ROLE_TEMPLATE: &str = "create role {operator} with login superuser";

// DDL line emitted by `pg_dumpall --roles-only` for the bootstrap superuser role.
pub(super) const BOOTSTRAP_SUPABASE_ADMIN_ROLE_DDL: &str = "CREATE ROLE supabase_admin;";

// DDL templates matching `pg_dumpall --roles-only` lines for the ephemeral restore operator role.
const ROLE_CREATE_DDL_TEMPLATE: &str = "CREATE ROLE {role};";
const ROLE_ALTER_DDL_PREFIX_TEMPLATE: &str = "ALTER ROLE {role} ";

pub(super) fn create_operator_role_sql(operator: &str) -> String {
    CREATE_OPERATOR_ROLE_TEMPLATE.replace("{operator}", operator)
}

pub(super) fn is_role_ddl_for(line: &str, role: &str) -> bool {
    line == ROLE_CREATE_DDL_TEMPLATE.replace("{role}", role)
        || line.starts_with(&ROLE_ALTER_DDL_PREFIX_TEMPLATE.replace("{role}", role))
}

// Shell script with psql DDL/DML/catalog queries piped into an isolated networkless Postgres container and pinned by tests.
pub(crate) const PITR_REHEARSAL_SCRIPT: &str = r#"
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
sql -c "select pg_sleep(0.05);" >/dev/null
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
"#;
