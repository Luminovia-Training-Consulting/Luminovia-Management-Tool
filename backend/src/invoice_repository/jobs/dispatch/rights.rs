use super::*;
#[derive(Default)]
pub(in crate::invoice_repository::jobs) struct Rights {
    pub company: bool,
    pub schedule: bool,
    pub details: bool,
    pub duplicate: bool,
    pub edit: bool,
}
pub(in crate::invoice_repository::jobs) async fn load(
    db: &mut PgConnection,
    key: &str,
    s: &PgRow,
) -> Result<Rights> {
    if !flag(s, "manager")? {
        return Ok(Rights::default());
    }
    let r=sqlx::query("select d.*,p.commissioned,exists(select from private.dispatch_bookings b where b.job_id=d.id) as history
 from private.dispatch_dependencies d join private.dispatch_prices p on p.id=d.id where d.id=$1::text::uuid")
 .bind(key).fetch_one(&mut *db).await?;
    let linked = optional(s, "course_run_id")?.is_some();
    let courses = flag(s, "courses")?;
    let now = Timestamp::now();
    let jobs=bounded(sqlx::query("select course_session_id::text,starts_at::text,ends_at::text from private.dispatch_job_times where job_id=$1::text::uuid limit 50001")
 .bind(key).fetch_all(&mut *db).await?)?;
    let mut mapping = BTreeSet::new();
    let mut upcoming = true;
    for row in &jobs {
        let start = text(row, "starts_at")?;
        upcoming &= stamp(start)? > now;
        if let Some(id) = optional(row, "course_session_id")? {
            mapping.insert((id, start, text(row, "ends_at")?));
        }
    }
    let edit = !flag(&r, "history")?;
    let commission = flag(&r, "commissioned")?;
    let duplicate =
        linked && !jobs.is_empty() && courses && upcoming && (!commission || flag(s, "gross")?);
    let changeable = matches!(text(s, "status")?, "draft" | "published") && edit && upcoming;
    let dedicated = !flag(&r, "sibling")? && !flag(&r, "enrolled")?;
    let mut schedule = changeable && (!linked || courses && dedicated);
    let mut company = changeable && linked && dedicated && !commission && !flag(s, "archived")?;
    for key in [
        "published",
        "owned",
        "requested",
        "rooms",
        "classes",
        "contact",
        "resources",
        "meeting",
    ] {
        company &= !flag(&r, key)?;
    }
    if linked && (company || schedule) {
        let slots=bounded(sqlx::query("select id::text,starts_at::text,ends_at::text,attendance,reviewed,evidence from private.dispatch_course_times where job_id=$1::text::uuid limit 50001")
 .bind(key).fetch_all(&mut *db).await?)?;
        schedule &= mapping.len() == jobs.len() && mapping.len() == slots.len();
        for row in &slots {
            let start = text(row, "starts_at")?;
            company &= stamp(start)? > now;
            schedule &= mapping.contains(&(text(row, "id")?, start, text(row, "ends_at")?))
                && !flag(row, "attendance")?
                && !flag(row, "reviewed")?
                && !flag(row, "evidence")?;
        }
    }
    if company {
        company = !briefing::custom(db, key).await?
    }
    let details = company && schedule && courses && text(s, "status")? == "draft";
    Ok(Rights {
        company,
        schedule,
        details,
        duplicate,
        edit,
    })
}
