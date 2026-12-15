use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Link {
    p_run_id: String,
    p_url: Option<String>,
    p_expected_version: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Platform {
    p_run_id: String,
    p_expected_version: i32,
}

pub(super) async fn link(db: &mut PgConnection, p: Link) -> Result<Value> {
    edit(db, id(&p.p_run_id)?, p.p_url, p.p_expected_version, false).await
}
pub(super) async fn platform(db: &mut PgConnection, p: Platform) -> Result<Value> {
    edit(db, id(&p.p_run_id)?, None, p.p_expected_version, true).await
}
fn dns_url(url: &str) -> bool {
    if url.len() > 2048 || !url.bytes().all(|b| b.is_ascii_graphic() && b != b'\\') {
        return false;
    }
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split(['?', '/', '#']).next().unwrap_or_default();
    let host = if let Some((host, port)) = authority.split_once(':') {
        if port.len() > 5
            || !port.bytes().all(|c| c.is_ascii_digit())
            || !port.parse::<u16>().is_ok_and(|n| n > 0)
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
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}
async fn acquire(db: &mut PgConnection, sql: &'static str) -> Result<()> {
    sqlx::query(sql).fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(())
}
async fn edit(
    db: &mut PgConnection,
    key: String,
    url: Option<String>,
    expected: i32,
    company: bool,
) -> Result<Value> {
    target(db, &key).await?;
    let mut rows=sqlx::query_as::<_,(bool,Option<String>)>(
        "select t.internal,s.ends_at::text from private.start_meeting_target t left join private.start_meeting_times s on s.course_run_id=t.id where t.id=$1::text::uuid",
    ).bind(&key).fetch(&mut *db);
    let mut access = None;
    let mut last = None;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let (internal, raw) = row?;
        access = Some(internal);
        let Some(raw) = raw else { continue };
        let rank = match raw.as_str() {
            "-infinity" => (0, None),
            "infinity" => (2, None),
            _ => (1, Some(stamp(&raw)?)),
        };
        last = last.max(Some((rank, raw)));
    }
    drop(rows);
    let internal = access.ok_or(DENIED)?;
    // Preserve the original precision and offset for the write guard.
    let end = match &last {
        None => "unscheduled",
        Some(((0, _), _)) => return Err(DENIED),
        Some(((_, Some(at)), _)) if *at < Timestamp::now() => return Err(DENIED),
        Some((_, raw)) => raw.as_str(),
    };
    sqlx::query("select set_config('luminovia.meeting_last_end',$1,true)")
        .bind(end)
        .execute(&mut *db)
        .await?;
    if !internal {
        if company {
            return Err(DENIED);
        }
        acquire(
            db,
            "select singleton from private.start_link_installation for share",
        )
        .await?;
    }
    acquire(
        db,
        "select id from private.start_link_run for no key update",
    )
    .await?;
    if internal {
        acquire(
            db,
            "select singleton from private.start_link_platform for share",
        )
        .await?
    }
    acquire(db, "select id from private.start_link_org for share").await?;
    if internal {
        acquire(
            db,
            "select organisation_id from private.start_link_premium for share",
        )
        .await?
    }
    acquire(db,"select id from private.start_meeting_scope where id=current_setting('luminovia.start_run')::uuid").await?;
    if expected < 0 || url.as_deref().is_some_and(|s| !dns_url(s)) {
        return Err(BAD);
    }
    let current:Option<(Option<String>,i32,bool)>=sqlx::query_as("select url,version,company_platform from private.start_link_current where course_run_id=$1::text::uuid").bind(&key).fetch_optional(&mut *db).await?;
    let creating = current.is_none();
    let (before, old, prior) = current.unwrap_or_default();
    if old != expected {
        return Err(STALE);
    }
    let mut version = old;
    if url != before || prior != company {
        version = old.checked_add(1).ok_or(STALE)?;
        use crate::invoice_repository::business_activity as activity;
        // The run lock above serializes first writes, including absent link rows.
        let statement = if creating {
            activity::CREATED_START_LINK_CURRENT
        } else {
            activity::UPDATED_START_LINK_CURRENT
        };
        let write = sqlx::query(statement)
            .bind(&key)
            .bind(&url)
            .bind(version)
            .bind(company);
        let write = if creating { write } else { write.bind(old) };
        if write.execute(&mut *db).await?.rows_affected() != 1 {
            return Err(STALE);
        }
        let mut details = json!({"version":version,"configured":url.is_some()||company});
        if company {
            details["company_platform"] = json!(true)
        }
        audit(db, &key, "course.meeting_link.updated", details).await?;
    }
    Ok(json!({"url":url,"version":version,"can_edit":true,"company_platform":company}))
}
