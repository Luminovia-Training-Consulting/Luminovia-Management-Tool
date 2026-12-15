use super::*;
use std::cmp::Reverse;
use std::collections::HashMap;

pub(super) async fn configuration(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let settings=sqlx::query("select version::int,smtp_enabled,smtp_host,smtp_port::int,smtp_security,smtp_sender_email,smtp_sender_name,
 smtp_configured,imap_enabled,imap_host,imap_port::int,imap_security,imap_configured from private.oversight_transport")
 .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let mut tests = HashMap::new();
    let rows=super::super::ordered_rows::first(db,sqlx::query("select protocol::text,status::text,error_code,created_at::text,finished_at::text from private.oversight_tests t order by t.protocol,t.created_at desc")).await?;
    for r in rows {
        tests.insert(text(&r,"protocol")?,json!({"status":text(&r,"status")?,"error_code":optional(&r,"error_code")?,
 "created_at":at(&r,"created_at")?,"finished_at":optional(&r,"finished_at")?.as_deref().map(instant).transpose()?}));
    }
    let mut out = json!({"version":settings.try_get::<i32,_>("version")?});
    for protocol in ["smtp", "imap"] {
        let key = |field: &str| format!("{protocol}_{field}");
        out[protocol] = json!({"enabled":flag(&settings,&key("enabled"))?,"host":optional(&settings,&key("host"))?,
 "port":settings.try_get::<Option<i32>,_>(key("port").as_str())?,"security":optional(&settings,&key("security"))?,
 "credentials_configured":flag(&settings,&key("configured"))?,"last_test":tests.remove(protocol)});
    }
    out["smtp"]["sender_name"] = json!(optional(&settings, "smtp_sender_name")?);
    out["smtp"]["sender_email"] = json!(optional(&settings, "smtp_sender_email")?);
    Ok(out)
}

type Failure = (Reverse<jiff::Timestamp>, String, Value);
fn invitation(r: &PgRow, retry: bool, timestamp_field: &str) -> Result<Failure> {
    let id = text(r, "id")?;
    let failed = text(r, timestamp_field)?;
    let rejected = flag(r, "delivery_rejected")?;
    Ok((
        Reverse(stamp(&failed)?),
        id.clone(),
        json!({"id":id,"kind":"invitation","status":if rejected{"failed"}else{"uncertain"},
 "recipient":text(r,"email")?,"created_at":at(r,"created_at")?,"failed_at":instant(&failed)?,"error_code":null,
 "retry_allowed":retry&&rejected&&flag(r,"unclaimed")?}),
    ))
}
async fn internal(db: &mut PgConnection, actor: &PgRow, out: &mut Vec<Failure>) -> Result<()> {
    let access = flag(actor, "users")? && flag(actor, "roles")?;
    let admin = flag(actor, "admin")?;
    let management = flag(actor, "management")?;
    let gross = flag(actor, "gross")?;
    // Keep each timestamp range indexable and in one statement snapshot; the
    // bounded merge reproduces coalesce(completed_at, created_at), then id.
    let invitations = sqlx::query(
        "(select i.id::text,email,created_at::text,completed_at::text,delivery_rejected,unclaimed,
                 requested_role::text,organisation_id::text
          from private.oversight_invites i where completed_at is not null
          order by i.completed_at desc,i.id limit 80)
         union all
         (select i.id::text,email,created_at::text,completed_at::text,delivery_rejected,unclaimed,
                 requested_role::text,organisation_id::text
          from private.oversight_invites i where completed_at is null
          order by i.created_at desc,i.id limit 80)",
    )
    .fetch_all(&mut *db)
    .await?;
    let invitations = crate::invoice_repository::period::priority_page(invitations, 80, |row| {
        let at = row
            .try_get::<Option<&str>, _>("completed_at")?
            .unwrap_or(row.try_get("created_at")?);
        Ok((false, stamp(at)?))
    })?;
    let ids = invitations
        .iter()
        .map(|r| text(r, "id"))
        .collect::<Result<Vec<_>>>()?;
    let mut dispatches = HashMap::new();
    for r in sqlx::query("select id::text,status::text,delivery_class_bound,placed from private.oversight_dispatch where id=any($1::text[]::uuid[])").bind(&ids).fetch_all(db).await?{
 let valid=text(&r,"status")?=="failed"&&(!flag(&r,"delivery_class_bound")?||flag(&r,"placed")?);
 dispatches.entry(text(&r,"id")?).and_modify(|v|*v=false).or_insert(valid);
 }
    for row in invitations {
        let role = text(&row, "requested_role")?;
        let assignable = match role.as_str() {
            "admin" | "management" => admin,
            "senior_lecturer" | "lecturer" | "guest" | "client" | "participant" => {
                admin || management
            }
            _ => false,
        };
        let scoped = optional(&row, "organisation_id")?.is_none()
            || match role.as_str() {
                "participant" => dispatches.get(&text(&row, "id")?) == Some(&true),
                "client" => gross,
                _ => true,
            };
        let timestamp_field = if row.try_get::<Option<&str>, _>("completed_at")?.is_some() {
            "completed_at"
        } else {
            "created_at"
        };
        out.push(invitation(
            &row,
            access && assignable && scoped,
            timestamp_field,
        )?);
    }
    Ok(())
}
async fn academy(db: &mut PgConnection, out: &mut Vec<Failure>) -> Result<()> {
    for row in sqlx::query("select id::text,email,created_at::text,delivery_rejected,status::text,unclaimed,company_invitation,delivery_course_bound,current_course
 from private.oversight_academy i order by i.created_at desc,i.id limit 80").fetch_all(db).await?{
 let scoped=flag(&row,"current_course")?||(!flag(&row,"company_invitation")?&&!flag(&row,"delivery_course_bound")?);
        out.push(invitation(&row,scoped&&text(&row,"status")?=="failed","created_at")?);
 }
    Ok(())
}
pub(super) async fn failures(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let actor = sqlx::query(
        "select edition,users,roles,gross,admin,management,writable from private.oversight_actor where mail",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    // Expire a reservation before sorting and applying the 80-row limit.
    let cutoff = crate::invoice_repository::period::deadline(jiff::Timestamp::now(), -15 * 60)?;
    sqlx::query("select set_config('luminovia.invite_stale_before',$1,true)")
        .bind(cutoff)
        .execute(&mut *db)
        .await?;
    let mut out = Vec::new();
    if text(&actor, "edition")? == "internal" {
        internal(db, &actor, &mut out).await?
    } else {
        academy(db, &mut out).await?
    }
    let writable = flag(&actor, "writable")?;
    let is_internal = text(&actor, "edition")? == "internal";
    // Limit deliveries first, then read their retry keys in the same snapshot.
    // A failed delivery can have several receipts, but occupies one list row.
    let mut rows = sqlx::query(
        "select f.id::text,f.state::text,f.created_at::text,f.finished_at::text,
         f.error_code,f.active,f.confirmed,f.recipient,f.kind,f.same_occurrence,
         r.outbox_id::text as receipt
         from (select * from private.oversight_failures order by finished_at desc,id limit 80) f
         left join private.oversight_retries r on r.outbox_id=f.id",
    )
    .fetch(db);
    let mut deliveries = HashMap::new();
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        let key = text(&row, "id")?;
        let receipt = row.try_get::<Option<&str>, _>("receipt")?.is_some();
        let (_, tries) = deliveries.entry(key).or_insert((row, 0usize));
        *tries += usize::from(receipt);
    }
    for (key, (row, tries)) in deliveries {
        let state = text(&row, "state")?;
        let retry = writable
            && flag(&row, "active")?
            && flag(&row, "confirmed")?
            && crate::invoice_repository::mail_settings::course_retry_allowed(
                &state,
                row.try_get::<Option<bool>, _>("same_occurrence")? == Some(true),
                tries,
                is_internal,
                row.try_get("kind")?,
            );
        let failed = text(&row, "finished_at")?;
        out.push((Reverse(stamp(&failed)?),key.clone(),json!({"id":key,"kind":"course","status":state,
 "recipient":optional(&row,"recipient")?,"created_at":at(&row,"created_at")?,"failed_at":instant(&failed)?,"error_code":optional(&row,"error_code")?,"retry_allowed":retry})));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    Ok(Value::Array(
        out.into_iter().take(80).map(|(_, _, row)| row).collect(),
    ))
}
