use super::*;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "SetCompanyParticipantReferenceInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Input {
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
    crate::invoice_repository::context_dao::Lock::key(format!("participant-membership:{}", user))
        .acquire(&mut *db)
        .await?;
    if !dao::lock_reference(db).await? {
        return Err(DENIED);
    }
    let row = crate::invoice_repository::projection_dao::participant_edit_membership()
        .row_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let (actor, org): (String, String) =
        crate::invoice_repository::projection_dao::participant_target()
            .record_optional(&mut *db)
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
    if !dao::change(
        db,
        dao::Membership::Reference {
            reference,
            actor: &actor,
        },
        next,
        version,
    )
    .await?
    {
        return Err(ReadError::Conflict);
    }
    crate::invoice_repository::journal_dao::participant_edit_audit(
        db,
        &actor,
        &org,
        &(json!({"user_id":user,"version":next}).to_string()),
    )
    .await?;
    Ok(json!({"company_reference":reference,"version":next}))
}
