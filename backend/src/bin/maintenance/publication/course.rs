use super::*;

pub(super) async fn run(db: &mut PgConnection, internal: bool) -> Result<u32> {
    if !internal {
        sqlx::query("select installation_id from portal_publication.pin for share")
            .fetch_one(&mut *db)
            .await?;
    }
    let candidates = sqlx::query_as::<_, (String, i32, i32)>(
        "select r.id::text,d.published_version,d.draft_version
        from portal_publication.runs r join portal_publication.due_reviews d on d.run_id=r.id
        order by d.publish_at,d.run_id limit 20 for no key update of r skip locked",
    )
    .fetch_all(&mut *db)
    .await?;
    let mut completed = 0;
    for (id, published, draft) in candidates {
        target(db, &id, published, draft, "course").await?;
        // A cancellation can win between the outer snapshot and the run lock.
        let Some(row)=sqlx::query("select scheduler_id::text from portal_publication.review where state='scheduled' and publish_at<=clock_timestamp() for update")
            .fetch_optional(&mut *db).await? else{continue};
        let actor: Option<&str> = row.try_get(0)?;
        let mut save = db.begin().await?;
        let state = match publish(&mut save, internal, &id, actor, published).await {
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
        one(
            sqlx::query("update portal_publication.review set state=$1 where state='scheduled'")
                .bind(state)
                .execute(&mut *db)
                .await?,
        )?;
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
    if internal {
        lock(
            db,
            "select singleton from portal_publication.platform for share",
        )
        .await?;
    } else {
        lock(db, "select installation_id from portal_publication.licence").await?;
    }
    lock(db, "select id from portal_publication.company for share").await?;
    if internal {
        lock(
            db,
            "select organisation_id from portal_publication.premium for share",
        )
        .await?;
    }
    reviewer(db).await?;
    let text = sqlx::query_scalar::<_, String>(
        "select content::text from portal_publication.draft for update",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(Failure::Blocked("42501"))?;
    luminovia_backend::invoice_repository::scheduled::curriculum(&text).map_err(|_| refused())?;
    let next = published.checked_add(1).ok_or_else(refused)?;
    // Copy the locked JSONB directly, retaining numeric precision and its author.
    one(sqlx::query(
        "insert into portal_publication.revisions(course_run_id,version,content,published_by)
        select course_run_id,$1,content,$2::text::uuid from portal_publication.draft",
    )
    .bind(next)
    .bind(actor)
    .execute(&mut *db)
    .await?)?;
    one(sqlx::query("delete from portal_publication.draft")
        .execute(&mut *db)
        .await?)?;
    sqlx::query("update portal_publication.enrolments set course_content_version=$1 where course_content_version is null")
        .bind(next).execute(&mut *db).await?;
    audit(db, Some(actor), "course.content.published", id, json!({})).await?;
    Ok(())
}
