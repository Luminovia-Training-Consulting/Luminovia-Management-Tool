//! Internal organisation, contact and course-template plans. Company members
//! can remove only their own unused, standalone course templates.
use super::*;
use authority::Actor;
mod organisation;

async fn template_company(db: &mut PgConnection, id: &str) -> Result<Option<String>> {
    let row=sqlx::query("select t.owner_organisation_id::text org,t.building_block_id is not null linked,
 t.building_block_source_id is not null sourced,exists(select from public.course_runs r where r.template_id=t.id) used
 from public.course_templates t where t.id=$1::text::uuid
 and exists(select from private.installation_identity where singleton and edition='internal')
 and exists(select from public.profiles where id=auth.uid() and active)")
 .bind(id).fetch_optional(&mut *db).await?;
    let Some(r) = row else { return Ok(None) };
    if r.try_get::<bool, _>("linked")?
        || r.try_get::<bool, _>("sourced")?
        || r.try_get::<bool, _>("used")?
    {
        return Ok(None);
    }
    let org = r.try_get::<Option<String>, _>("org")?;
    if let Some(org) = org
        && authority::member(db, &org).await?
    {
        return Ok(Some(org));
    }
    Ok(None)
}
pub(super) async fn authorize(
    db: &mut PgConnection,
    actor: &mut Actor,
    kind: &str,
    id: &str,
) -> Result<bool> {
    let query = match kind {
        "organisation" if actor.admin => {
            "select name from public.organisations where id=$1::text::uuid"
        }
        "organisation_contact" => {
            if !actor.admin {
                if !actor.has("organisations.manage") {
                    return Ok(false);
                }
                actor.mode = "scoped";
            }
            "select name from public.organisation_contacts where id=$1::text::uuid"
        }
        "course_template" => {
            if !actor.admin {
                let Some(org) = template_company(db, id).await? else {
                    return Ok(false);
                };
                actor.mode = "company";
                actor.organisation = Some(org);
            }
            "select title from public.course_templates where id=$1::text::uuid"
        }
        _ => return Ok(false),
    };
    let Some(label) = sqlx::query_scalar::<_, Option<String>>(query)
        .bind(id)
        .fetch_optional(db)
        .await?
    else {
        return Ok(false);
    };
    actor.label = label;
    Ok(true)
}
pub(super) fn context(kind: &str, a: &Actor) -> Value {
    if kind == "organisation_contact" && a.mode == "scoped" {
        json!({"permission":"organisations.manage"})
    } else {
        json!({})
    }
}
pub(super) async fn replay(
    db: &mut PgConnection,
    a: &Actor,
    r: &sqlx::postgres::PgRow,
) -> Result<()> {
    let kind = r.try_get::<&str, _>("kind")?;
    let mode = r.try_get::<&str, _>("authority")?;
    let org = r.try_get::<Option<&str>, _>("organisation_id")?;
    let saved: Value =
        serde_json::from_str(r.try_get("authorization_context")?).map_err(|_| INVALID)?;
    match (kind, mode) {
        ("organisation" | "course_template" | "organisation_contact", "admin")
            if a.admin && org.is_none() && saved == json!({}) =>
        {
            Ok(())
        }
        ("organisation_contact", "scoped")
            if org.is_none()
                && a.has("organisations.manage")
                && saved == json!({"permission":"organisations.manage"}) =>
        {
            Ok(())
        }
        ("course_template", "company") if saved == json!({}) => {
            let org = org.ok_or(DENIED)?;
            if !authority::member(db, org).await? {
                return Err(DENIED);
            }
            if !r.try_get::<bool, _>("applied")?
                && template_company(db, r.try_get("target_id")?)
                    .await?
                    .as_deref()
                    != Some(org)
            {
                return Err(DENIED);
            }
            Ok(())
        }
        _ => Err(DENIED),
    }
}
pub(super) async fn build(
    db: &mut PgConnection,
    c: &Catalog,
    a: &Actor,
    kind: &str,
    id: &str,
) -> Result<Scope> {
    let id = uuid(id)?;
    match kind {
        "organisation" if a.admin => organisation::build(db, c, a, &id).await,
        "organisation_contact" if a.admin || a.has("organisations.manage") => {
            Scope::base(c, kind, &id)
        }
        "course_template" if a.admin || (a.mode == "company" && a.organisation.is_some()) => {
            Scope::base(c, kind, &id)
        }
        _ => Err(DENIED),
    }
}
// Keep the stored digest identical to the handoff checker. Candidate names
// are transient presentation data, never part of a deletion capability.
pub(super) async fn extend(db: &mut PgConnection, id: &str, snapshot: &mut Value) -> Result<()> {
    let org: String = sqlx::query_scalar(
        "select organisation_id::text from public.organisation_contacts where id=$1::text::uuid",
    )
    .bind(id)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(CHANGED)?;
    snapshot["contact_reassignment"] = handoff::assignments(db, id, &org).await?;
    Ok(())
}
pub(super) async fn preview(db: &mut PgConnection, id: &str, snapshot: &Value) -> Result<Value> {
    let review = &snapshot["contact_reassignment"];
    let courses = review["course_count"].as_u64().ok_or(INVALID)?;
    let defaults = review["company_default_count"].as_u64().ok_or(INVALID)?;
    if review["compatible"] != true || (courses == 0 && defaults == 0) {
        return Ok(json!({}));
    }
    let choices=sqlx::query_as::<_,(String,String)>("select c.id::text,c.name from public.organisation_contacts c
 join public.organisation_contacts source on source.organisation_id=c.organisation_id and source.id=$1::text::uuid
 where c.id<>source.id and c.archived_at is null order by lower(c.name),c.id limit 101")
 .bind(id).fetch_all(db).await?;
    let more = choices.len() > 100;
    let replacements = choices
        .into_iter()
        .take(100)
        .map(|(id, name)| json!({"id":id,"name":name}))
        .collect::<Vec<_>>();
    Ok(
        json!({"contact_reassignment":{"course_count":courses,"company_default_count":defaults,"has_more":more,"replacements":replacements}}),
    )
}
