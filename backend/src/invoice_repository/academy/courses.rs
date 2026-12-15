use super::{Actor, BAD, Course, DENIED, Empty, Result, empty_search, search, target, uuid};
use crate::invoice_repository::{amendments, period};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Archive {
    p_archived: Option<bool>,
    p_offset: Option<i32>,
}

pub(super) async fn archive(db: &mut PgConnection, input: Archive) -> Result<Value> {
    Actor::read(db).await?.require(|a| a.courses)?;
    let archived = input.p_archived.ok_or(BAD)?;
    let offset = input.p_offset.filter(|offset| *offset >= 0).ok_or(BAD)?;
    sqlx::query("set local time zone 'UTC'")
        .execute(&mut *db)
        .await?;
    let rows = sqlx::query(
        "select c.id::text,c.published,c.archived_at::text archived_at,
         c.organisation_id::text,c.title,c.organisation_name,c.time_zone
         from private.academy_archive_courses c where (c.archived_at is not null)=$1
         order by c.id limit 51 offset $2",
    )
    .bind(archived)
    .bind(offset)
    .fetch_all(&mut *db)
    .await?;
    let ids = rows
        .iter()
        .take(50)
        .map(|row| row.try_get::<&str, _>("id"))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let first = period::earliest(db, amendments::ARCHIVE_STARTS, ids).await?;
    let has_more = rows.len() > 50;
    let items = rows
        .iter()
        .take(50)
        .map(|row| {
            Ok(json!({
                "id":row.try_get::<&str,_>("id")?,
                "published":row.try_get::<bool,_>("published")?,
                "archived_at":row.try_get::<Option<&str>,_>("archived_at")?.map(crate::invoice_repository::records::instant).transpose()?,
                "organisation_id":row.try_get::<&str,_>("organisation_id")?,
                "title":row.try_get::<&str,_>("title")?,
                "organisation_name":row.try_get::<&str,_>("organisation_name")?,
                "time_zone":row.try_get::<&str,_>("time_zone")?,
                "starts_at":first.get(row.try_get::<&str,_>("id")?).copied().map(period::utc),
            }))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({"items":items,"has_more":has_more}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Search {
    #[serde(default = "empty_search")]
    p_organisation_query: Option<String>,
    #[serde(default = "empty_search")]
    p_template_query: Option<String>,
}

fn named(row: &PgRow) -> Result<Value> {
    Ok(json!({
        "id":row.try_get::<&str,_>("id")?,
        "name":row.try_get::<&str,_>("name")?,
    }))
}

pub(super) async fn options(db: &mut PgConnection, input: Search) -> Result<Value> {
    let actor = Actor::read(db)
        .await?
        .require(|a| a.active_licence && (a.operational || a.participant))?;
    if !actor.courses {
        return Ok(Value::Null);
    }
    let organisation_query = search(input.p_organisation_query, 100)?;
    let template_query = search(input.p_template_query, 100)?;
    let case = crate::invoice_repository::text_case::Case::for_terms(
        db,
        &[&organisation_query, &template_query],
    )
    .await?;
    let organisation_keyword = case.lower(organisation_query.trim_matches(' '));
    let template_keyword = case.lower(template_query.trim_matches(' '));
    let organisations = sqlx::query(
        "select o.id::text,o.name from private.academy_organisations o
         where o.id::text=$1 or strpos(lower(o.name),$2)>0
         order by o.name,o.id limit 50",
    )
    .bind(organisation_query)
    .bind(organisation_keyword)
    .fetch_all(&mut *db)
    .await?
    .iter()
    .map(named)
    .collect::<Result<Vec<_>>>()?;
    let templates = sqlx::query(
        "select t.id::text,t.title,t.owner_organisation_id::text from private.academy_draft_templates t
         where t.id::text=$1 or strpos(lower(t.title),$2)>0
         order by t.title,t.id limit 50",
    )
    .bind(template_query)
    .bind(template_keyword)
    .fetch_all(db)
    .await?
    .iter()
    .map(|row| {
        let mut item = json!({
            "id":row.try_get::<&str,_>("id")?,
            "title":row.try_get::<&str,_>("title")?,
        });
        if let Some(owner) = row.try_get::<Option<&str>,_>("owner_organisation_id")? {
            item["owner_organisation_id"] = json!(owner);
        }
        Ok(item)
    })
    .collect::<Result<Vec<_>>>()?;
    Ok(json!({"organisations":organisations,"templates":templates}))
}

pub(super) async fn schedule(db: &mut PgConnection, input: Course) -> Result<Value> {
    Actor::read(db)
        .await?
        .require(|a| a.active_licence && a.courses)?;
    let Some(id) = input.p_course_id else {
        return Ok(Value::Null);
    };
    target(db, "luminovia.academy_course", &uuid(&id)?).await?;
    schedule_response(db).await
}

pub(super) async fn schedule_response(db: &mut PgConnection) -> Result<Value> {
    let draft = sqlx::query(
        "select published,time_zone,delivery_type,venue,schedule_revision,has_jobs,has_enrolments,has_attendance
         from private.academy_target_draft",
    ).fetch_optional(&mut *db).await?;
    let Some(draft) = draft else {
        return Ok(Value::Null);
    };
    if draft.try_get::<bool, _>("published")?
        || draft.try_get::<bool, _>("has_jobs")?
        || draft.try_get::<bool, _>("has_enrolments")?
        || draft.try_get::<bool, _>("has_attendance")?
    {
        return Ok(Value::Null);
    }
    let sessions = sqlx::query(
        "select s.id::text,s.starts_at::text starts_at,s.ends_at::text ends_at
         from private.academy_draft_slots s order by s.starts_at,s.id",
    )
    .fetch_all(db)
    .await?
    .iter()
    .map(|row| {
        Ok(json!({
            "id":row.try_get::<&str,_>("id")?,
            "starts_at":crate::invoice_repository::records::instant(row.try_get::<&str,_>("starts_at")?)?,
            "ends_at":crate::invoice_repository::records::instant(row.try_get::<&str,_>("ends_at")?)?,
        }))
    })
    .collect::<Result<Vec<_>>>()?;
    Ok(json!({
        "revision":draft.try_get::<i32,_>("schedule_revision")?,
        "time_zone":draft.try_get::<&str,_>("time_zone")?,
        "delivery_type":draft.try_get::<&str,_>("delivery_type")?,
        "venue":draft.try_get::<Option<&str>,_>("venue")?,
        "sessions":(!sessions.is_empty()).then_some(sessions),
    }))
}

pub(super) async fn publication(db: &mut PgConnection, input: Course) -> Result<Value> {
    Actor::read(db).await?.require(|a| a.courses)?;
    let Some(id) = input.p_course_id else {
        return Ok(Value::Null);
    };
    target(db, "luminovia.academy_course", &uuid(&id)?).await?;
    let row = sqlx::query("select published,learner_capacity from private.academy_target_draft")
        .fetch_optional(db)
        .await?;
    if let Some(row) = row {
        return Ok(json!({
            "published":row.try_get::<bool,_>("published")?,
            "capacity":row.try_get::<Option<i32>,_>("learner_capacity")?,
        }));
    }
    Ok(Value::Null)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CandidateSearch {
    p_course_id: Option<String>,
    #[serde(default = "empty_search")]
    p_search: Option<String>,
}

pub(super) async fn candidates(db: &mut PgConnection, input: CandidateSearch) -> Result<Value> {
    Actor::read(db)
        .await?
        .require(|a| a.active_licence && a.courses && a.jobs)?;
    target(
        db,
        "luminovia.academy_course",
        &uuid(input.p_course_id.as_deref().ok_or(DENIED)?)?,
    )
    .await?;
    sqlx::query("select id from private.academy_target_course")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let term = search(input.p_search, 120)?;
    let keyword =
        crate::invoice_repository::text_case::Case::term(db, term.trim_matches(' ')).await?;
    let rows = sqlx::query(
        "select c.id::text,c.name,c.assignment_id::text from private.academy_candidates c
         where strpos(lower(c.name),$1)>0 order by c.name,c.id limit 50",
    )
    .bind(keyword)
    .fetch_all(db)
    .await?
    .iter()
    .map(|row| {
        Ok(json!({
            "id":row.try_get::<&str,_>("id")?,
            "name":row.try_get::<&str,_>("name")?,
            "assignment_id":row.try_get::<Option<&str>,_>("assignment_id")?,
        }))
    })
    .collect::<Result<Vec<_>>>()?;
    Ok(Value::Array(rows))
}

pub(super) async fn block_organisations(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let rows = sqlx::query(
        "select o.id::text,o.name from private.academy_organisations o order by o.name,o.id",
    )
    .fetch_all(db)
    .await?
    .iter()
    .map(named)
    .collect::<Result<Vec<_>>>()?;
    Ok(Value::Array(rows))
}
