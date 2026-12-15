//! Narrow, revision-checked patches on the native course editors.
use super::*;
use crate::invoice_repository::{assessments, materials, records::instant};
mod drafts;
mod exam;
mod preparation;

const OUTLINE: &str = "course_teaching_outline";
const READINESS: &str = "course_readiness";
const EXAM: &str = "course_exam_configuration";
const QUIZ: &str = "course_quiz_draft";
const CURRICULUM: &str = "course_curriculum_draft";

pub(super) async fn apply(db: &mut PgConnection, op: Operation<'_>) -> Result<Value> {
    let run = id(op.id.ok_or(BAD)?)?;
    let update = match op.action {
        "read" => false,
        "update" => true,
        _ => return Err(BAD),
    };
    let patch = if op.values.is_null() {
        json!({})
    } else {
        op.values
    };
    let fields = patch.as_object().ok_or(BAD)?;
    let limit = if op.kind == CURRICULUM {
        500020
    } else {
        160000
    };
    if canonical(&patch).len() > limit
        || update == fields.is_empty()
        || update != op.revision.is_some()
    {
        return Err(BAD);
    }
    if update {
        id(op.request)?;
    }
    sqlx::query("select set_config('luminovia.plan_tool_run',$1,true),set_config('luminovia.materials_run',$1,true)").bind(&run).execute(&mut *db).await?;
    sqlx::query("select id from private.plan_tool_scope")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if update {
        lock(db, &run, op.kind).await?;
    }
    let snapshot = read(db, &run, op.kind).await?;
    if update && op.kind == OUTLINE && snapshot.0["values"]["can_update"] != true {
        return Err(DENIED);
    }
    if !update {
        return Ok(snapshot.0);
    }
    let doc = &snapshot.0;
    if doc["revision"].as_str() != op.revision {
        return Err(STALE);
    }
    match op.kind {
        OUTLINE => preparation::outline_change(db, &run, doc, &patch).await?,
        READINESS => preparation::settings(db, &run, doc, &patch, snapshot.1, op.request).await?,
        EXAM => exam::change(db, &run, doc, &patch).await?,
        QUIZ => drafts::quiz_change(db, &run, doc, &patch).await?,
        CURRICULUM => drafts::curriculum_change(db, &run, doc, &patch).await?,
        _ => return Err(BAD),
    }
    Ok(read(db, &run, op.kind).await?.0)
}

async fn lock(db: &mut PgConnection, run: &str, kind: &str) -> Result<()> {
    if matches!(kind, OUTLINE | READINESS) {
        sqlx::query("select id from private.plan_tool_lock_profile for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        if kind == OUTLINE {
            sqlx::query("select pg_advisory_xact_lock(hashtextextended(auth.uid()::text,0))")
                .execute(&mut *db)
                .await?;
        }
        sqlx::query("select id from private.plan_tool_lock_run for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        if kind == READINESS {
            sqlx::query(
                "select pg_advisory_xact_lock(hashtextextended('course-readiness:'||$1::text,0))",
            )
            .bind(run)
            .execute(db)
            .await?;
        }
    } else if matches!(kind, QUIZ | CURRICULUM | EXAM) {
        sqlx::query("select id from private.plan_tool_lock_run for no key update")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        sqlx::query("select singleton from private.plan_tool_lock_platform for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        sqlx::query("select id from private.plan_tool_lock_company for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        sqlx::query("select organisation_id from private.plan_tool_lock_premium for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        if kind == EXAM {
            sqlx::query("select id from private.plan_tool_lock_profile for share")
                .fetch_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
            sqlx::query("select role from private.plan_tool_lock_roles order by role for share")
                .execute(&mut *db)
                .await?;
            sqlx::query("select id from private.plan_tool_lock_claims order by id for share")
                .execute(db)
                .await?;
        }
    } else {
        return Err(BAD);
    }
    Ok(())
}

// The second field carries private settings that a partial readiness patch
// must preserve. Only the first field can be returned to the caller.
async fn read(db: &mut PgConnection, run: &str, kind: &str) -> Result<(Value, Value)> {
    let data = match kind {
        OUTLINE => preparation::outline(db, run).await?,
        READINESS => return preparation::readiness(db, run).await,
        EXAM => exam::read(db, run).await?,
        QUIZ => drafts::quiz(db, run).await?,
        CURRICULUM => drafts::curriculum(db, run).await?,
        _ => return Err(BAD),
    };
    Ok((data, Value::Null))
}
fn revision(doc: &Value) -> Result<i32> {
    doc["revision"]
        .as_str()
        .ok_or(INVALID)?
        .parse()
        .map_err(|_| INVALID)
}
fn decode(data: &str) -> Result<Value> {
    serde_json::from_str(data).map_err(|_| INVALID)
}
fn ensure_keys(v: &Value, keys: &[&str]) -> Result<()> {
    if v.as_object()
        .is_some_and(|o| o.keys().all(|k| keys.contains(&k.as_str())))
    {
        Ok(())
    } else {
        Err(BAD)
    }
}
fn timestamp(v: &Value) -> Result<()> {
    let raw = v.as_str().ok_or(BAD)?;
    let local = raw
        .strip_suffix('Z')
        .or_else(|| {
            raw.len()
                .checked_sub(6)
                .and_then(|i| raw.split_at_checked(i))
                .filter(|(_, end)| end.starts_with(['+', '-']) && end.as_bytes()[3] == b':')
                .map(|(s, _)| s)
        })
        .ok_or(BAD)?;
    if !matches!(local.len(), 16 | 19 | 21..)
        || local.bytes().enumerate().any(|(i, b)| match i {
            4 | 7 => b != b'-',
            10 => b != b'T',
            13 | 16 => b != b':',
            19 => b != b'.',
            _ => !b.is_ascii_digit(),
        })
        || raw.parse::<jiff::Timestamp>().is_err()
    {
        return Err(BAD);
    }
    Ok(())
}
