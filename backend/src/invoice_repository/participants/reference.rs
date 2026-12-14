use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Input {
    p_organisation_id: String,
    p_user_id: String,
    p_expected_version: i32,
    #[serde(deserialize_with = "nullable_reference")]
    p_reference: Option<String>,
}
// An explicit null clears the reference. A missing key must never do so.
fn nullable_reference<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<String>, D::Error> {
    Option::<String>::deserialize(d)
}
pub(super) async fn save(db: &mut PgConnection, p: Input) -> Result<Value> {
    target(db, &p.p_organisation_id, &p.p_user_id).await?;
    let user = uuid(&p.p_user_id)?;
    let reference = p.p_reference.as_deref().map(str::trim);
    if p.p_expected_version < 1
        || reference.is_some_and(|s| !(1..=64).contains(&s.chars().count()) || s.contains('\0'))
    {
        return Err(BAD);
    }
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('participant-membership:'||$1,0))")
        .bind(&user)
        .execute(&mut *db)
        .await?;
    for lock in [
        "select enabled from private.participant_edit_platform for share",
        "select id from private.participant_edit_company for share",
    ] {
        sqlx::query(lock)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    let row=sqlx::query("select version,company_reference,company_reference_written_version,company_reference_written_by::text
        from private.participant_edit_membership for update").fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let (actor, org): (String, String) =
        sqlx::query_as("select id::text,org::text from private.participant_target")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    let version: i32 = row.try_get("version")?;
    let same = reference == row.try_get::<Option<&str>, _>("company_reference")?;
    let retry = same
        && p.p_expected_version.checked_add(1) == Some(version)
        && row.try_get::<Option<i32>, _>("company_reference_written_version")? == Some(version)
        && row.try_get::<Option<&str>, _>("company_reference_written_by")? == Some(actor.as_str());
    if version != p.p_expected_version && !retry {
        return Err(ReadError::Conflict);
    }
    if same {
        return Ok(json!({"company_reference":reference,"version":version}));
    }
    let next = version.checked_add(1).ok_or(ReadError::Conflict)?;
    let changed=sqlx::query("update private.participant_edit_membership set company_reference=$1,version=$2,
        company_reference_written_by=$3::text::uuid,company_reference_written_version=$2 where version=$4")
        .bind(reference).bind(next).bind(&actor).bind(version).execute(&mut *db).await?;
    if changed.rows_affected() != 1 {
        return Err(ReadError::Conflict);
    }
    sqlx::query("insert into private.participant_edit_audit(actor_id,action,resource_id,details)
        values ($1::text::uuid,'company.participant_reference_changed',$2::text::uuid,$3::text::jsonb)")
        .bind(actor).bind(org).bind(json!({"user_id":user,"version":next}).to_string()).execute(db).await?;
    Ok(json!({"company_reference":reference,"version":next}))
}
