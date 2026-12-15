//! Class directories and dispatch defaults. An explicit empty selection
//! suppresses the automatic single reachable contact.
use super::*;
use crate::invoice_repository::{links::reachable, period::bounded, records::instant};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
    p_organisation_id: String,
    p_class_id: Option<String>,
    p_name: String,
    p_meeting_url: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Note {
    p_class_id: String,
    p_comment: String,
    p_request_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Selection {
    p_organisation_id: String,
    p_contact_id: Option<String>,
    p_new_contact: Option<Contact>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Contact {
    name: String,
    #[serde(default)]
    email: String,
    #[serde(default)]
    phone: String,
}

pub(super) async fn premium_list(db: &mut PgConnection, _: account::Empty) -> Result<Value> {
    if !flag(&actor(db, None, false, false).await?, "companies")? {
        return Err(DENIED);
    }
    let rows=bounded(sqlx::query("select id::text,enabled,version,updated_at::text from private.class_premium order by name,id limit 50001").fetch_all(db).await?)?;
    let mut list = Vec::with_capacity(rows.len());
    for r in &rows {
        list.push(json!({"organisation_id":text(r,"id")?,"enabled":r.try_get::<Option<bool>,_>("enabled")?.unwrap_or_default(),
 "version":r.try_get::<Option<i32>,_>("version")?.unwrap_or_default(),"updated_at":r.try_get::<Option<&str>,_>("updated_at")?.map(instant).transpose()?}));
    }
    Ok(Value::Array(list))
}
pub(super) async fn series(db: &mut PgConnection, p: Organisation) -> Result<Value> {
    let key = id(&p.p_organisation_id)?;
    sqlx::query("select id from private.class_organisations where id=$1::text::uuid and (courses or (edition='internal' and member))").bind(&key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let rows=bounded(sqlx::query("select id::text,name from private.class_series where organisation_id=$1::text::uuid limit 50001").bind(key).fetch_all(&mut *db).await?)?;
    let rows = crate::invoice_repository::text_case::named(rows)?;
    Ok(Value::Array(
        rows.iter()
            .map(|r| Ok(json!({"id":text(r,"id")?,"name":text(r,"name")?})))
            .collect::<Result<Vec<_>>>()?,
    ))
}
pub(super) async fn directory(db: &mut PgConnection, p: Organisation) -> Result<Value> {
    read(db, &id(&p.p_organisation_id)?).await
}
async fn read(db: &mut PgConnection, key: &str) -> Result<Value> {
    let selected:Option<Option<String>>=sqlx::query_scalar("select s.contact_id::text from private.class_defaults s where s.organisation_id=$1::text::uuid").bind(key).fetch_optional(&mut *db).await?;
    sqlx::query("select id from private.class_directory where id=$1::text::uuid")
        .bind(key)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let class_rows=bounded(sqlx::query("select id::text,name,meeting_url from private.class_entries where organisation_id=$1::text::uuid limit 50001")
 .bind(key).fetch_all(&mut *db).await?)?;
    let class_rows = crate::invoice_repository::text_case::named(class_rows)?;
    let classes=class_rows.iter().map(|r|Ok(json!({"id":text(r,"id")?,"name":text(r,"name")?,"meeting_url":r.try_get::<Option<&str>,_>("meeting_url")?}))).collect::<Result<Vec<_>>>()?;
    let rows=bounded(sqlx::query("select id::text,name,email,phone from private.class_contacts where organisation_id=$1::text::uuid limit 50001").bind(key).fetch_all(&mut *db).await?)?;
    let rows = crate::invoice_repository::text_case::named(rows)?;
    let mut contacts = Vec::with_capacity(rows.len());
    let mut options = Vec::new();
    for r in &rows {
        let (id, name, email, phone) = (
            text(r, "id")?,
            text(r, "name")?,
            text(r, "email")?,
            text(r, "phone")?,
        );
        if match &selected {
            Some(v) => v.as_deref() == Some(id),
            None => reachable(name, email, phone),
        } {
            options.push(id)
        }
        contacts.push(json!({"id":id,"name":name,"email":email,"phone":phone}));
    }
    let (contact, source) = match (options.as_slice(), selected) {
        ([id], Some(_)) => (Some(*id), Some("company_default")),
        ([id], None) => (Some(*id), Some("company_single")),
        (_, Some(None)) => (None, Some("none")),
        _ => (None, None),
    };
    Ok(json!({"classes":classes,"contacts":contacts,"contact_id":contact,"contact_source":source}))
}
async fn lock(db: &mut PgConnection, key: &str, lms: bool) -> Result<()> {
    if lms {
        premium::platform(db).await?;
    }
    let a = actor(db, Some(key), true, false).await?;
    let sql = if lms {
        "select id from private.class_write_company for share"
    } else {
        "select id from private.class_write_company for update"
    };
    sqlx::query(sql)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if !flag(&a, "jobs")? && !flag(&a, "companies")? {
        sqlx::query("select organisation_id from private.catalogue_lms_membership for share")
            .fetch_optional(db)
            .await?
            .ok_or(DENIED)?;
    }
    Ok(())
}
pub(super) async fn note(db: &mut PgConnection, p: Note) -> Result<Value> {
    let class = id(&p.p_class_id)?;
    let req = id(&p.p_request_id)?;
    let comment = p.p_comment.trim();
    if comment.is_empty() || comment.contains('\0') || comment.chars().count() > 2000 {
        return Err(BAD);
    }
    let key: String = sqlx::query_scalar(
        "select organisation_id::text from private.class_entries where id=$1::text::uuid",
    )
    .bind(&class)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    lock(db, &key, true).await?;
    let created:Option<String>=sqlx::query_scalar("insert into private.class_write_notes(class_id,organisation_id,author_id,request_id,comment)
 values($1::text::uuid,$2::text::uuid,auth.uid(),$3::text::uuid,$4) on conflict do nothing returning id::text")
 .bind(&class).bind(&key).bind(&req).bind(comment).fetch_optional(&mut *db).await?;
    if let Some(value) = created {
        return Ok(Value::String(value));
    }
    let value=sqlx::query_scalar("select id::text from private.class_write_notes where request_id=$1::text::uuid and class_id=$2::text::uuid and comment=$3")
 .bind(req).bind(class).bind(comment).fetch_optional(db).await?.ok_or(STALE)?;
    Ok(Value::String(value))
}
fn valid_field(s: &str, n: usize) -> bool {
    s.chars().count() <= n && !s.chars().any(char::is_control)
}
fn room(url: &str) -> bool {
    if url.len() > 2048 || !url.bytes().all(|c| c.is_ascii_graphic() && c != b'\\') {
        return false;
    }
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split(['?', '/', '#']).next().unwrap_or_default();
    let host = if let Some((host, port)) = authority.split_once(':') {
        if port.len() > 5
            || !port.bytes().all(|b| b.is_ascii_digit())
            || !port.parse::<u16>().is_ok_and(|v| v > 0)
        {
            return false;
        }
        host
    } else {
        authority
    };
    host.len() <= 253
        && host
            .rsplit_once('.')
            .is_some_and(|(_, last)| last.as_bytes().first().is_some_and(u8::is_ascii_alphabetic))
        && host.split('.').all(|label| {
            label.len() <= 63
                && label
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && label
                    .as_bytes()
                    .last()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
}
pub(super) async fn save(db: &mut PgConnection, p: Save) -> Result<Value> {
    let key = id(&p.p_organisation_id)?;
    let name = p.p_name.trim();
    let url = p
        .p_meeting_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if name.is_empty() || !valid_field(name, 100) || url.is_some_and(|s| !room(s)) {
        return Err(BAD);
    }
    lock(db, &key, true).await?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('course-class:'||$1,0))")
        .bind(&key)
        .execute(&mut *db)
        .await?;
    if let Some(class) = p.p_class_id {
        sqlx::query(
            crate::invoice_repository::business_activity::REVIEWED_UPDATED_CLASS_WRITE_CLASSES,
        )
        .bind(id(&class)?)
        .bind(name)
        .bind(url)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    } else {
        if crate::invoice_repository::quota::reached(
            db,
            sqlx::query("select 1 from private.class_write_classes limit 1 offset $1"),
            100,
        )
        .await?
        {
            return Err(STALE);
        }
        sqlx::query(crate::invoice_repository::business_activity::CREATED_CLASS_WRITE_CLASSES)
            .bind(&key)
            .bind(name)
            .bind(url)
            .execute(&mut *db)
            .await?;
    }
    read(db, &key).await
}
pub(super) async fn contact(db: &mut PgConnection, p: Selection) -> Result<Value> {
    let key = id(&p.p_organisation_id)?;
    lock(db, &key, false).await?;
    let selected = match (p.p_new_contact, p.p_contact_id) {
        (Some(_), Some(_)) => return Err(BAD),
        (Some(new), None) => {
            let name = new.name.trim();
            let email = new.email.trim();
            let phone = new.phone.trim();
            if name.is_empty()
                || !valid_field(name, 120)
                || !valid_field(email, 254)
                || !valid_field(phone, 50)
                || (!email.is_empty() && !reachable(name, email, ""))
            {
                return Err(BAD);
            }
            Some(
                sqlx::query_scalar::<_, String>(
                    crate::invoice_repository::business_activity::CREATED_CLASS_WRITE_CONTACTS,
                )
                .bind(&key)
                .bind(name)
                .bind(email)
                .bind(phone)
                .fetch_one(&mut *db)
                .await?,
            )
        }
        (None, Some(target)) => {
            let target = id(&target)?;
            sqlx::query(
                "select id from private.class_write_contacts where id=$1::text::uuid for share",
            )
            .bind(&target)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
            Some(target)
        }
        (None, None) => None,
    };
    if sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_CLASS_WRITE_DEFAULTS,
    )
    .bind(&selected)
    .bind(&key)
    .fetch_optional(&mut *db)
    .await?
    .is_none()
    {
        sqlx::query(crate::invoice_repository::business_activity::CREATED_CLASS_WRITE_DEFAULTS)
            .bind(&key)
            .bind(selected)
            .execute(&mut *db)
            .await?;
    }
    read(db, &key).await
}
