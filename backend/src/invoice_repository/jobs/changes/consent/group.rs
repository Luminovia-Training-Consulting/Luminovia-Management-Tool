mod write_dao;
use super::*;
pub(super) async fn submit(
    db: &mut PgConnection,
    root: &Case,
    course: &schedule::Course,
) -> Result<()> {
    let run = root.original["course_run_id"].as_str().ok_or(STALE)?;
    let existing = bounded(write_dao::roots(db, run).await?)?;
    if !existing.is_empty()
        && Context::load(db, &existing)
            .await?
            .groups
            .values()
            .any(|g| matches!(g.status(), "ready" | "awaiting_consent"))
    {
        return Err(STALE);
    }
    crate::invoice_repository::row_dao::replan_jobs()
        .drain(&mut *db)
        .await?;
    crate::invoice_repository::row_dao::replan_runs()
        .optional(&mut *db)
        .await?
        .ok_or(STALE)?;
    let hash = course.token().ok_or(STALE)?;
    if !write_dao::reserve(db, &root.key, hash).await? {
        return Err(STALE);
    }
    local_context!(&mut *db, "amend_group" => &root.key).await?;
    let keys = write_dao::siblings(db, &root.claim).await?;
    if keys.len() >= 20 {
        return Err(STALE);
    }
    let claims = source::load(db, &keys).await?;
    for key in keys {
        let s = claims.get(&key).ok_or(STALE)?;
        target(db, &key).await?;
        let proposed =
            validation::normalize(&s.snapshot, &json!({"sessions":root.proposed["sessions"]}))?;
        validation::validate(db, s, &proposed, Some(course), false).await?;
        let encoded = s.encoded()?;
        let teacher = text(&s.row, "lecturer_id")?;
        let id = write_dao::insert(
            db,
            write_dao::Sibling {
                claim: &key,
                teacher,
                reason: &root.reason,
                original: &encoded,
                proposed: proposed.to_string(),
                fingerprint: fingerprint(&encoded),
                group: &root.key,
            },
        )
        .await?;
        write_dao::submitted(
            db,
            &id,
            json!({"reason":root.reason,"proposed":proposed}).to_string(),
        )
        .await?;
        notify(db, &id, BTreeSet::from([teacher.to_owned()]), false).await?;
    }
    target(db, &root.claim).await
}
pub(super) async fn validate(
    db: &mut PgConnection,
    cases: &[Case],
    course: &schedule::Course,
) -> Result<()> {
    let first = cases.first().ok_or(STALE)?;
    let group = first.group.as_deref().ok_or(STALE)?;
    let root = cases.iter().find(|r| r.key == group).ok_or(STALE)?;
    if !course.shared()
        || cases.iter().any(|r| {
            r.group.as_deref() != Some(group)
                || !r.consented()
                || r.proposed["sessions"] != root.proposed["sessions"]
        })
    {
        return Err(STALE);
    }
    if let Some(hash) = root.offer_hash.as_ref() {
        if course.token().as_ref() != Some(hash) {
            return Err(STALE);
        }
    } else if write_dao::unfilled(db).await? {
        return Err(STALE);
    }
    let ids = crate::invoice_repository::projection_dao::replan_claims()
        .scalar_all::<String>(&mut *db)
        .await?;
    let mut claims = cases.iter().map(|r| r.claim.as_str()).collect::<Vec<_>>();
    claims.sort_unstable();
    if claims != ids {
        return Err(STALE);
    }
    if crate::invoice_repository::projection_dao::change_courses_for_id(
        root.original["course_run_id"].as_str().ok_or(STALE)?,
    )
    .scalar_one::<bool>(&mut *db)
    .await?
        && !write_dao::lock_lms(db).await?
    {
        return Err(DENIED);
    }
    Ok(())
}
pub(super) async fn announce(db: &mut PgConnection, run: &str) -> Result<()> {
    let recipients = bounded(
        crate::invoice_repository::projection_dao::replan_students()
            .scalar_all::<String>(&mut *db)
            .await?,
    )?;
    notify(db, run, recipients.into_iter().collect(), true).await
}
