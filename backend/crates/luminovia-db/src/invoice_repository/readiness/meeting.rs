use super::*;
mod dao;
pub(super) use dao::signatures;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SetCourseMeetingLinkInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Link {
    p_run_id: String,
    p_url: Option<String>,
    p_expected_version: i32,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SetCourseCompanyPlatformInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Platform {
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
async fn edit(
    db: &mut PgConnection,
    key: String,
    url: Option<String>,
    expected: i32,
    company: bool,
) -> Result<Value> {
    target(db, &key).await?;
    let mut access = None;
    let mut last = None;
    dao::visit_times(db, &key, |internal, raw| {
        access = Some(internal);
        if let Some(raw) = raw {
            let rank = match raw.as_str() {
                "-infinity" => (0, None),
                "infinity" => (2, None),
                _ => (1, Some(stamp(&raw)?)),
            };
            last = last.take().max(Some((rank, raw)));
        }
        Ok(())
    })
    .await?;
    let internal = access.ok_or(DENIED)?;
    // Preserve the original precision and offset for the write guard.
    let end = match &last {
        None => "unscheduled",
        Some(((0, _), _)) => return Err(DENIED),
        Some(((_, Some(at)), _)) if *at < Timestamp::now() => return Err(DENIED),
        Some((_, raw)) => raw.as_str(),
    };
    dao::set_end(db, end).await?;
    if !internal {
        if company {
            return Err(DENIED);
        }
        dao::lock(db, dao::Gate::Installation).await?;
    }
    dao::lock(db, dao::Gate::Run).await?;
    if internal {
        dao::lock(db, dao::Gate::Platform).await?;
    }
    dao::lock(db, dao::Gate::Organisation).await?;
    if internal {
        dao::lock(db, dao::Gate::Premium).await?;
    }
    dao::check_scope(db).await?;
    if expected < 0 || url.as_deref().is_some_and(|s| !dns_url(s)) {
        return Err(BAD);
    }
    let current = dao::current(db, &key).await?;
    let creating = current.is_none();
    let (before, old, prior) = current.unwrap_or_default();
    if old != expected {
        return Err(STALE);
    }
    let mut version = old;
    if url != before || prior != company {
        version = old.checked_add(1).ok_or(STALE)?;
        // The run lock above serializes first writes, including absent link rows.
        if !dao::write_current(db, creating, &key, &url, version, company, old).await? {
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
