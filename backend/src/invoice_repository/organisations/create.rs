use super::{BAD, Result, context, lock, uuid};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Company {
    p_request_id: Option<String>,
    p_name: Option<String>,
}

pub(super) async fn company(db: &mut PgConnection, input: Company) -> Result<Value> {
    lock(
        db,
        "select id from private.organisation_action_actor where companies",
    )
    .await?;
    let request = uuid(input.p_request_id.as_deref().ok_or(BAD)?)?;
    let name = input.p_name.as_deref().ok_or(BAD)?.trim();
    if !(1..=200).contains(&name.chars().count()) || name.contains('\0') {
        return Err(BAD);
    }
    let fingerprint = Sha256::digest(name.as_bytes()).to_vec();
    context(db, "luminovia.organisation_create_request", &request).await?;
    sqlx::query(
        "select pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended(
        'account-organisation-create:'||auth.uid()::text||':'||$1,0))",
    )
    .bind(&request)
    .execute(&mut *db)
    .await?;
    if let Some(prior) = sqlx::query(
        "select name_fingerprint,organisation_id::text from private.organisation_create_receipt",
    )
    .fetch_optional(&mut *db)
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
    let company: String = sqlx::query_scalar("select gen_random_uuid()::text")
        .fetch_one(&mut *db)
        .await?;
    context(db, "luminovia.organisation_target", &company).await?;
    sqlx::query("insert into private.organisation_create_org(id,name,country,time_zone,industry,city,tags,archived_at)
        values($1::text::uuid,$2,null,'Europe/Berlin','','','{}'::text[],null)")
        .bind(&company).bind(name).execute(&mut *db).await?;
    let updated = sqlx::query("update private.organisation_create_details set private_notes=''")
        .execute(&mut *db)
        .await?;
    if updated.rows_affected() == 0 {
        sqlx::query(
            "insert into private.organisation_create_details(organisation_id,private_notes) values($1::text::uuid,'')",
        )
        .bind(&company)
        .execute(&mut *db)
        .await?;
    }
    sqlx::query(
        "insert into private.organisation_create_audit(actor_id,action,resource_id,details)
        values(auth.uid(),'organisation.saved',$1::text::uuid,'{\"created\":true}'::jsonb)",
    )
    .bind(&company)
    .execute(&mut *db)
    .await?;
    sqlx::query("insert into private.organisation_create_receipt(actor_id,request_id,name_fingerprint,organisation_id)
        values(auth.uid(),$1::text::uuid,$2,$3::text::uuid)")
        .bind(&request).bind(fingerprint).bind(&company).execute(db).await?;
    Ok(json!(company))
}
