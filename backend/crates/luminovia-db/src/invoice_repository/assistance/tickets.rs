//! Ticket pages, activity and support desk reporting.
use super::*;
mod dao;
use crate::invoice_repository::period::stamp;
use std::collections::BTreeMap;
fn forty() -> i64 {
    40
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SupportInboxInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Inbox {
    p_scope: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_search: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_status: String,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_before_at: Option<String>,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_before_id: Option<String>,
    #[serde(default = "forty")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<i64>", optional))]
    p_limit: i64,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SupportTicketKeyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Key {
    p_ticket_id: String,
}

fn summary(row: &sqlx::postgres::PgRow) -> Result<Value> {
    Ok(json!({
        "id":row.try_get::<&str,_>("id")?,
        "title":row.try_get::<&str,_>("title")?,
        "category":row.try_get::<&str,_>("category")?,
        "status":row.try_get::<&str,_>("status")?,
        "priority":row.try_get::<&str,_>("priority")?,
        "version":row.try_get::<i32,_>("version")?,
        "created_at":instant(row.try_get("created_at")?)?,
        "updated_at":instant(row.try_get("updated_at")?)?,
        "requester_name":row.try_get::<Option<&str>,_>("requester_name")?,
        "assigned_name":row.try_get::<Option<&str>,_>("assigned_name")?,
        "mine":row.try_get::<bool,_>("mine")?,
    }))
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
        "" => None,
        "active" if p.p_scope != "visible" => Some(vec!["open", "in_progress"]),
        "finished" if p.p_scope != "visible" => Some(vec!["resolved", "closed"]),
        s @ ("open" | "in_progress" | "waiting_for_user" | "resolved" | "closed") => Some(vec![s]),
        _ => return Err(BAD),
    };
    search(&p.p_search, 200)?;
    let cursor = Cursor::new(p.p_before_at, p.p_before_id, p.p_limit, 100)?;
    let term = p.p_search.trim_matches(' ');
    let needle = if term.is_empty() {
        String::new()
    } else {
        crate::invoice_repository::text_case::Case::term(db, term).await?
    };
    let rows = dao::inbox(db, &cursor, own, filters.as_deref(), &needle).await?;
    let items = rows.iter().map(summary).collect::<Result<Vec<_>>>()?;
    Ok(page(items, cursor.limit, "updated_at"))
}

pub(super) async fn detail(db: &mut PgConnection, p: Key) -> Result<Value> {
    let key = id(&p.p_ticket_id)?;
    topics::scope(db).await?;
    let row = crate::invoice_repository::projection_dao::assist_tickets_for_id(&key)
        .row_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let cutoff = reopen_cutoff(jiff::Timestamp::now())?;
    let mut ticket = summary(&row)?;
    for field in [
        "description",
        "assigned_to",
        "course_run_id",
        "claim_id",
        "organisation_id",
    ] {
        ticket[field] = json!(row.try_get::<Option<&str>, _>(field)?);
    }
    ticket["resolved_at"] = json!(rows::at(&row, "resolved_at")?);
    ticket["closed_at"] = json!(rows::at(&row, "closed_at")?);
    ticket["can_manage"] = json!(row.try_get::<bool, _>("can_manage")?);
    ticket["can_reopen"] = json!(
        matches!(ticket["status"].as_str(), Some("resolved" | "closed"))
            && (ticket["can_manage"] == true
                || row
                    .try_get::<Option<&str>, _>("closed_at")?
                    .map(stamp)
                    .transpose()?
                    .is_none_or(|t| t > cutoff))
    );
    for (name, query, strings) in [
        (
            "messages",
            dao::Activity::Messages,
            &["author_name", "body"][..],
        ),
        (
            "events",
            dao::Activity::Events,
            &[
                "actor_name",
                "action",
                "reason",
                "previous_status",
                "new_status",
            ][..],
        ),
        (
            "attachments",
            dao::Activity::Attachments,
            &["document_id", "version_id", "name"][..],
        ),
    ] {
        let mut stream = dao::activity(db, &key, query);
        let mut values = Vec::new();
        while let Some(row) = std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await {
            if values.len() == crate::invoice_repository::MAX_PAYMENTS {
                return Err(ReadError::TooLarge);
            }
            let row = row?;
            let mut item = json!({
                "id":row.try_get::<&str,_>("id")?,
                "created_at":instant(row.try_get("created_at")?)?,
            });
            for &field in strings {
                item[field] = json!(row.try_get::<Option<&str>, _>(field)?);
            }
            if name != "events" {
                item["internal"] = json!(row.try_get::<bool, _>("internal")?);
            }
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
    let mut stream = dao::report(db);
    let mut seen = 0;
    while let Some(row) = std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await {
        let row = row?;
        seen += 1;
        if seen > crate::invoice_repository::MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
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
        ("staff", dao::Choice::Staff),
        ("courses", dao::Choice::Courses),
        ("claims", dao::Choice::Claims),
        ("organisations", dao::Choice::Organisations),
    ] {
        if key == "staff" && !manager {
            continue;
        }
        let rows: Vec<(String, String)> = bounded(dao::options(db, query).await?)?;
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
