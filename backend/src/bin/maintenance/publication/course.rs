use super::*;

pub(super) async fn run(db: &mut PgConnection, internal: bool) -> Result<u32> {
    let candidates = dao::candidates(db, internal).await?;
    let mut completed = 0;
    for (id, published, draft) in candidates {
        target(db, &id, published, draft, "course").await?;
        // A cancellation can win between the outer snapshot and the run lock.
        let Some(actor) = dao::reviewer(db).await? else {
            continue;
        };
        let mut save = db.begin().await?;
        let state = match publish(&mut save, internal, &id, actor.as_deref(), published).await {
            Ok(()) => {
                save.commit().await?;
                completed += 1;
                "published"
            }
            Err(error) => {
                save.rollback().await?;
                error.resolve(false)?;
                audit(
                    db,
                    None,
                    "course.content.review_blocked",
                    &id,
                    json!({"published_version":published,"draft_version":draft}),
                )
                .await?;
                "blocked"
            }
        };
        dao::reviewed(db, state).await?;
    }
    Ok(completed)
}
async fn publish(
    db: &mut PgConnection,
    internal: bool,
    id: &str,
    actor: Option<&str>,
    published: i32,
) -> Attempt<()> {
    let actor = actor.ok_or(Failure::Blocked("42501"))?;
    require(
        db,
        if internal {
            Gate::Platform
        } else {
            Gate::Licence
        },
    )
    .await?;
    require(db, Gate::Company).await?;
    if internal {
        require(db, Gate::Premium).await?;
    }
    reviewer(db).await?;
    let text = dao::draft(db).await?;
    luminovia_backend::invoice_repository::scheduled::curriculum(&text).map_err(|_| refused())?;
    let next = published.checked_add(1).ok_or_else(refused)?;
    dao::promote(db, next, actor).await?;
    audit(db, Some(actor), "course.content.published", id, json!({})).await?;
    Ok(())
}
