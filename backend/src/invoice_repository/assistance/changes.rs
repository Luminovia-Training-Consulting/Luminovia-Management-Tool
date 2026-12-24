//! Support mutations share a request ledger and one serialisation key per actor.
#[path = "changes/dao.rs"]
mod dao;
#[path = "changes/wire_read_dao.rs"]
pub(crate) mod wire_read_dao;
use super::super::period::stamp;
use super::*;
use crate::invoice_repository::support_changes_dao::Ticket as Change;

async fn limited(
    db: &mut PgConnection,
    rate: dao::Rate,
    minutes: i64,
    now: jiff::Timestamp,
) -> Result<bool> {
    let Some(at) = dao::rate_cutoff(db, rate).await? else {
        return Ok(false);
    };
    Ok(stamp(&at)?
        > now
            .checked_sub(jiff::SignedDuration::from_secs(minutes * 60))
            .map_err(|_| INVALID)?)
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CreateSupportTicketInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Create {
    p_request_id: String,
    p_payload: Value,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "UpdateSupportTicketInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Update {
    p_request_id: String,
    p_payload: Value,
    p_action: String,
    p_ticket_id: String,
    p_expected_version: i32,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
    pub p_admin_override: bool,
}

fn keys(v: &Value, allowed: &[&str]) -> Result<()> {
    if v.as_object()
        .ok_or(BAD)?
        .keys()
        .any(|k| !allowed.contains(&k.as_str()))
    {
        return Err(BAD);
    }
    Ok(())
}
fn text<'a>(v: &'a Value, k: &str, max: usize) -> Result<&'a str> {
    let s = v[k].as_str().ok_or(BAD)?.trim_matches(' ');
    if s.is_empty() {
        return Err(BAD);
    }
    search(s, max)?;
    Ok(s)
}
fn optional(v: &Value) -> Result<Option<String>> {
    match v {
        Value::Null => Ok(None),
        Value::String(s) if s.is_empty() => Ok(None),
        Value::String(s) => Ok(Some(id(s)?)),
        _ => Err(BAD),
    }
}
async fn serialise(db: &mut PgConnection) -> Result<()> {
    crate::invoice_repository::context_dao::Lock::actor("support:", "")
        .acquire(db)
        .await?;
    Ok(())
}
async fn retry(db: &mut PgConnection, token: &str, signature: &str) -> Result<Option<Value>> {
    let prior = dao::prior(db, token, signature).await?;
    match prior {
        Some((false, _)) => Err(BAD),
        Some((true, key)) => Ok(Some(json!(key))),
        None => Ok(None),
    }
}
async fn receipt(
    db: &mut PgConnection,
    token: &str,
    signature: &str,
    key: &str,
    action: &str,
) -> Result<()> {
    let at = jiff::Timestamp::now().to_string();
    dao::receipt(db, token, signature, key, &at).await?;
    audit(db, &format!("support.{action}"), key).await
}
type Links = [Option<String>; 3];
const RELATED: [&str; 3] = ["course_run_id", "claim_id", "organisation_id"];
async fn links(db: &mut PgConnection, v: &Value, old: Links) -> Result<Links> {
    let partial = v.get("partial").is_some();
    if partial && (v["partial"] != true || !RELATED.iter().any(|k| v.get(*k).is_some())) {
        return Err(BAD);
    }
    let mut next = old.clone();
    if (!partial || v.get("course_run_id").is_some())
        && (old[0].is_some() || !v["course_run_id"].is_null())
    {
        topics::scope(db).await?;
    }
    let mut checks: [Vec<String>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    let mut parse_err = None;
    for (i, column) in RELATED.iter().enumerate() {
        if partial && v.get(*column).is_none() {
            continue;
        }
        if partial && v[*column] == "" {
            parse_err = Some(BAD);
            break;
        }
        match optional(&v[*column]) {
            Ok(value) => {
                next[i] = value;
                // A hidden link cannot be cleared by a legacy replacement or overwritten by a partial edit.
                for key in old[i]
                    .iter()
                    .filter(|_| old[i] != next[i])
                    .chain(next[i].iter())
                {
                    checks[i].push(key.clone());
                }
            }
            Err(err) => {
                parse_err = Some(err);
                break;
            }
        }
    }
    let check_refs: [&[String]; 3] = [&checks[0], &checks[1], &checks[2]];
    if check_refs.iter().any(|keys| !keys.is_empty()) {
        let visible = dao::visible_links(db, check_refs).await?;
        for (i, keys) in check_refs.iter().enumerate() {
            if keys.iter().any(|key| {
                !visible
                    .iter()
                    .any(|(kind, link_id)| *kind == i as i32 && link_id == key)
            }) {
                return Err(DENIED);
            }
        }
    }
    if let Some(err) = parse_err {
        return Err(err);
    }
    Ok(next)
}
pub(super) async fn create(db: &mut PgConnection, p: Create) -> Result<Value> {
    lock(db).await?;
    let token = id(&p.p_request_id)?;
    let v = &p.p_payload;
    keys(
        v,
        &[
            "title",
            "description",
            "category",
            "course_run_id",
            "claim_id",
            "organisation_id",
        ],
    )?;
    let title = text(v, "title", 200)?;
    let description = text(v, "description", 12000)?;
    let category = v["category"].as_str().ok_or(BAD)?;
    if !matches!(
        category,
        "technical"
            | "account"
            | "assignment"
            | "scheduling"
            | "documents"
            | "contract"
            | "invoice"
            | "general"
            | "feature"
    ) {
        return Err(BAD);
    }
    let signature = json!({"action":"create","payload":v}).to_string();
    serialise(db).await?;
    if let Some(result) = retry(db, &token, &signature).await? {
        return Ok(result);
    }
    let observed = jiff::Timestamp::now();
    let throttled = limited(db, dao::Rate::Tickets, 15, observed).await?;
    if throttled {
        return Err(ReadError::TooLarge);
    }
    let [course, claim, organisation] = links(db, v, [None, None, None]).await?;
    let key = wire_read_dao::create(
        db,
        title,
        description,
        category,
        course,
        claim,
        organisation,
    )
    .await?;
    dao::event_created(db, &key).await?;
    receipt(db, &token, &signature, &key, "created").await?;
    dao::created_alerts(db, &key).await?;
    Ok(json!(key))
}

async fn attach(db: &mut PgConnection, key: &str, v: &Value, manager: bool) -> Result<bool> {
    keys(v, &["document_id", "internal"])?;
    let internal = v["internal"].as_bool().ok_or(BAD)?;
    if internal && !manager {
        return Err(DENIED);
    }
    let document = id(v["document_id"].as_str().ok_or(BAD)?)?;
    let current = dao::attachment_current(db, &document)
        .await?
        .ok_or(DENIED)?;
    let current = current.ok_or(DENIED)?;
    let versions = dao::attachment_versions(db, &document).await?;
    if !matches!(versions.as_slice(),[(version,status,true,1)] if *version==current && status=="clean")
    {
        return Err(DENIED);
    }
    dao::attach_file(db, key, &document, &current, internal).await?;
    Ok(internal)
}
async fn notify(
    db: &mut PgConnection,
    key: &str,
    requester: &str,
    assignee: Option<&str>,
) -> Result<()> {
    let at = jiff::Timestamp::now().to_string();
    let target = dao::staff_target(db, assignee).await?;
    dao::notify(db, key, requester, target, &at).await?;
    Ok(())
}
async fn is_admin_or_owner(db: &mut PgConnection) -> Result<bool> {
    let roles: Vec<String> = crate::invoice_repository::projection_dao::reader_roles()
        .scalar_all(&mut *db)
        .await?;
    Ok(roles
        .iter()
        .any(|r| matches!(r.as_str(), "admin" | "owner")))
}
async fn transition(
    db: &mut PgConnection,
    key: &str,
    from: &str,
    to: &str,
    reopen: bool,
    expired: bool,
    admin_override: bool,
) -> Result<()> {
    let change = if reopen {
        if expired || !matches!(from, "resolved" | "closed") {
            return Err(BAD);
        }
        Change::Reopen(to)
    } else {
        match (from, to) {
            ("open" | "waiting_for_user", "in_progress") | ("in_progress", "waiting_for_user") => {
                Change::Status(to)
            }
            ("in_progress" | "waiting_for_user", "resolved") => {
                Change::Resolve(crate::invoice_repository::period::write_time())
            }
            ("open", "resolved") if admin_override => {
                Change::Resolve(crate::invoice_repository::period::write_time())
            }
            ("resolved", "closed") => {
                Change::Close(crate::invoice_repository::period::write_time())
            }
            ("open" | "in_progress", "closed") if admin_override => {
                Change::Close(crate::invoice_repository::period::write_time())
            }
            _ => return Err(BAD),
        }
    };
    change.apply(db, key).await?;
    Ok(())
}
fn delete_reason(v: &Value) -> Result<&str> {
    keys(v, &["reason"])?;
    let reason = text(v, "reason", 2000)?.trim();
    if reason.chars().count() < 5 {
        return Err(BAD);
    }
    Ok(reason)
}

pub(super) async fn update(db: &mut PgConnection, p: Update) -> Result<Value> {
    let manager = lock(db).await?.0;
    let admin_override = if p.p_admin_override {
        if manager && is_admin_or_owner(db).await? {
            true
        } else {
            return Err(DENIED);
        }
    } else {
        false
    };
    let key = id(&p.p_ticket_id)?;
    let token = id(&p.p_request_id)?;
    let action = p.p_action.as_str();
    let v = &p.p_payload;
    if !v.is_object()
        || !matches!(
            action,
            "reply"
                | "internal_note"
                | "status"
                | "assign"
                | "priority"
                | "reopen"
                | "links"
                | "attach"
                | "delete"
        )
    {
        return Err(BAD);
    }
    if action == "delete" && !manager {
        return Err(DENIED);
    }
    let signature = if admin_override {
        json!({"ticket":key,"action":action,"payload":v,"version":p.p_expected_version,"admin_override":true})
    } else {
        json!({"ticket":key,"action":action,"payload":v,"version":p.p_expected_version})
    }
    .to_string();
    local_context!(&mut *db, "support_ticket" => &key).await?;
    crate::invoice_repository::row_dao::assist_tickets(&key)
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    serialise(db).await?;
    let ticket = dao::ticket(db).await?.ok_or(DENIED)?;
    if let Some(result) = retry(db, &token, &signature).await? {
        return Ok(result);
    }
    let observed = jiff::Timestamp::now();
    let version: i32 = ticket.try_get(3)?;
    if version != p.p_expected_version {
        return Err(ReadError::Conflict);
    }
    let throttled = limited(db, dao::Rate::Requests, 1, observed).await?;
    let next_version = version.checked_add(1).ok_or(ReadError::TooLarge)?;
    if throttled {
        return Err(ReadError::TooLarge);
    }
    if !manager
        && matches!(
            action,
            "internal_note" | "status" | "assign" | "priority" | "links"
        )
    {
        return Err(DENIED);
    }
    if action == "delete" {
        let _reason = delete_reason(v)?;
        // Record audit while the ticket row still exists so assist_lock_audit passes its check.
        audit(db, "support.delete", &key).await?;
        if !dao::delete_ticket(db, &key, version).await? {
            return Err(ReadError::Conflict);
        }
        return Ok(json!(key));
    }
    let status: &str = ticket.try_get(1)?;
    let mut assignee: Option<String> = ticket.try_get(2)?;
    if matches!(action, "reply" | "internal_note" | "attach")
        && matches!(status, "resolved" | "closed")
    {
        return Err(BAD);
    }
    let mut internal = false;
    let mut reason = "";
    let mut previous = None;
    let mut target = None;
    match action {
        "reply" | "internal_note" => {
            keys(v, &["body"])?;
            internal = action == "internal_note";
            wire_read_dao::message(db, &key, text(v, "body", 12000)?, internal).await?;
        }
        "status" | "reopen" => {
            keys(v, &["reason", "status"])?;
            reason = text(v, "reason", 2000)?;
            let reopen = action == "reopen";
            let next = if reopen {
                "open"
            } else {
                v["status"].as_str().ok_or(BAD)?
            };
            let cutoff = reopen_cutoff(observed)?;
            let expired = !manager
                && ticket
                    .try_get::<Option<&str>, _>(4)?
                    .map(stamp)
                    .transpose()?
                    .is_some_and(|t| t <= cutoff);
            transition(db, &key, status, next, reopen, expired, admin_override).await?;
            previous = Some(status);
            target = Some(next);
        }
        "assign" => {
            keys(v, &["user_id"])?;
            assignee = optional(&v["user_id"])?;
            if let Some(user) = &assignee {
                crate::invoice_repository::row_dao::assist_write_staff(user)
                    .optional(&mut *db)
                    .await?
                    .ok_or(BAD)?;
            }
            Change::Assign(assignee.as_deref()).apply(db, &key).await?;
        }
        "priority" => {
            keys(v, &["priority"])?;
            let priority = v["priority"].as_str().ok_or(BAD)?;
            if !matches!(priority, "low" | "normal" | "high" | "urgent") {
                return Err(BAD);
            }
            Change::Priority(priority).apply(db, &key).await?;
        }
        "links" => {
            keys(
                v,
                &["partial", "course_run_id", "claim_id", "organisation_id"],
            )?;
            let [course, claim, organisation] = links(
                db,
                v,
                [ticket.try_get(5)?, ticket.try_get(6)?, ticket.try_get(7)?],
            )
            .await?;
            Change::Links([course.as_deref(), claim.as_deref(), organisation.as_deref()])
                .apply(db, &key)
                .await?;
            internal = true;
        }
        "attach" => internal = attach(db, &key, v, manager).await?,
        _ => return Err(BAD),
    }
    let updated = wire_read_dao::update(
        db,
        &key,
        next_version,
        version,
        &jiff::Timestamp::now().to_string(),
    )
    .await?;
    if updated != 1 {
        return Err(ReadError::Conflict);
    }
    dao::event(db, &key, action, reason, previous, target, internal).await?;
    receipt(db, &token, &signature, &key, action).await?;
    if !internal {
        notify(db, &key, ticket.try_get(0)?, assignee.as_deref()).await?
    }
    Ok(json!(key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delete_reason_enforces_trimmed_length_and_exact_keys() {
        assert_eq!(
            delete_reason(&json!({"reason": "  Valid  "})).unwrap(),
            "Valid"
        );
        assert!(delete_reason(&json!({"reason": "abcd"})).is_err());
        assert!(delete_reason(&json!({"reason": "  ab  "})).is_err());
        assert!(delete_reason(&json!({"reason": "Valid", "extra": true})).is_err());
        assert!(delete_reason(&json!({})).is_err());
    }

    #[test]
    fn delete_query_binds_ticket_id_and_optional_version() {
        use crate::invoice_repository::builder::statement;

        let (sql, _) = statement(&dao::delete_query(
            "assist_delete_notifications",
            "resource_id",
            "22222222-2222-4222-8222-222222222222",
            None,
        ));
        assert!(
            sql.0
                .contains(r#"DELETE FROM "private"."assist_delete_notifications""#)
        );
        assert!(
            sql.0
                .contains(r#""resource_id" = CAST(CAST($1 AS text) AS uuid)"#)
        );

        let (ticket_sql, _) = statement(&dao::delete_query(
            "assist_delete_ticket",
            "id",
            "22222222-2222-4222-8222-222222222222",
            Some(3),
        ));
        assert!(
            ticket_sql
                .0
                .contains(r#"DELETE FROM "private"."assist_delete_ticket""#)
        );
        assert!(ticket_sql.0.contains(r#""version" = $2"#));
    }

    #[test]
    fn update_admin_override_defaults_false_and_accepts_true() {
        let base = json!({
            "p_request_id": "00000000-0000-0000-0000-000000000001",
            "p_payload": { "status": "closed", "reason": "Close directly" },
            "p_action": "status",
            "p_ticket_id": "00000000-0000-0000-0000-000000000002",
            "p_expected_version": 1
        });
        let default_input: Update = serde_json::from_value(base.clone()).unwrap();
        assert!(!default_input.p_admin_override);
        let mut with_override = base;
        with_override["p_admin_override"] = json!(true);
        let override_input: Update = serde_json::from_value(with_override).unwrap();
        assert!(override_input.p_admin_override);
    }
}
