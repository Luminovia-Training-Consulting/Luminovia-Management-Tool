use super::{BAD, Result, context, lock, uuid};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CreateAccountOrganisationInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Company {
    p_request_id: Option<String>,
    p_name: Option<String>,
}

pub(super) async fn company(db: &mut PgConnection, input: Company) -> Result<Value> {
    lock(
        db,
        crate::invoice_repository::row_dao::organisation_action_actor_companies(),
    )
    .await?;
    let request = uuid(input.p_request_id.as_deref().ok_or(BAD)?)?;
    let name = input.p_name.as_deref().ok_or(BAD)?.trim();
    if !(1..=200).contains(&name.chars().count()) || name.contains('\0') {
        return Err(BAD);
    }
    let fingerprint = Sha256::digest(name.as_bytes()).to_vec();
    context(db, "luminovia.organisation_create_request", &request).await?;
    crate::invoice_repository::context_dao::Lock::actor(
        "account-organisation-create:",
        format!(":{}", request),
    )
    .acquire(&mut *db)
    .await?;
    if let Some(prior) = crate::invoice_repository::projection_dao::organisation_create_receipt()
        .row_optional(&mut *db)
        .await?
    {
        if prior.try_get::<Vec<u8>, _>("name_fingerprint")? != fingerprint {
            return Err(BAD);
        }
        let company = prior
            .try_get::<Option<&str>, _>("organisation_id")?
            .ok_or(BAD)?;
        return Ok(json!(company));
    }
    let company: String = crate::invoice_repository::request_keys::fresh()?;
    context(db, "luminovia.organisation_target", &company).await?;
    crate::invoice_repository::scoped_activity_dao::Scoped::Company(&company, name)
        .execute(db)
        .await?;
    let updated = crate::invoice_repository::scoped_activity_dao::Scoped::Clear
        .execute(db)
        .await?;
    if updated.rows_affected() == 0 {
        crate::invoice_repository::scoped_activity_dao::Scoped::Details(&company)
            .execute(db)
            .await?;
    }
    crate::invoice_repository::journal_dao::organisation_create_audit(&mut *db, &company).await?;
    crate::invoice_repository::insert_dao::organisation_create_receipt(
        db,
        &request,
        fingerprint,
        &company,
    )
    .await?;
    Ok(json!(company))
}
