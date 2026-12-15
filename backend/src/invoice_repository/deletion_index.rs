//! Read-only Accounts index. Discovery flags never authorize a target or a
//! recovery. Those are independent, actor-filtered projections.
use super::{InvoiceRepository, InvoiceSession, ReadError, arguments, parse_uuid_bytes};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
super::api_routes::api_routes! {
 DELETION_INDEX_ROUTES,DeletionIndexRequest,deletion_index;
 Access(Empty),"deletion_access",false,access;
 Status(Status),"deletion_status",false,status;
 Operations(Empty),"deletion_operations",false,operations;
 Resources(Search),"deletion_resources",false,resources;
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}
fn limit() -> i32 {
    30
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    p_kind: String,
    #[serde(default)]
    p_query: String,
    p_cursor: Option<String>,
    #[serde(default = "limit")]
    p_limit: i32,
}
const KINDS: &[&str] = &[
    "account",
    "announcement",
    "assignment",
    "availability",
    "building_block",
    "chat_room",
    "contract",
    "course_review",
    "course_run",
    "course_session",
    "course_template",
    "document",
    "forum_post",
    "forum_thread",
    "global_event",
    "invoice",
    "job",
    "message",
    "organisation",
    "organisation_contact",
    "payment",
    "personal_event",
    "resource_comment",
    "saved_job_view",
    "topic",
    "wiki_page",
];

async fn actor(db: &mut PgConnection) -> Result<sqlx::postgres::PgRow> {
    sqlx::query("select manager,roles,contracts,finance,client,companies,courses from private.deletion_index_actor")
 .fetch_optional(db).await?.ok_or(DENIED)
}
async fn access(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let a = actor(db).await?;
    let manager: bool = a.try_get("manager")?;
    let kinds = if manager {
        KINDS.to_vec()
    } else {
        let mut choices = vec![
            "document",
            "personal_event",
            "availability",
            "saved_job_view",
            "message",
            "chat_room",
        ];
        if a.try_get("roles")? {
            choices.push("account")
        }
        if a.try_get("contracts")? {
            choices.push("contract")
        }
        if a.try_get("finance")? {
            choices.extend(["invoice", "payment"])
        }
        let client: bool = a.try_get("client")?;
        if client {
            choices.push("job")
        }
        if a.try_get("companies")? {
            choices.push("organisation_contact")
        }
        if client || a.try_get("courses")? {
            choices.push("course_run")
        }
        if client {
            choices.push("course_template")
        }
        choices
    };
    Ok(json!({"can_admin":manager,"kinds":kinds}))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Status {
    p_operation_id: String,
}

type Receipt = (String, String, String, String);
fn receipt((operation, status, kind, target): Receipt) -> Result<Value> {
    if !KINDS.contains(&kind.as_str()) {
        return Err(DENIED);
    }
    Ok(json!({"operation_id":operation,"status":status,"kind":kind,"id":target}))
}

// A completed deletion leaves only the reduced operation receipt. Resolve
// the exact key under current permissions, without exposing other history.
async fn status(db: &mut PgConnection, p: Status) -> Result<Value> {
    parse_uuid_bytes(&p.p_operation_id).map_err(|_| BAD)?;
    sqlx::query("select set_config('luminovia.deletion_status_id',$1,true)")
        .bind(&p.p_operation_id)
        .execute(&mut *db)
        .await?;
    let row=sqlx::query_as::<_,Receipt>(
        "select id::text,status::text,kind,target_id::text from private.deletion_index_operations where id=$1::text::uuid")
        .bind(p.p_operation_id).fetch_optional(db).await?.ok_or(DENIED)?;
    receipt(row)
}

async fn operations(db: &mut PgConnection, _: Empty) -> Result<Value> {
    actor(db).await?;
    let mut rows = sqlx::query_as::<_, Receipt>(
        "select id::text,status::text,kind,target_id::text
 from private.deletion_index_operations o order by o.created_at desc,o.id limit 50001",
    )
    .fetch(db);
    let mut items = Vec::new();
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        if items.len() == 50000 {
            return Err(ReadError::TooLarge);
        }
        if KINDS.contains(&row.2.as_str()) {
            items.push(receipt(row)?);
        }
    }
    Ok(json!({"items":items}))
}
async fn resources(db: &mut PgConnection, p: Search) -> Result<Value> {
    actor(db).await?;
    if !KINDS.contains(&p.p_kind.as_str())
        || p.p_query.chars().count() > 120
        || p.p_query.contains('\0')
        || !(1..=100).contains(&p.p_limit)
    {
        return Err(BAD);
    }
    if let Some(cursor) = &p.p_cursor {
        parse_uuid_bytes(cursor).map_err(|_| BAD)?;
    }
    sqlx::query("select set_config('luminovia.deletion_kind',$1,true)")
        .bind(&p.p_kind)
        .execute(&mut *db)
        .await?;
    let query = crate::invoice_repository::text_case::Case::term(db, &p.p_query).await?;
    // Apply search and pagination only to authorized rows. IDs are UUID keys,
    // so a cursor cannot be interpreted as a label or executable predicate.
    let mut rows=sqlx::query_as::<_,(String,Option<String>)>("select x.id::text,x.label from private.deletion_index_resources x
 where ($1::text is null or x.id>$1::text::uuid)
 and position($2::text in lower(coalesce(nullif(x.label,''),$3::text||' '||x.id::text)||' '||x.id::text))>0
 order by x.id limit $4")
 .bind(p.p_cursor).bind(query).bind(&p.p_kind).bind(p.p_limit+1).fetch_all(db).await?;
    let more = rows.len() > p.p_limit as usize;
    if more {
        rows.pop();
    }
    let cursor = if more {
        rows.last().map(|(id, _)| id.clone())
    } else {
        None
    };
    let items = rows
        .into_iter()
        .map(|(id, label)| {
            let label = label
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("{} {id}", p.p_kind));
            json!({"id":id,"kind":p.p_kind,"label":label,"owner_label":"","can_delete":true})
        })
        .collect::<Vec<_>>();
    Ok(json!({"items":items,"next_cursor":cursor}))
}
