use super::*;

pub(super) async fn history(db: &mut PgConnection, p: Page) -> Result<Value> {
    scope(db, &p.p_organisation_id, None).await?;
    sqlx::query("select org from private.participant_internal")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let c = p.cursor(100)?;
    let rows=sqlx::query("select e.id::text,e.kind,e.occurred_at::text,e.source from (
        select id,null::text kind,created_at occurred_at,'mail' source from private.participant_dispatches
        union all select id,null,created_at,'link' from private.participant_requests
        union all select id,action,created_at,'audit' from private.participant_receipts
        union all select id,kind,occurred_at,'activity' from private.participant_events
        ) e where $1::text is null or (e.occurred_at,e.id)<($1::text::timestamptz,$2::text::uuid)
        order by e.occurred_at desc,e.id desc limit $3")
        .bind(c.at).bind(c.key).bind(c.limit+1).fetch_all(db).await?;
    let mut items = Vec::new();
    for r in rows {
        let kind = match r.try_get::<&str, _>("source")? {
            "mail" => "email_invite_requested",
            "link" => "user_id_link_requested",
            "audit" => match r.try_get::<&str, _>("kind")? {
                "company.participant_link_accepted" => "association_confirmed",
                "company.participant_reference_changed" => "reference_changed",
                _ => return Err(INVALID),
            },
            "activity" => r.try_get("kind")?,
            _ => return Err(INVALID),
        };
        items.push(json!({"id":r.try_get::<&str,_>("id")?,"kind":kind,"occurred_at":instant(r.try_get("occurred_at")?)?}));
    }
    Ok(page(items, c.limit))
}

pub(super) async fn invitations(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let observed: String =
        sqlx::query_scalar("select transaction_timestamp()::text from private.participant_learner")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    let now = stamp(&observed)?;
    let cutoff = now
        .checked_sub(jiff::SignedDuration::from_hours(14 * 24))
        .map_err(|_| INVALID)?;
    let rows=bounded(sqlx::query("select i.id::text,i.name,i.version,i.created_at::text,i.expires_at::text from (
        select id,name,version,created_at,null::timestamptz expires_at from private.participant_mail where created_at>$1::text::timestamptz
        union all select id,name,version,created_at,expires_at from private.participant_link where expires_at>$2::text::timestamptz
        ) i order by i.created_at,i.id limit $3").bind(utc(cutoff)).bind(observed).bind(LIMIT).fetch_all(db).await?)?;
    let mut items = Vec::new();
    for r in rows {
        let (source, expires) = match r.try_get::<Option<&str>, _>("expires_at")? {
            Some(at) => ("luminovia_user_id", instant(at)?),
            None => (
                "email",
                utc(stamp(r.try_get("created_at")?)?
                    .checked_add(jiff::SignedDuration::from_hours(14 * 24))
                    .map_err(|_| INVALID)?),
            ),
        };
        items.push(json!({"organisation_id":r.try_get::<&str,_>("id")?,"organisation_name":r.try_get::<&str,_>("name")?,
            "version":r.try_get::<i32,_>("version")?,"source":source,"expires_at":expires}));
    }
    Ok(Value::Array(items))
}
