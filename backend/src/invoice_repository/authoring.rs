//! Check the final state of an already locked offer. An unavailable scope
//! leaves the existing row hooks in charge, including legacy imports.
use super::{ReadError, links::secure_url, period::bounded, records::cents};
use sqlx::{PgConnection, Row, postgres::PgRow};
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
fn uuid_text(value: &str) -> Result<String> {
    crate::identifiers::parse_uuid_bytes(value).map_err(|_| BAD)?;
    Ok(value.to_ascii_lowercase())
}

fn text<'a>(r: &'a PgRow, name: &str) -> Result<Option<&'a str>> {
    Ok(r.try_get(name)?)
}
fn flag(r: &PgRow, name: &str) -> Result<bool> {
    Ok(r.try_get::<Option<bool>, _>(name)?.unwrap_or(false))
}

pub(super) async fn lock_delivery(db: &mut PgConnection, run: &str) -> Result<()> {
    crate::invoice_repository::context_dao::Lock::identifier("training-delivery:", run)
        .acquire(db)
        .await?;
    Ok(())
}

async fn delivery(db: &mut PgConnection, run: &str) -> Result<()> {
    lock_delivery(db, run).await?;
    let rows = bounded(
        sqlx::query(
            "select mode,venue_type,platform,meeting_url,company_platform,
        default_mode,default_venue_type,default_platform,default_meeting_url
        from private.authoring_sessions where run_id=$1::text::uuid limit 50001",
        )
        .bind(run)
        .fetch_all(db)
        .await?,
    )?;
    validate_delivery(rows)
}

fn validate_delivery(rows: Vec<PgRow>) -> Result<()> {
    for r in rows {
        validate_session(
            text(&r, "mode")?.or(text(&r, "default_mode")?),
            text(&r, "venue_type")?.or(text(&r, "default_venue_type")?) == Some("object"),
            flag(&r, "company_platform")?
                || text(&r, "platform")?.or(text(&r, "default_platform")?) == Some("company"),
            text(&r, "meeting_url")?.or(text(&r, "default_meeting_url")?),
        )?;
    }
    Ok(())
}

pub(super) fn validate_session(
    mode: Option<&str>,
    venue: bool,
    company: bool,
    url: Option<&str>,
) -> Result<()> {
    if matches!(mode, Some("onsite" | "hybrid")) && !venue {
        return Err(BAD);
    }
    if matches!(mode, Some("online" | "hybrid")) && !company && !url.is_some_and(secure_url) {
        return Err(BAD);
    }
    Ok(())
}

pub(super) async fn publish_run(db: &mut PgConnection, run: &str) -> Result<()> {
    let run = uuid_text(run)?;
    local_context!(&mut *db, "author_run" => &run).await?;
    let published: Option<bool> =
        sqlx::query_scalar("select published from private.authoring_runs where id=$1::text::uuid")
            .bind(&run)
            .fetch_optional(&mut *db)
            .await?;
    if published == Some(false) {
        delivery(db, &run).await?;
        local_context!(db, "author_published" => &run).await?;
    }
    Ok(())
}

pub(super) async fn template(
    db: &mut PgConnection,
    template: &str,
    run: Option<&str>,
) -> Result<()> {
    let template = uuid_text(template)?;
    let run = run.map(uuid_text).transpose()?;
    local_context!(&mut *db,
        "author_template" => &template,
        "author_existing" => run.as_deref().unwrap_or(""),
    )
    .await?;
    let linked: Option<bool> = sqlx::query_scalar("select linked from private.authoring_template")
        .fetch_optional(&mut *db)
        .await?;
    match linked {
        Some(true) => return Err(BAD),
        Some(false) => {
            local_context!(db, "author_reuse" => "checked").await?;
        }
        None => {}
    }
    Ok(())
}

async fn content(db: &mut PgConnection, r: &PgRow) -> Result<()> {
    if text(r, "creation_origin")? != Some("company")
        || flag(r, "urgent")?
        || flag(r, "claimed")?
        || flag(r, "building")?
    {
        return Ok(());
    }
    for field in ["description", "template_description", "syllabus"] {
        if text(r, field)?.is_some_and(|v| !v.trim().is_empty()) {
            return Ok(());
        }
    }
    use super::publication_material::{Source, evidence};
    let found = evidence(db, Source::Authoring)
        .await?
        .ok_or(ReadError::TooLarge)?;
    if !found {
        return Err(BAD);
    }
    Ok(())
}

fn block(r: &PgRow, active: bool, was_active: bool, filled: bool) -> Result<bool> {
    if flag(r, "detached")? {
        return Err(BAD);
    }
    if !flag(r, "bound")? {
        return Ok(true);
    }
    if !flag(r, "same_job")? {
        return Err(BAD);
    }
    // The original hook also revokes approval on withdrawal. Never bypass it.
    if !active {
        return Ok(!was_active);
    }
    if !flag(r, "authorized_publication")?
        || filled && flag(r, "provisional")?
        || text(r, "title")? != text(r, "reviewed_title")?
        || text(r, "description")? != text(r, "reviewed_description")?
        || text(r, "terms")? != text(r, "reviewed_terms")?
        || text(r, "rate_unit")? != Some("fixed_total")
        || text(r, "currency")? != Some("EUR")
    {
        return Err(BAD);
    }
    let Some(fee) = text(r, "reviewed_fee")?.and_then(|v| v.parse::<i64>().ok()) else {
        return Ok(false);
    };
    if cents(r.try_get("amount")?)? != fee || cents(r.try_get("total_amount")?)? != fee {
        return Err(BAD);
    }
    Ok(true)
}

pub(super) async fn offer(db: &mut PgConnection, job: &str, status: &str) -> Result<()> {
    local_context!(&mut *db, "author_job" => @identifier: job).await?;
    let Some(row) =
        sqlx::query("select *,course_run_id::text as run_key from private.authoring_offer")
            .fetch_optional(&mut *db)
            .await?
    else {
        return Ok(());
    };
    let old = text(&row, "status")?.ok_or(BAD)?;
    let active = matches!(status, "published" | "filled");
    let reviewed = block(
        &row,
        active,
        matches!(old, "published" | "filled"),
        status == "filled",
    )?;
    let opening = status == "published" && old != status;
    if flag(&row, "company_internal")? {
        if !flag(&row, "assigned")? {
            return Err(BAD);
        }
        if opening {
            sqlx::query("select id from private.authoring_company for share")
                .fetch_optional(&mut *db)
                .await?
                .ok_or(BAD)?;
            let (direct, roster): (bool, bool) =
                sqlx::query_as("select direct,roster from private.authoring_staff")
                    .fetch_one(&mut *db)
                    .await?;
            if !direct && !roster {
                return Err(BAD);
            }
        }
    }
    if let Some(run) = text(&row, "run_key")? {
        if opening {
            content(db, &row).await?;
        }
        if active && old != status {
            delivery(db, run).await?;
        }
    }
    local_context!(db,
        "author_state" => status,
        "author_block" => if reviewed{"checked"}else{""},
        "author_link" => text(&row,"run_key")?.unwrap_or_default(),
    )
    .await?;
    Ok(())
}

pub(super) async fn clear(db: &mut PgConnection) -> Result<()> {
    local_context!(db,
        "author_state" => "",
        "author_link" => "",
        "author_block" => "",
        "author_job" => "",
        "author_run" => "",
        "author_published" => "",
        "author_reuse" => "",
        "author_template" => "",
        "author_existing" => "",
    )
    .await?;
    Ok(())
}
