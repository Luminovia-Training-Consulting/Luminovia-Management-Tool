use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
    p_step: String,
    p_status: String,
    p_expected_version: i32,
}

pub(super) async fn get(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let (step, status, version): (Option<String>, Option<String>, Option<i32>) =
        crate::invoice_repository::projection_dao::profiles_welcome()
            .record_optional(db)
            .await?
            .ok_or(DENIED)?;
    Ok(
        json!({"step":step.as_deref().unwrap_or("welcome"),"status":status.as_deref().unwrap_or("active"),"version":version.unwrap_or(0)}),
    )
}

pub(super) async fn save(db: &mut PgConnection, q: Save) -> Result<Value> {
    if !(0..i32::MAX).contains(&q.p_expected_version)
        || !matches!(
            q.p_step.as_str(),
            "welcome"
                | "profile"
                | "jobs"
                | "availability"
                | "client"
                | "calendar"
                | "collaboration"
                | "files"
                | "contracts"
                | "notifications"
                | "administration"
                | "finish"
        )
        || !matches!(
            q.p_status.as_str(),
            "active" | "paused" | "completed" | "skipped"
        )
    {
        return Err(BAD);
    }
    let result = if q.p_expected_version == 0 {
        sqlx::query("insert into private.profiles_write_welcome(user_id,step,status,version) values(auth.uid(),$1,$2,1) on conflict(user_id) do nothing")
 .bind(q.p_step).bind(q.p_status).execute(&mut *db).await?
    } else {
        crate::invoice_repository::mutation_dao::update_profiles_write_welcome(
            &mut *db,
            q.p_step,
            q.p_status,
            q.p_expected_version
                .checked_add(1)
                .ok_or(ReadError::Conflict)?,
            q.p_expected_version,
            jiff::Timestamp::now().to_string(),
        )
        .await?
    };
    if result.rows_affected() != 1 {
        return Err(ReadError::Conflict);
    }
    get(db, Empty {}).await
}
