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
        sqlx::query_as("select step::text,status::text,version::int from private.profiles_welcome")
            .fetch_optional(db)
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
        sqlx::query("update private.profiles_write_welcome set step=$1,status=$2,version=$3,updated_at=$5::text::timestamptz where user_id=auth.uid() and version=$4")
 .bind(q.p_step).bind(q.p_status).bind(q.p_expected_version.checked_add(1).ok_or(ReadError::Conflict)?).bind(q.p_expected_version).bind(jiff::Timestamp::now().to_string()).execute(&mut *db).await?
    };
    if result.rows_affected() != 1 {
        return Err(ReadError::Conflict);
    }
    get(db, Empty {}).await
}
