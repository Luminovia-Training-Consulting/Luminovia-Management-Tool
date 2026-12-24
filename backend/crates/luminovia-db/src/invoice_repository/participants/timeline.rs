use super::*;

pub(super) async fn history(db: &mut PgConnection, p: Page) -> Result<Value> {
    scope(db, &p.p_organisation_id, None).await?;
    crate::invoice_repository::row_dao::participant_internal()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let c = p.cursor(100)?;
    let rows = dao::history(db, &c).await?;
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
    crate::invoice_repository::row_dao::participant_learner()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let now = jiff::Timestamp::now();
    let cutoff = now
        .checked_sub(jiff::SignedDuration::from_hours(14 * 24))
        .map_err(|_| INVALID)?;
    let rows = bounded(dao::invitations(db, &utc(cutoff), &utc(now)).await?)?;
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
