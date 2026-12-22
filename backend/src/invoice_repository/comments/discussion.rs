use super::{BAD, CONFLICT, DENIED, Result, uuid};
use crate::invoice_repository::{
    ReadError,
    period::{Cursor, reached, stamp, utc},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};

mod rating {
    //! A readable first line preserves the existing receipt, revision, moderation
    //! and deletion lifecycle, even for clients that only understand plain text.
    use super::{BAD, Result, Value, json};
    const HEADERS: [&str; 5] = [
        "[★☆☆☆☆]\n",
        "[★★☆☆☆]\n",
        "[★★★☆☆]\n",
        "[★★★★☆]\n",
        "[★★★★★]\n",
    ];

    pub(super) fn split(body: &str) -> (Option<u8>, &str) {
        for (i, prefix) in HEADERS.iter().enumerate() {
            if let Some(text) = body.strip_prefix(prefix) {
                return (Some(i as u8 + 1), text);
            }
        }
        (None, body)
    }

    pub(super) fn encode(text: Option<&str>, score: Option<u8>) -> Result<String> {
        let text = text.ok_or(BAD)?;
        // Zero explicitly clears an existing rating. Plain legacy posts stay unchanged.
        let prefix = match score.unwrap_or_default() {
            0 => "",
            s @ 1..=5 => HEADERS[s as usize - 1],
            _ => return Err(BAD),
        };
        if !text.trim().is_empty()
            && prefix.is_empty()
            && split(text).0.is_some()
            && score.is_some()
        {
            return Err(BAD);
        }
        if text.trim().is_empty() && prefix.is_empty() {
            return Err(BAD);
        }
        let stored = format!("{prefix}{text}");
        if stored.chars().count() > 5000 {
            return Err(BAD);
        }
        super::body(Some(&stored))?;
        Ok(stored)
    }
    pub(super) fn summary(rows: Vec<(String, String)>) -> Result<Value> {
        use std::collections::HashSet;
        if rows.len() > 50000 {
            return Err(BAD);
        }
        let mut seen = HashSet::new();
        let mut points = 0u32;
        for (author, header) in rows {
            if let (Some(stars), _) = split(&header)
                && seen.insert(author)
            {
                points += u32::from(stars);
            }
        }
        Ok(json!({"count":seen.len(),"points":points}))
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn scores_round_trip_in_the_same_revision() {
            let original = "Zeit knapp, mehr Praxis nötig.";
            for stars in 1..=5 {
                let stored = encode(Some(original), Some(stars)).unwrap();
                assert_eq!(split(&stored), (Some(stars), original));
            }
            assert_eq!(
                split(&encode(Some(original), None).unwrap()),
                (None, original)
            );
            assert!(encode(Some(""), Some(4)).is_ok());
            assert!(encode(Some(" "), None).is_err());
            assert!(encode(Some(original), Some(6)).is_err());
            assert!(encode(Some(&"a".repeat(4993)), Some(1)).is_err());
            assert!(encode(Some(&"a".repeat(4992)), Some(1)).is_ok());
        }
        #[test]
        fn one_vote_per_author_and_newer_notes_do_not_erase_scores() {
            let data = vec![
                ("a", "note"),
                ("a", HEADERS[3]),
                ("b", HEADERS[1]),
                ("a", HEADERS[0]),
            ];
            let result = summary(
                data.into_iter()
                    .map(|(a, h)| (a.to_owned(), h.to_owned()))
                    .collect(),
            )
            .unwrap();
            assert_eq!(result, json!({"count":2,"points":6}));
            assert_eq!(summary(vec![]).unwrap(), json!({"count":0,"points":0}));
        }
    }
}
mod wire_read_dao;
mod write_dao;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Resource {
    p_kind: Option<String>,
    p_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    p_kind: Option<String>,
    p_id: Option<String>,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "page_size")]
    p_limit: Option<i64>,
    #[serde(default)]
    p_summary: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Add {
    p_kind: Option<String>,
    p_id: Option<String>,
    p_body: Option<String>,
    p_rating: Option<u8>,
    p_request_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Edit {
    p_comment_id: Option<String>,
    p_body: Option<String>,
    p_rating: Option<u8>,
    p_version: Option<i32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Moderate {
    p_comment_id: Option<String>,
    p_hidden: Option<bool>,
    p_reason: Option<String>,
    p_version: Option<i32>,
}

fn page_size() -> Option<i64> {
    Some(40)
}

async fn resource(
    db: &mut PgConnection,
    kind: Option<&str>,
    id: Option<&str>,
) -> Result<(String, String, bool, bool)> {
    let kind = kind
        .filter(|kind| matches!(*kind, "job" | "template"))
        .ok_or(DENIED)?;
    let id = uuid(id.ok_or(DENIED)?)?;
    super::context(db, "luminovia.comment_kind", kind).await?;
    super::context(db, "luminovia.comment_resource", &id).await?;
    let (active, moderator): (bool, bool) = wire_read_dao::resource(db).await?.ok_or(DENIED)?;
    Ok((kind.to_owned(), id, active, moderator))
}

pub(super) async fn context(db: &mut PgConnection, input: Resource) -> Result<Value> {
    let (_, _, can_post, can_moderate) =
        resource(db, input.p_kind.as_deref(), input.p_id.as_deref()).await?;
    Ok(json!({"can_post":can_post,"can_moderate":can_moderate}))
}

fn row(row: &PgRow) -> Result<Value> {
    let (rating, body) = rating::split(row.try_get("body")?);
    Ok(json!({
        "id":row.try_get::<&str,_>("id")?,
        "author_id":row.try_get::<&str,_>("author_id")?,
        "author_name":row.try_get::<&str,_>("author_name")?,
        "body":body,"rating":rating,
        "version":row.try_get::<i32,_>("version")?,
        "hidden":row.try_get::<bool,_>("hidden")?,
        "withdrawn":row.try_get::<bool,_>("withdrawn")?,
        "moderation_reason":row.try_get::<&str,_>("moderation_reason")?,
        "created_at":utc(stamp(row.try_get("created_at")?)?),
        "updated_at":utc(stamp(row.try_get("updated_at")?)?),
        "mine":row.try_get::<bool,_>("mine")?,
    }))
}

pub(super) async fn list(db: &mut PgConnection, input: Page) -> Result<Value> {
    resource(db, input.p_kind.as_deref(), input.p_id.as_deref()).await?;
    if input.p_summary {
        if input.p_before_at.is_some() || input.p_before_id.is_some() {
            return Err(BAD);
        }
        return rating::summary(wire_read_dao::rating_headers(db).await?);
    }
    let cursor = Cursor::new(
        input.p_before_at,
        input.p_before_id,
        input.p_limit.ok_or(BAD)?,
        100,
    )?;
    let rows = wire_read_dao::page(db, cursor).await?;
    rows.iter()
        .map(row)
        .collect::<Result<Vec<_>>>()
        .map(Value::Array)
}

fn body(value: Option<&str>) -> Result<&str> {
    let value = value.ok_or(BAD)?;
    if !(1..=5000).contains(&value.trim_matches(' ').chars().count())
        || value
            .chars()
            .any(|c| matches!(c,'\u{0}'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}'))
    {
        return Err(BAD);
    }
    Ok(value)
}

pub(super) async fn add(db: &mut PgConnection, input: Add) -> Result<Value> {
    let (kind, target, can_post, _) =
        resource(db, input.p_kind.as_deref(), input.p_id.as_deref()).await?;
    if !can_post {
        return Err(DENIED);
    }
    let request = uuid(input.p_request_id.as_deref().ok_or(BAD)?)?;
    let stored = rating::encode(input.p_body.as_deref(), input.p_rating)?;
    let text = stored.as_str();
    super::context(db, "luminovia.comment_request", &request).await?;
    crate::invoice_repository::context_dao::Lock::actor("resource-comment:", "")
        .acquire(&mut *db)
        .await?;
    let old = crate::invoice_repository::projection_dao::comment_actor_receipt()
        .row_optional(&mut *db)
        .await?;
    let job = (kind == "job").then_some(target.as_str());
    let template = (kind == "template").then_some(target.as_str());
    if let Some(old) = old {
        if old.try_get::<Option<&str>, _>("job_id")? != job
            || old.try_get::<Option<&str>, _>("template_id")? != template
            || old.try_get::<&str, _>("body")? != text
            || old.try_get::<i32, _>("version")? != 1
        {
            return Err(BAD);
        }
        return Ok(json!(old.try_get::<&str, _>("id")?));
    }
    let events = wire_read_dao::events(&mut *db).await?;
    if events.is_empty() {
        return Err(DENIED);
    }
    let now = jiff::Timestamp::now();
    let nth = |index: usize| events.get(index).and_then(Option::as_deref);
    if reached(now, nth(9), 60)? || reached(now, nth(99), 86400)? {
        return Err(ReadError::RateLimited);
    }
    let id = write_dao::add(db, job, template, &request, text).await?;
    super::context(db, "luminovia.comment_id", &id).await?;
    crate::invoice_repository::journal_dao::comment_add_audit(db, &id).await?;
    Ok(json!(id))
}

async fn current(db: &mut PgConnection, key: &str, moderating: bool) -> Result<PgRow> {
    super::context(db, "luminovia.comment_id", key).await?;
    wire_read_dao::current(db, moderating).await?.ok_or(DENIED)
}

fn revision(row: &PgRow, expected: Option<i32>) -> Result<(i32, i32)> {
    let previous: i32 = row.try_get("version")?;
    if expected != Some(previous) || row.try_get::<bool, _>("withdrawn")? {
        return Err(CONFLICT);
    }
    Ok((previous, previous.checked_add(1).ok_or(CONFLICT)?))
}

pub(super) async fn edit(db: &mut PgConnection, input: Edit) -> Result<Value> {
    let id = uuid(input.p_comment_id.as_deref().ok_or(DENIED)?)?;
    let old = current(db, &id, false).await?;
    let (previous, next) = revision(&old, input.p_version)?;
    let last = old.try_get::<&str, _>("body")?;
    let stored = rating::encode(
        input.p_body.as_deref(),
        input.p_rating.or_else(|| rating::split(last).0),
    )?;
    let text = stored.as_str();
    if last == text {
        return Ok(Value::Null);
    }
    let action_at = jiff::Timestamp::now().to_string();
    write_dao::edit_revision(db, &id, previous, last).await?;
    crate::invoice_repository::mutation_dao::update_comment_edit_row(
        &mut *db, text, next, action_at,
    )
    .await?;
    crate::invoice_repository::journal_dao::comment_edit_audit(db, &id).await?;
    Ok(Value::Null)
}

pub(super) async fn moderate(db: &mut PgConnection, input: Moderate) -> Result<Value> {
    let id = uuid(input.p_comment_id.as_deref().ok_or(DENIED)?)?;
    let old = current(db, &id, true).await?;
    let (previous, next) = revision(&old, input.p_version)?;
    let hidden = input.p_hidden.ok_or(BAD)?;
    let reason = input.p_reason.as_deref().ok_or(BAD)?.trim_matches(' ');
    if !(1..=1000).contains(&reason.chars().count()) || reason.contains('\0') {
        return Err(BAD);
    }
    if hidden == old.try_get::<bool, _>("hidden")?
        && Some(reason) == old.try_get::<Option<&str>, _>("moderation_reason")?
    {
        return Ok(Value::Null);
    }
    let (decision, audit) = if hidden {
        ("hide", "comment.hidden")
    } else {
        ("restore", "comment.restored")
    };
    let action_at = jiff::Timestamp::now().to_string();
    crate::invoice_repository::insert_dao::comment_moderate_revision(
        &mut *db,
        &id,
        previous,
        old.try_get::<&str, _>("body")?,
        decision,
        reason,
    )
    .await?;
    crate::invoice_repository::mutation_dao::update_comment_moderate_row(
        &mut *db, hidden, reason, next, action_at,
    )
    .await?;
    crate::invoice_repository::journal_dao::COMMENT_MODERATE_AUDIT
        .record(db, audit, &id, &json!({"reason":reason}))
        .await?;
    Ok(Value::Null)
}
