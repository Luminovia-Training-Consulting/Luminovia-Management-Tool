use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Share {
    p_run_id: String,
    p_version_id: String,
    p_audience: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Remove {
    p_run_id: String,
    p_exam_id: String,
}

async fn keys(db: &mut PgConnection, version: &str, exam: &str) -> Result<()> {
    sqlx::query("select set_config('luminovia.timed_version',$1,true),set_config('luminovia.timed_paper',$2,true)")
 .bind(version).bind(exam).execute(db).await?;
    Ok(())
}
async fn files(db: &mut PgConnection, share: bool) -> Result<()> {
    let sql = if share {
        "select id from private.timed_pdf_document for update"
    } else {
        "select id from private.timed_pdf_document for share"
    };
    require(db, sql).await?;
    require(db, "select id from private.timed_pdf_version for share").await
}
pub(super) async fn share(db: &mut PgConnection, input: Share) -> Result<Value> {
    let run = id(&input.p_run_id)?;
    let version = id(&input.p_version_id)?;
    let audience = input.p_audience.as_str();
    let editor = lock(db, &run, true).await?;
    if !matches!(audience, "students" | "exam_staff")
        || (audience == "exam_staff" && !editor.grader())
    {
        return Err(DENIED);
    }
    keys(db, &version, "").await?;
    if !editor.internal {
        files(db, true).await?
    }
    let source = sqlx::query(
        "select required,untimed,scheduled,scanned,registered,resource,other_intake,other_exam,
 key_intake,key_conflict,student_conflict from private.timed_exam_source",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let required = exam_setting(&source, "required")?;
    if !editor.internal {
        if !required
            || !flag(&source, "scanned")?
            || flag(&source, "registered")?
            || flag(&source, "resource")?
            || flag(&source, "other_exam")?
        {
            return Err(DENIED);
        }
        if audience == "exam_staff" {
            if !flag(&source, "key_intake")? || flag(&source, "key_conflict")? {
                return Err(DENIED);
            }
        } else if flag(&source, "other_intake")? || flag(&source, "student_conflict")? {
            return Err(DENIED);
        }
    }
    if audience == "students"
        && !(exam_setting(&source, "untimed")? || (required && flag(&source, "scheduled")?))
    {
        return Err(DENIED);
    }
    let existing: Option<(String, String, bool)> = sqlx::query_as(
        "select id::text,audience,removed_at is null from private.timed_pdf_links
 where version_id=$1::text::uuid for update",
    )
    .bind(&version)
    .fetch_optional(&mut *db)
    .await?;
    let milestone = crate::invoice_repository::course_hooks::Milestone::ExamDocument
        .arm(
            db,
            audience == "students" && existing.as_ref().is_none_or(|v| !v.2),
        )
        .await?;
    let key = if let Some((key, previous, live)) = existing {
        if previous != audience {
            return Err(DENIED);
        }
        if live && !editor.internal {
            return Ok(Value::String(key));
        }
        sqlx::query("update private.timed_pdf_links set removed_at=null where id=$1::text::uuid")
            .bind(&key)
            .execute(&mut *db)
            .await?;
        key
    } else {
        sqlx::query_scalar(
            "insert into private.timed_pdf_links(run_id,version_id,audience,created_by)
 values($1::text::uuid,$2::text::uuid,$3,auth.uid()) returning id::text",
        )
        .bind(&run)
        .bind(&version)
        .bind(audience)
        .fetch_one(&mut *db)
        .await?
    };
    milestone.finish(db, &key).await?;
    keys(db, &version, &key).await?;
    audit(
        db,
        &key,
        "course.exam_pdf_shared",
        Some(json!({"course_run_id":run,"version_id":version,"audience":audience})),
    )
    .await?;
    Ok(Value::String(key))
}
pub(super) async fn remove(db: &mut PgConnection, input: Remove) -> Result<Value> {
    let run = id(&input.p_run_id)?;
    let key = id(&input.p_exam_id)?;
    let editor = lock(db, &run, true).await?;
    keys(db, "", &key).await?;
    if !editor.internal {
        let version: String =
            sqlx::query_scalar("select version_id::text from private.timed_owned_pdf")
                .fetch_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
        keys(db, &version, &key).await?;
        files(db, false).await?;
    }
    let audience:String=sqlx::query_scalar("select audience from private.timed_pdf_links where id=$1::text::uuid and removed_at is null for update")
 .bind(&key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    if audience == "exam_staff" && !editor.grader() {
        return Err(DENIED);
    }
    let changes=sqlx::query("update private.timed_pdf_links set removed_at=$2::text::timestamptz where id=$1::text::uuid and removed_at is null")
 .bind(&key).bind(jiff::Timestamp::now().to_string()).execute(&mut *db).await?;
    if changes.rows_affected() != 1 {
        return Err(DENIED);
    }
    audit(
        db,
        &key,
        "course.exam_pdf_removed",
        Some(json!({"course_run_id":run})),
    )
    .await?;
    Ok(Value::Null)
}
