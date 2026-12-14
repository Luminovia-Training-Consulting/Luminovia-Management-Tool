//! Ticket pages, activity and support desk reporting.
use super::*;
use crate::invoice_repository::period as clock;
use crate::invoice_repository::period::stamp;
use std::collections::BTreeMap;
fn forty() -> i64 {
    40
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository) struct Inbox {
    p_scope: String,
    #[serde(default)]
    p_search: String,
    #[serde(default)]
    p_status: String,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "forty")]
    p_limit: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Key {
    p_ticket_id: String,
}

pub(in crate::invoice_repository) async fn inbox(db: &mut PgConnection, p: Inbox) -> Result<Value> {
    let manager = actor(db).await?.0;
    let own = match p.p_scope.as_str() {
        "own" => true,
        "staff" if !manager => return Err(DENIED),
        "staff" | "visible" => false,
        _ => return Err(BAD),
    };
    let filters = match p.p_status.as_str() {
        "" => vec![],
        "active" if p.p_scope != "visible" => vec!["open", "in_progress"],
        "finished" if p.p_scope != "visible" => vec!["resolved", "closed"],
        s @ ("open" | "in_progress" | "waiting_for_user" | "resolved" | "closed") => vec![s],
        _ => return Err(BAD),
    };
    search(&p.p_search, 200)?;
    let cursor = Cursor::new(p.p_before_at, p.p_before_id, p.p_limit, 100)?;
    let rows:Vec<String>=sqlx::query_scalar("select to_jsonb(v)::text from (select id,title,category,status,priority,version,created_at,updated_at,requester_name,assigned_name,mine
 from private.assist_tickets where (not $1 or mine) and (cardinality($2::text[])=0 or status=any($2))
 and strpos(lower(title||' '||description),lower($3))>0 and ($4::text is null or (updated_at,id)<($4::text::timestamptz,$5::text::uuid))
 order by updated_at desc,id desc limit $6) v order by v.updated_at desc,v.id desc")
 .bind(own).bind(filters).bind(p.p_search.trim_matches(' ')).bind(cursor.at).bind(cursor.key).bind(cursor.limit+1).fetch_all(db).await?;
    Ok(page(
        rows.iter().map(|s| decode(s)).collect::<Result<_>>()?,
        cursor.limit,
        "updated_at",
    ))
}
pub(super) async fn detail(db: &mut PgConnection, p: Key) -> Result<Value> {
    let key = id(&p.p_ticket_id)?;
    topics::scope(db).await?;
    let (raw,closed,at):(String,Option<String>,String)=sqlx::query_as("select to_jsonb(t)::text,closed_at::text,now()::text from private.assist_tickets t where id=$1::text::uuid").bind(&key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let cutoff = clock::shift(clock::stamp(&at)?, -30 * 86400)?;
    let mut ticket = decode(&raw)?;
    ticket["can_reopen"] = json!(
        matches!(ticket["status"].as_str(), Some("resolved" | "closed"))
            && (ticket["can_manage"] == true
                || closed
                    .as_deref()
                    .map(clock::stamp)
                    .transpose()?
                    .is_none_or(|t| t > cutoff))
    );
    for (name, query) in [
        (
            "messages",
            "select to_jsonb(m)::text from private.assist_messages m where ticket_id=$1::text::uuid order by created_at,id limit 50001",
        ),
        (
            "events",
            "select to_jsonb(e)::text from private.assist_events e where ticket_id=$1::text::uuid order by created_at,id limit 50001",
        ),
        (
            "attachments",
            "select to_jsonb(f)::text from private.assist_files f where ticket_id=$1::text::uuid order by created_at,id limit 50001",
        ),
    ] {
        let rows: Vec<String> = bounded(
            sqlx::query_scalar(query)
                .bind(&key)
                .fetch_all(&mut *db)
                .await?,
        )?;
        let mut values = Vec::new();
        for raw in rows {
            let mut item = decode(&raw)?;
            item.as_object_mut().ok_or(INVALID)?.remove("ticket_id");
            values.push(item);
        }
        ticket[name] = Value::Array(values);
    }
    Ok(ticket)
}
#[derive(Default)]
struct Category {
    total: u64,
    outstanding: u64,
    resolved: u64,
    micros: i128,
}
async fn report(db: &mut PgConnection) -> Result<Vec<Value>> {
    let mut categories = BTreeMap::<String, Category>::new();
    let rows=bounded(sqlx::query("select category,status,created_at::text,resolved_at::text from private.assist_report limit 50001").fetch_all(db).await?)?;
    for row in rows {
        let cat = categories.entry(row.try_get(0)?).or_default();
        cat.total += 1;
        if !matches!(row.try_get::<&str, _>(1)?, "resolved" | "closed") {
            cat.outstanding += 1
        }
        if let Some(at) = row.try_get::<Option<&str>, _>(3)? {
            cat.resolved += 1;
            cat.micros += i128::from(stamp(at)?.as_microsecond())
                - i128::from(stamp(row.try_get(2)?)?.as_microsecond());
        }
    }
    Ok(categories.into_iter().map(|(name,c)|{
 let hours=(c.resolved>0).then(||{
 let unit=36_000_000*i128::from(c.resolved);
 ((c.micros+c.micros.signum()*unit/2)/unit) as f64/100.0
 });
 json!({"category":name,"total":c.total,"outstanding":c.outstanding,"resolution_hours":hours})
 }).collect())
}
pub(super) async fn context(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let manager = actor(db).await?.0;
    topics::scope(db).await?;
    let stats = if manager {
        report(db).await?
    } else {
        Vec::new()
    };
    let mut result = json!({"can_manage":manager,"staff":[],"report":stats});
    for (key, query) in [
        (
            "staff",
            "select id::text,name from private.assist_staff order by name,id limit 50001",
        ),
        (
            "courses",
            "select id::text,label from private.assist_courses order by created_at desc limit 200",
        ),
        (
            "claims",
            "select id::text,label from private.assist_claims order by created_at desc limit 200",
        ),
        (
            "organisations",
            "select id::text,label from private.assist_organisations order by label limit 200",
        ),
    ] {
        if key == "staff" && !manager {
            continue;
        }
        let rows: Vec<(String, String)> =
            bounded(sqlx::query_as(query).fetch_all(&mut *db).await?)?;
        result[key] = Value::Array(
            rows.into_iter()
                .map(|(id, label)| {
                    if key == "staff" {
                        json!({"id":id,"name":label})
                    } else {
                        json!({"id":id,"label":label})
                    }
                })
                .collect(),
        );
    }
    Ok(result)
}
