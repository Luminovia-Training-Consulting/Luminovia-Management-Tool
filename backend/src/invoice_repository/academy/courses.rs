mod dao;
use super::{Actor, BAD, Course, DENIED, Empty, Result, empty_search, search, target, uuid};
use crate::invoice_repository::period;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AcademyCourseArchiveRunsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Archive {
    p_archived: Option<bool>,
    p_offset: Option<i32>,
}

pub(super) async fn archive(db: &mut PgConnection, input: Archive) -> Result<Value> {
    Actor::read(db).await?.require(|a| a.courses)?;
    let archived = input.p_archived.ok_or(BAD)?;
    let offset = input.p_offset.filter(|offset| *offset >= 0).ok_or(BAD)?;
    let rows = dao::archive(db, archived, offset).await?;
    let ids = rows.iter().take(50).map(|row| row.id.as_str()).collect();
    let first = dao::archive_starts(db, ids).await?;
    let has_more = rows.len() > 50;
    let items = rows
        .iter()
        .take(50)
        .map(|row| {
            Ok(json!({
                "id":row.id,
                "published":row.published,
                "archived_at":row.archived_at.as_deref().map(crate::invoice_repository::records::instant).transpose()?,
                "organisation_id":row.organisation_id,
                "title":row.title,
                "organisation_name":row.organisation_name,
                "time_zone":row.time_zone,
                "starts_at":first.get(&row.id).copied().map(period::utc),
            }))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({"items":items,"has_more":has_more}))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AcademyCourseDraftOptionsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Search {
    #[serde(default = "empty_search")]
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    p_organisation_query: Option<String>,
    #[serde(default = "empty_search")]
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    p_template_query: Option<String>,
}

fn named((id, name): (String, String)) -> Value {
    json!({"id":id,"name":name})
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
    let organisations: Vec<_> =
        dao::organisations(db, Some((organisation_query, organisation_keyword)))
            .await?
            .into_iter()
            .map(named)
            .collect();
    let templates: Vec<_> = dao::templates(db, template_query, template_keyword)
        .await?
        .into_iter()
        .map(|(id, title, owner)| {
            let mut item = json!({"id":id,"title":title});
            if let Some(owner) = owner {
                item["owner_organisation_id"] = json!(owner);
            }
            item
        })
        .collect();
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
    let draft = dao::draft(db).await?;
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
    let sessions = dao::sessions(db)
        .await?
        .iter()
        .map(|(id, start, end)| {
            Ok(
                json!({"id":id,"starts_at":crate::invoice_repository::records::instant(start)?,
            "ends_at":crate::invoice_repository::records::instant(end)?}),
            )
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
    if let Some((published, capacity)) = dao::published_capacity(db).await? {
        return Ok(json!({"published":published,"capacity":capacity}));
    }
    Ok(Value::Null)
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "AcademyCourseInstructorCandidatesInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct CandidateSearch {
    p_course_id: Option<String>,
    #[serde(default = "empty_search")]
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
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
    dao::require_course(db).await?;
    let term = search(input.p_search, 120)?;
    let keyword =
        crate::invoice_repository::text_case::Case::term(db, term.trim_matches(' ')).await?;
    let rows = dao::candidates(db, keyword)
        .await?
        .into_iter()
        .map(|(id, name, assignment)| json!({"id":id,"name":name,"assignment_id":assignment}))
        .collect();
    Ok(Value::Array(rows))
}

pub(super) async fn block_organisations(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let rows = dao::organisations(db, None)
        .await?
        .into_iter()
        .map(named)
        .collect();
    Ok(Value::Array(rows))
}
