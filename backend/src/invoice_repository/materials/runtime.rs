//! SCORM 1.2 keeps a monotonic session clock. Repeated commits in one
//! session add only the positive delta, capped at 9999:59:59.99.
use super::*;
use sha2::{Digest, Sha256};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Target {
    p_run_id: String,
    p_version_id: String,
    p_item_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
    p_run_id: String,
    p_version_id: String,
    p_item_id: String,
    p_session_id: String,
    p_expected_revision: i32,
    p_cmi: Value,
}

pub(super) async fn read(db: &mut PgConnection, p: Target) -> Result<Value> {
    let a = access(db, &p.p_run_id).await?;
    let key = id(&p.p_version_id)?;
    packages::runtime_target(db, &a, &key, &p.p_item_id, false).await?;
    let mut student = "preview".to_owned();
    let mut saved = None;
    if a.learner {
        student = format!(
            "{:x}",
            Sha256::digest(format!("scorm-v1:{}:{key}:{}", a.run, a.actor).as_bytes())
        );
        saved = sqlx::query_as::<_, (i32, String, i64)>(
            "select revision::int,cmi::text,total_elapsed_cs::bigint from private.materials_resume
 where version_id=$1::text::uuid and item_id=$2",
        )
        .bind(key)
        .bind(p.p_item_id)
        .fetch_optional(db)
        .await?;
    }
    let (revision, cmi, total) = saved.unwrap_or_else(|| (0, "{}".into(), 0));
    Ok(
        json!({"revision":revision,"cmi":decode(&cmi)?,"total_elapsed_cs":total,"student_id":student,"can_write":a.learner&&a.writable}),
    )
}
fn digits(s: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
}
fn score(s: &str) -> bool {
    if s.is_empty() {
        return true;
    }
    let (whole, frac) = match s.split_once('.') {
        Some((w, f)) if digits(f, 1, 7) => (w, f),
        Some(_) => return false,
        None => (s, ""),
    };
    digits(whole, 0, 3)
        && (whole.is_empty()
            || whole
                .parse::<u16>()
                .is_ok_and(|w| w < 100 || (w == 100 && frac.bytes().all(|n| n == b'0'))))
}
fn elapsed(code: &str) -> Result<i64> {
    let (whole, frac) = match code.split_once('.') {
        Some((w, f)) if digits(f, 1, 2) => (w, format!("{f:0<2}")),
        Some(_) => return Err(BAD),
        None => (code, "00".to_owned()),
    };
    let mut parts = whole.split(':');
    let mut component = |max: usize| -> Result<i64> {
        let v = parts.next().ok_or(BAD)?;
        check(digits(v, 2, max))?;
        v.parse().map_err(|_| BAD)
    };
    let h = component(4)?;
    let m = component(2)?;
    let s = component(2)?;
    check(parts.next().is_none() && m < 60 && s < 60)?;
    Ok(h * 360000 + m * 6000 + s * 100 + frac.parse::<i64>().map_err(|_| BAD)?)
}
fn validate_cmi(v: &Value) -> Result<i64> {
    check(v.as_object().is_some_and(|o| o.len() == 8) && canonical(v).len() <= 28000)?;
    check(matches!(
        str_key(v, "cmi.core.lesson_status")?,
        "passed" | "completed" | "failed" | "incomplete" | "browsed" | "not attempted"
    ))?;
    check(
        str_key(v, "cmi.core.lesson_location")?.chars().count() <= 255
            && str_key(v, "cmi.suspend_data")?.chars().count() <= 4096,
    )?;
    check(matches!(
        str_key(v, "cmi.core.exit")?,
        "" | "time-out" | "suspend" | "logout"
    ))?;
    for key in [
        "cmi.core.score.raw",
        "cmi.core.score.min",
        "cmi.core.score.max",
    ] {
        check(score(str_key(v, key)?))?;
    }
    elapsed(str_key(v, "cmi.core.session_time")?)
}

pub(super) async fn save(db: &mut PgConnection, p: Save) -> Result<Value> {
    let a = lock(db, &p.p_run_id, true).await?;
    if !a.learner {
        return Err(DENIED);
    }
    let key = id(&p.p_version_id)?;
    let item = p.p_item_id;
    packages::runtime_target(db, &a, &key, &item, true).await?;
    learner(db).await?;
    let session = id(&p.p_session_id)?;
    let mut cmi = p.p_cmi;
    let mut time = validate_cmi(&cmi)?;
    cmi.as_object_mut()
        .ok_or(BAD)?
        .remove("cmi.core.session_time");
    check(p.p_expected_revision >= 0)?;
    let saved: Option<(i32, String, i64, i64)> = sqlx::query_as(
        "select revision::int,session_id::text,session_elapsed_cs::bigint,total_elapsed_cs::bigint
 from private.materials_do_runtime where version_id=$1::text::uuid and item_id=$2 for update",
    )
    .bind(&key)
    .bind(&item)
    .fetch_optional(&mut *db)
    .await?;
    let (revision, previous, prior, total) = saved.unwrap_or_default();
    if revision != p.p_expected_revision {
        return Err(CONFLICT);
    }
    let delta = if previous == session {
        time = time.max(prior);
        time - prior
    } else {
        time
    };
    let total = total.checked_add(delta).ok_or(INVALID)?.min(3599999999);
    let next = revision.checked_add(1).ok_or(BAD)?;
    let q = if revision == 0 {
        sqlx::query("insert into private.materials_do_runtime(version_id,user_id,item_id,revision,cmi,session_id,session_elapsed_cs,total_elapsed_cs)
 values($1::text::uuid,auth.uid(),$2,$3,$4::text::jsonb,$5::text::uuid,$6,$7)")
    } else {
        sqlx::query("update private.materials_do_runtime set revision=$3,cmi=$4::text::jsonb,session_id=$5::text::uuid,session_elapsed_cs=$6,total_elapsed_cs=$7
 where version_id=$1::text::uuid and item_id=$2")
    };
    q.bind(&key)
        .bind(&item)
        .bind(next)
        .bind(cmi.to_string())
        .bind(session)
        .bind(time)
        .bind(total)
        .execute(&mut *db)
        .await?;
    if matches!(
        cmi["cmi.core.lesson_status"].as_str(),
        Some("passed" | "completed")
    ) {
        sqlx::query("insert into private.materials_do_completed(version_id,user_id,item_id) values($1::text::uuid,auth.uid(),$2) on conflict do nothing")
 .bind(key).bind(item).execute(db).await?;
    }
    Ok(json!(next))
}
