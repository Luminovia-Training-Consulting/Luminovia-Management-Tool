//! Database-only point-in-time recovery (PITR) rehearsal in an isolated networkless container.
use super::backup::{
    CANDIDATE_DATABASE_IMAGE, CommandOptions, collect_command, is_lower_hex, random_uuid_v4,
};
use serde_json::Value;
use std::{path::Path, time::Duration};

pub(crate) const REPLAY_FIXTURE_IMAGE: &str = "luminovia-pg-replay:17.12";
pub(crate) const PITR_LABEL: &str = "org.luminovia.portal.pitr-rehearsal";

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

pub(crate) fn select_pitr_image(requested: Option<&str>) -> Result<&str, String> {
    let image = requested.unwrap_or(CANDIDATE_DATABASE_IMAGE);
    if image != CANDIDATE_DATABASE_IMAGE && image != REPLAY_FIXTURE_IMAGE {
        return Err(
            "Use the pinned recovery image or the isolated 17.12 replay fixture.".to_string(),
        );
    }
    Ok(image)
}

pub(crate) fn is_valid_image_id(image_id: &str) -> bool {
    image_id
        .strip_prefix("sha256:")
        .is_some_and(|hex| is_lower_hex(hex, 64))
}

pub(crate) fn is_valid_container_id(container_id: &str) -> bool {
    is_lower_hex(container_id, 64)
}

pub(crate) fn is_valid_recovery_target_utc(target: &str) -> bool {
    let bytes = target.as_bytes();
    if bytes.len() != 32 {
        return false;
    }
    let digit_positions = [
        0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18, 20, 21, 22, 23, 24, 25,
    ];
    if !digit_positions.iter().all(|&i| bytes[i].is_ascii_digit()) {
        return false;
    }
    bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[10] == b'T'
        && bytes[13] == b':'
        && bytes[16] == b':'
        && bytes[19] == b'.'
        && &target[26..] == "+00:00"
}

pub(crate) fn build_pitr_docker_run_args(name: &str, owner: &str, image_id: &str) -> Vec<String> {
    vec![
        "run".into(),
        "--rm".into(),
        "--pull=never".into(),
        "--name".into(),
        name.into(),
        "--label".into(),
        format!("{PITR_LABEL}={owner}"),
        "--network".into(),
        "none".into(),
        "--read-only".into(),
        "--init".into(),
        "--memory".into(),
        "512m".into(),
        "--pids-limit".into(),
        "64".into(),
        "--cap-drop".into(),
        "ALL".into(),
        "--security-opt".into(),
        "no-new-privileges".into(),
        "--tmpfs".into(),
        "/pitr:rw,nosuid,nodev,noexec,size=384m,mode=1777".into(),
        "--user".into(),
        "postgres".into(),
        "--entrypoint".into(),
        "/usr/bin/timeout".into(),
        "-i".into(),
        image_id.into(),
        "-s".into(),
        "TERM".into(),
        "-k".into(),
        "5".into(),
        "125".into(),
        "/bin/sh".into(),
        "-s".into(),
    ]
}

pub(crate) fn validate_pitr_evidence(evidence: &Value, image: &str) -> Result<(), String> {
    if evidence.get("status").and_then(Value::as_str) != Some("passed")
        || evidence.get("scope").and_then(Value::as_str) != Some("database_only")
        || evidence
            .get("filesystemReconciled")
            .and_then(Value::as_bool)
            != Some(false)
        || evidence.get("baseBackupVerified").and_then(Value::as_bool) != Some(true)
        || evidence
            .get("postBackupCommitReplayed")
            .and_then(Value::as_bool)
            != Some(true)
        || evidence
            .get("laterTransactionExcluded")
            .and_then(Value::as_bool)
            != Some(true)
        || evidence.get("promotedAfterTarget").and_then(Value::as_bool) != Some(true)
    {
        return Err("PITR rehearsal evidence failed boolean/scope invariants.".to_string());
    }

    let archived = evidence
        .get("archivedWalSegments")
        .and_then(Value::as_u64)
        .ok_or_else(|| "PITR rehearsal archivedWalSegments missing.".to_string())?;
    if archived < 2 {
        return Err("PITR rehearsal requires at least 2 archived WAL segments.".to_string());
    }

    let target = evidence
        .get("recoveryTargetUtc")
        .and_then(Value::as_str)
        .ok_or_else(|| "PITR rehearsal recoveryTargetUtc missing.".to_string())?;
    if !is_valid_recovery_target_utc(target) {
        return Err("PITR rehearsal recoveryTargetUtc has invalid format.".to_string());
    }

    if image == REPLAY_FIXTURE_IMAGE
        && evidence.get("serverVersionNum").and_then(Value::as_u64) != Some(170012)
    {
        return Err("PITR replay fixture serverVersionNum must equal 170012.".to_string());
    }

    Ok(())
}

