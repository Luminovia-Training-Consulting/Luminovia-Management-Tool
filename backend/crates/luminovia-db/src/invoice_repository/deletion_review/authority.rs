use super::*;
mod wire_read_dao;
pub(super) struct Actor {
    pub(super) admin: bool,
    pub(super) review_context: Value,
    pub(super) grants: BTreeSet<String>,
    pub(super) label: Option<String>,
    pub(super) organisation: Option<String>,
    pub(super) mode: &'static str,
}
impl Actor {
    pub(super) fn has(&self, key: &str) -> bool {
        self.grants.contains(key)
    }
}
async fn actor(db: &mut PgConnection) -> Result<Actor> {
    let rows = wire_read_dao::actor(db).await?;
    let admin = rows
        .iter()
        .any(|(role, key)| matches!(role.as_str(), "admin" | "owner") && key == "users.manage");
    Ok(Actor {
        admin,
        review_context: json!({}),
        grants: rows.into_iter().map(|(_, key)| key).collect(),
        label: None,
        organisation: None,
        mode: "admin",
    })
}
pub(super) async fn member(db: &mut PgConnection, org: &str) -> Result<bool> {
    wire_read_dao::member(db, org).await
}
pub(super) async fn authorize(
    db: &mut PgConnection,
    kind: &str,
    id: &str,
) -> Result<Option<Actor>> {
    let mut actor = actor(db).await?;
    match kind {
        _ if remaining::root(kind).is_some() => {
            if !remaining::authorize(db, &mut actor, kind, id).await? {
                return Ok(None);
            }
        }
        "account" | "document" => {
            if !other::authorize(db, &mut actor, kind, id).await? {
                return Ok(None);
            }
        }
        "course_run" => {
            let Some((title, org)) = wire_read_dao::course_run(db, id).await? else {
                return Ok(None);
            };
            actor.label = Some(title);
            if !actor.admin {
                if actor.has("courses.manage") {
                    actor.mode = "scoped";
                } else {
                    let Some(org) = org else { return Ok(None) };
                    if !member(db, &org).await?
                        || !wire_read_dao::unused_draft(db, id, jiff::Timestamp::now().to_string())
                            .await?
                    {
                        return Ok(None);
                    }
                    actor.mode = "company";
                    actor.organisation = Some(org);
                }
            }
        }
        "job" => {
            let rows = wire_read_dao::job_organisations(db, id).await?;
            let Some(row) = rows.first() else {
                return Ok(None);
            };
            actor.label = Some(row.try_get("title")?);
            if !actor.admin {
                let mut owners = BTreeSet::new();
                for row in rows {
                    for key in ["run_org", "request_org", "fee_org"] {
                        if let Some(org) = row.try_get::<Option<String>, _>(key)? {
                            owners.insert(org);
                        }
                    }
                }
                if owners.len() != 1 {
                    return Ok(None);
                }
                let org = owners.pop_first().ok_or(INVALID)?;
                if !member(db, &org).await? {
                    return Ok(None);
                }
                actor.mode = "company";
                actor.organisation = Some(org);
            }
        }
        "organisation" | "organisation_contact" | "course_template" => {
            if !entities::authorize(db, &mut actor, kind, id).await? {
                return Ok(None);
            }
        }
        "personal_event" | "availability" => {
            if !wire_read_dao::owned(db, kind, id).await? {
                return Ok(None);
            }
            actor.mode = "owner";
        }
        "global_event" | "topic" | "announcement" if actor.admin => {
            let Some(label) = wire_read_dao::label(db, kind, id).await? else {
                return Ok(None);
            };
            actor.label = label;
        }
        _ => return Err(DENIED),
    }
    Ok(Some(actor))
}
/// Return the same scope checked against current privileges so the worker
/// can compare it with the signed-off preview. Never execute its predicates.
pub(super) async fn replay(db: &mut PgConnection, r: &sqlx::postgres::PgRow) -> Result<Value> {
    let raw: &str = r.try_get("scope")?;
    if raw.len() > BYTES {
        return Err(ReadError::TooLarge);
    }
    let scope: Value = serde_json::from_str(raw).map_err(|_| DENIED)?;
    let entries = scope.as_array().ok_or(DENIED)?;
    if removal::templates_only() && r.try_get::<&str, _>("status")? != "completed" {
        scope::template_scope(
            r.try_get("target_id")?,
            entries.iter().map(|entry| {
                (
                    entry["table"].as_str().unwrap_or_default(),
                    entry["predicate"].as_str().unwrap_or_default(),
                )
            }),
        )?;
    }
    let a = actor(db).await?;
    for entry in entries {
        let table = entry["table"].as_str().ok_or(DENIED)?;
        if table == "public.invoices" && !a.has("finance.manage") {
            return Err(DENIED);
        }
    }
    replay_kind(db, r, a).await?;
    Ok(scope)
}

async fn replay_kind(db: &mut PgConnection, r: &sqlx::postgres::PgRow, a: Actor) -> Result<()> {
    let kind = r.try_get::<&str, _>("kind")?;
    if matches!(kind, "account" | "document") {
        return other::replay(db, &a, r).await;
    }
    if remaining::root(kind).is_some() {
        return remaining::replay(db, &a, r).await;
    }
    if matches!(
        kind,
        "organisation" | "organisation_contact" | "course_template"
    ) {
        return entities::replay(db, &a, r).await;
    }
    if matches!(kind, "personal_event" | "availability") {
        return if r.try_get::<&str, _>("authority")? == "owner"
            && (r.try_get::<bool, _>("applied")?
                || authorize(db, kind, r.try_get("target_id")?)
                    .await?
                    .is_some())
        {
            Ok(())
        } else {
            Err(DENIED)
        };
    }
    if matches!(kind, "topic" | "announcement" | "global_event") {
        return if a.admin && r.try_get::<&str, _>("authority")? == "admin" {
            Ok(())
        } else {
            Err(DENIED)
        };
    }
    if !matches!(kind, "course_run" | "job") {
        return Err(DENIED);
    }
    match r.try_get::<&str, _>("authority")? {
        "admin" if a.admin => Ok(()),
        "scoped" if kind == "course_run" && a.has("courses.manage") => Ok(()),
        "company" => {
            let org = r.try_get::<&str, _>("organisation_id")?;
            if !member(db, org).await? {
                return Err(DENIED);
            }
            if !r.try_get::<bool, _>("applied")? {
                let target = authorize(db, kind, r.try_get("target_id")?)
                    .await?
                    .ok_or(DENIED)?;
                if target.organisation.as_deref() != Some(org) {
                    return Err(DENIED);
                }
            }
            Ok(())
        }
        _ => Err(DENIED),
    }
}
