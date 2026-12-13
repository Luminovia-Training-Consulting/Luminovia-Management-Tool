//! Scoped company and class selection. An explicit course contact wins over
//! a company default. Never guess between multiple reachable people.
use super::{
    super::{
        links::reachable,
        period::{bounded, stamp},
        pricing::money,
        records::cents,
    },
    *,
};
use jiff::Timestamp;
use sqlx::postgres::PgRow;
use std::collections::{BTreeMap, BTreeSet};
mod history;
pub(super) mod rights;
pub(super) use history::lifecycle;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Options {
    p_job_id: String,
    p_organisation_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
    p_job_id: String,
    p_class_id: Option<String>,
    p_expected_version: i32,
}
fn text<'a>(r: &'a PgRow, k: &str) -> Result<&'a str> {
    Ok(r.try_get(k)?)
}
fn optional<'a>(r: &'a PgRow, k: &str) -> Result<Option<&'a str>> {
    Ok(r.try_get(k)?)
}
fn flag(r: &PgRow, key: &str) -> Result<bool> {
    Ok(r.try_get::<Option<bool>, _>(key)?.unwrap_or(false))
}
pub(super) async fn scope(db: &mut PgConnection, key: &str) -> Result<PgRow> {
    sqlx::query("select status,lifecycle_version,capacity::int,capacity_basis,course_run_id::text,organisation_id::text,
 archived,active,manager,teacher,courses,gross,visible,company,released,assigned from private.dispatch_scope where id=$1::text::uuid")
 .bind(key).fetch_optional(db).await?.ok_or(DENIED)
}
fn editable(s: &PgRow) -> Result<bool> {
    Ok((flag(s, "manager")? || flag(s, "company")?)
        && matches!(text(s, "status")?, "draft" | "published" | "filled"))
}
pub(super) async fn contact(
    db: &mut PgConnection,
    key: &str,
    s: &PgRow,
    org: Option<&str>,
    snapshot: bool,
) -> Result<Value> {
    let Some(org) = org else {
        return Ok(Value::Null);
    };
    if !snapshot && (flag(s, "archived")? || optional(s, "course_run_id")?.is_none()) {
        return Ok(Value::Null);
    }
    let rows=bounded(sqlx::query("select c.id::text,c.name,c.email,c.phone,c.configured,c.default_id::text,w.contact_id::text
 from private.dispatch_contacts c left join private.dispatch_course_contact w on w.id=$1::text::uuid
 where c.organisation_id=$2::text::uuid order by c.created_at desc,c.id desc limit 50001")
 .bind(key).bind(org).fetch_all(db).await?)?;
    let mut contacts = Vec::new();
    for r in rows {
        let id = text(&r, "id")?;
        let name = text(&r, "name")?;
        let email = optional(&r, "email")?;
        let phone = optional(&r, "phone")?;
        let value = json!({"name":name,"email":email,"phone":phone});
        if !snapshot
            && optional(s, "organisation_id")? == Some(org)
            && optional(&r, "contact_id")? == Some(id)
        {
            return Ok(value);
        }
        if flag(&r, "configured")? {
            if optional(&r, "default_id")? == Some(id) {
                contacts.push(value)
            }
        } else if snapshot {
            return Ok(value);
        } else if reachable(name, email.unwrap_or_default(), phone.unwrap_or_default()) {
            contacts.push(value)
        }
    }
    Ok(if contacts.len() == 1 {
        contacts.pop().ok_or(INVALID)?
    } else {
        Value::Null
    })
}
pub(super) async fn options(db: &mut PgConnection, p: Options) -> Result<Value> {
    let key = id(&p.p_job_id)?;
    let org = id(&p.p_organisation_id)?;
    let s = scope(db, &key).await?;
    if !editable(&s)?
        || sqlx::query("select id from private.dispatch_companies where id=$1::text::uuid")
            .bind(&org)
            .fetch_optional(&mut *db)
            .await?
            .is_none()
    {
        return Err(DENIED);
    }
    if optional(&s, "organisation_id")? != Some(&org)
        && (!flag(&s, "manager")? || !rights::load(db, &key, &s).await?.company)
    {
        return Err(DENIED);
    }
    let classes=bounded(sqlx::query("select id::text,name,meeting_url from private.dispatch_classes where organisation_id=$1::text::uuid order by lower(name),id limit 50001")
 .bind(&org).fetch_all(&mut *db).await?)?.iter().map(class).collect::<Result<Vec<_>>>()?;
    Ok(json!({"classes":classes,"contact":contact(db,&key,&s,Some(&org),false).await?}))
}
fn class(row: &PgRow) -> Result<Value> {
    Ok(
        json!({"id":text(row,"id")?,"name":text(row,"name")?,"meeting_url":optional(row,"meeting_url")?}),
    )
}
pub(super) async fn audit(
    db: &mut PgConnection,
    key: &str,
    action: &str,
    details: Value,
) -> Result<()> {
    sqlx::query("insert into private.dispatch_write_audit(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)")
 .bind(action).bind(key).bind(details.to_string()).execute(db).await?;
    Ok(())
}
pub(super) async fn save(db: &mut PgConnection, p: Save) -> Result<Value> {
    let key = id(&p.p_job_id)?;
    let class_id = p.p_class_id.as_deref().map(id).transpose()?;
    let version:i32=sqlx::query_scalar("select lifecycle_version from private.dispatch_write_jobs where id=$1::text::uuid for update")
 .bind(&key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    if version != p.p_expected_version {
        return Err(STALE);
    }
    attach(db, &key, class_id.as_deref()).await?;
    let saved:i32=sqlx::query_scalar("update private.dispatch_write_jobs set lifecycle_version=$2 where id=$1::text::uuid and lifecycle_version=$3 returning lifecycle_version")
 .bind(&key).bind(version.checked_add(1).ok_or(STALE)?).bind(version).fetch_optional(&mut *db).await?.ok_or(STALE)?;
    if saved != version + 1 {
        return Err(STALE);
    }
    audit(db, &key, "job.dispatch_saved", json!({"class_id":class_id})).await?;
    Ok(Value::String(key))
}

pub(super) async fn attach(db: &mut PgConnection, key: &str, class_id: Option<&str>) -> Result<()> {
    let s = scope(db, key).await?;
    let org = text(&s, "organisation_id").map_err(|_| DENIED)?;
    if !editable(&s)? || !flag(&s, "active")? {
        return Err(DENIED);
    }
    let selected = if let Some(id) = class_id {
        let r=sqlx::query("select id::text,name,meeting_url from private.dispatch_write_classes where id=$1::text::uuid and organisation_id=$2::text::uuid for share")
 .bind(id).bind(org).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        class(&r)?
    } else {
        Value::Null
    };
    let snapshot = contact(db, key, &s, Some(org), true).await?;
    let exists = sqlx::query(
        "select job_id from private.dispatch_write_details where job_id=$1::text::uuid for update",
    )
    .bind(key)
    .fetch_optional(&mut *db)
    .await?
    .is_some();
    let stmt = if exists {
        "update private.dispatch_write_details set organisation_id=$2::text::uuid,class_id=$3::text::uuid,class_name=$4,meeting_url=$5,contact=$6::text::jsonb where job_id=$1::text::uuid"
    } else {
        "insert into private.dispatch_write_details(job_id,organisation_id,class_id,class_name,meeting_url,contact) values($1::text::uuid,$2::text::uuid,$3::text::uuid,$4,$5,$6::text::jsonb)"
    };
    sqlx::query(stmt)
        .bind(key)
        .bind(org)
        .bind(class_id)
        .bind(selected["name"].as_str())
        .bind(selected["meeting_url"].as_str())
        .bind((!snapshot.is_null()).then(|| snapshot.to_string()))
        .execute(&mut *db)
        .await?;
    Ok(())
}