pub(crate) async fn run_pitr_rehearsal(requested_image: Option<&str>) -> Result<Value, String> {
    let image = select_pitr_image(requested_image)?;
    let owner = random_uuid_v4();
    let name = format!("luminovia-pitr-{owner}");
    let docker = Path::new("docker");

    let image_id = collect_command(
        docker,
        &["image", "inspect", "--format", "{{.Id}}", image],
        CommandOptions {
            timeout: Duration::from_secs(15),
            max_stdout_bytes: 64 * 1024,
            ..CommandOptions::default()
        },
    )
    .await?;
    if !is_valid_image_id(&image_id) {
        return Err("PITR image ID must be a canonical sha256 digest.".to_string());
    }

    let run_args = build_pitr_docker_run_args(&name, &owner, &image_id);
    let run_arg_refs: Vec<&str> = run_args.iter().map(String::as_str).collect();
    let run_result = collect_command(
        docker,
        &run_arg_refs,
        CommandOptions {
            input: Some(PITR_REHEARSAL_SCRIPT.as_bytes().to_vec()),
            timeout: Duration::from_secs(145),
            max_stdout_bytes: 64 * 1024,
            ..CommandOptions::default()
        },
    )
    .await;

    let name_filter = format!("name=^/{name}$");
    let label_filter = format!("label={PITR_LABEL}={owner}");
    let leftover = collect_command(
        docker,
        &[
            "container",
            "ls",
            "--all",
            "--no-trunc",
            "--format",
            "{{.ID}}",
            "--filter",
            &name_filter,
            "--filter",
            &label_filter,
        ],
        CommandOptions {
            timeout: Duration::from_secs(15),
            max_stdout_bytes: 64 * 1024,
            ..CommandOptions::default()
        },
    )
    .await
    .unwrap_or_default();
    if !leftover.is_empty() {
        if !is_valid_container_id(&leftover) {
            return Err("Unexpected leftover PITR container identifier format.".to_string());
        }
        let _ = collect_command(
            docker,
            &["container", "rm", "--force", &leftover],
            CommandOptions {
                timeout: Duration::from_secs(15),
                ..CommandOptions::default()
            },
        )
        .await;
    }

    let stdout = run_result?;
    let mut evidence: Value = serde_json::from_str(&stdout)
        .map_err(|_| "PITR rehearsal output was not valid JSON.".to_string())?;
    validate_pitr_evidence(&evidence, image)?;

    let image_mode = if image == REPLAY_FIXTURE_IMAGE {
        "local_replay_fixture"
    } else {
        "pinned_recovery_image"
    };
    if let Some(obj) = evidence.as_object_mut() {
        obj.insert(
            "imageMode".to_string(),
            Value::String(image_mode.to_string()),
        );
        obj.insert("imageId".to_string(), Value::String(image_id));
    }
    Ok(evidence)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pitr_image_selection_only_allows_candidate_or_replay_fixture() {
        assert_eq!(select_pitr_image(None).unwrap(), CANDIDATE_DATABASE_IMAGE);
        assert_eq!(
            select_pitr_image(Some(CANDIDATE_DATABASE_IMAGE)).unwrap(),
            CANDIDATE_DATABASE_IMAGE
        );
        assert_eq!(
            select_pitr_image(Some(REPLAY_FIXTURE_IMAGE)).unwrap(),
            REPLAY_FIXTURE_IMAGE
        );
        assert!(select_pitr_image(Some("supabase/postgres:latest")).is_err());
        assert!(select_pitr_image(Some("postgres:17")).is_err());
    }

    #[test]
    fn pitr_docker_run_args_enforce_networkless_readonly_bounded_container() {
        let image_id = format!("sha256:{}", "a".repeat(64));
        assert!(is_valid_image_id(&image_id));
        assert!(!is_valid_image_id("sha256:ABCD"));
        assert!(!is_valid_image_id("postgres:17"));

        let args = build_pitr_docker_run_args("luminovia-pitr-123", "123", &image_id);
        for required in [
            "--rm",
            "--pull=never",
            "--network",
            "none",
            "--read-only",
            "--init",
            "--memory",
            "512m",
            "--pids-limit",
            "64",
            "--cap-drop",
            "ALL",
            "--security-opt",
            "no-new-privileges",
            "/pitr:rw,nosuid,nodev,noexec,size=384m,mode=1777",
            "postgres",
            "/usr/bin/timeout",
        ] {
            assert!(args.iter().any(|a| a == required), "missing arg {required}");
        }
        assert!(args.contains(&format!("{PITR_LABEL}=123")));
    }

    #[test]
    fn pitr_rehearsal_script_preserves_wal_archive_and_target_recovery_invariants() {
        for snippet in [
            "umask 077",
            "track_commit_timestamp = on",
            "wal_level = replica",
            "archive_mode = on",
            "--wal-method=none",
            "--manifest-checksums=SHA256",
            "pg_verifybackup --wal-directory=\"$archive\" \"$base\"",
            "recovery_target_inclusive = true",
            "recovery_target_action = promote",
        ] {
            assert!(
                PITR_REHEARSAL_SCRIPT.contains(snippet),
                "missing PITR invariant {snippet}"
            );
        }
    }

    #[test]
    fn pitr_evidence_validation_requires_all_assertions() {
        let valid = json!({
            "status": "passed",
            "scope": "database_only",
            "serverVersionNum": 170012,
            "recoveryTargetUtc": "2026-12-17T12:34:56.123456+00:00",
            "archivedWalSegments": 2,
            "baseBackupVerified": true,
            "postBackupCommitReplayed": true,
            "laterTransactionExcluded": true,
            "promotedAfterTarget": true,
            "filesystemReconciled": false,
        });
        validate_pitr_evidence(&valid, REPLAY_FIXTURE_IMAGE).unwrap();
        validate_pitr_evidence(&valid, CANDIDATE_DATABASE_IMAGE).unwrap();

        let mutations: Vec<(&str, Value)> = vec![
            ("status", json!("failed")),
            ("scope", json!("full")),
            ("filesystemReconciled", json!(true)),
            ("baseBackupVerified", json!(false)),
            ("postBackupCommitReplayed", json!(false)),
            ("laterTransactionExcluded", json!(false)),
            ("promotedAfterTarget", json!(false)),
            ("archivedWalSegments", json!(1)),
            ("recoveryTargetUtc", json!("2026-12-17T12:34:56Z")),
        ];
        for (field, val) in mutations {
            let mut mutated = valid.clone();
            mutated[field] = val;
            assert!(
                validate_pitr_evidence(&mutated, CANDIDATE_DATABASE_IMAGE).is_err(),
                "field {field} mutation should fail"
            );
        }

        let mut wrong_ver = valid.clone();
        wrong_ver["serverVersionNum"] = json!(170006);
        assert!(validate_pitr_evidence(&wrong_ver, REPLAY_FIXTURE_IMAGE).is_err());
        assert!(validate_pitr_evidence(&wrong_ver, CANDIDATE_DATABASE_IMAGE).is_ok());
    }

    #[test]
    fn pitr_leftover_container_id_validation() {
        assert!(is_valid_container_id(&"0123456789abcdef".repeat(4)));
        assert!(!is_valid_container_id(&"0123456789ABCDEF".repeat(4)));
        assert!(!is_valid_container_id("luminovia-pitr-1"));
    }
}
