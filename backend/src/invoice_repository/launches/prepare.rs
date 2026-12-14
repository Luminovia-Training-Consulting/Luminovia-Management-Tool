use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Launch {
    p_registration_id: String,
    p_browser_proof: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Placement {
    p_registration_id: String,
    p_browser_proof: String,
    #[serde(deserialize_with = "nullable")]
    p_resource_link_id: Option<String>,
    #[serde(deserialize_with = "nullable")]
    p_portal_origin: Option<String>,
}
fn nullable<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<String>, D::Error> {
    Option::<String>::deserialize(d)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Registration {
    p_run_id: String,
    p_initiation_uri: String,
    p_jwks_uri: String,
    p_tool_key: Value,
    p_roster: bool,
    p_grades: bool,
}
pub(super) async fn launch(db: &mut PgConnection, q: Launch) -> Result<Value> {
    placement(
        db,
        Placement {
            p_registration_id: q.p_registration_id,
            p_browser_proof: q.p_browser_proof,
            p_resource_link_id: None,
            p_portal_origin: None,
        },
    )
    .await
}
pub(super) async fn placement(db: &mut PgConnection, q: Placement) -> Result<Value> {
    let reg = id(&q.p_registration_id)?;
    let proof = id(&q.p_browser_proof)?;
    let link = q.p_resource_link_id.as_deref().map(id).transpose()?;
    if let Some(portal) = q.p_portal_origin.as_deref() {
        if link.is_some() || portal.len() > 255 || provider(portal)? != portal.to_ascii_lowercase()
        {
            return Err(BAD);
        }
    }
    sqlx::query("select set_config('luminovia.launch_registration',$1,true),set_config('luminovia.launch_link',$2,true)")
 .bind(&reg).bind(link.as_deref().unwrap_or_default()).execute(&mut *db).await?;
    let tool = tool(db).await?;
    let selection = resolve(db, &tool, q.p_portal_origin.as_deref(), link.as_deref()).await?;
    let login = secret()?;
    let message = secret()?;
    sqlx::query("delete from private.launch_prepare_remove where registration_id=$1::text::uuid")
        .bind(&reg)
        .execute(&mut *db)
        .await?;
    let expiry = expires(db, 5).await?;
    let result=sqlx::query("insert into private.launch_prepare_hint(hint_hash,message_hash,browser_hash,registration_id,registration_version,actor,session_id,expires_at,resource_link_id,portal_origin)
 select $1,$2,$3,registration,version,auth.uid(),session_id,$4::text::timestamptz,$5::text::uuid,$6 from private.launch_scope")
 .bind(hash(&login)).bind(hash(&message)).bind(hash(&proof)).bind(expiry).bind(link).bind(q.p_portal_origin).execute(db).await?;
    if result.rows_affected() != 1 {
        return Err(DENIED);
    }
    Ok(
        json!({"id":reg,"client_id":text(&tool,"client_id")?,"login_uri":text(&tool,"login_uri")?,"target_uri":selection.target,"login_hint":login,"message_hint":message}),
    )
}
pub(super) async fn registration(db: &mut PgConnection, q: Registration) -> Result<Value> {
    let run = id(&q.p_run_id)?;
    sqlx::query("select set_config('luminovia.launch_run',$1,true)")
        .bind(&run)
        .execute(&mut *db)
        .await?;
    lock(db, true).await?;
    if !https(&q.p_initiation_uri) || !https(&q.p_jwks_uri) {
        return Err(BAD);
    }
    let issuer = provider(&q.p_initiation_uri)?;
    if provider(&q.p_jwks_uri)? != issuer {
        return Err(BAD);
    }
    let verification_key = jwk(&q.p_tool_key)?;
    let token = secret()?;
    sqlx::query("delete from private.launch_begin_remove where run_id=$1::text::uuid")
        .bind(run)
        .execute(&mut *db)
        .await?;
    let expiry = expires(db, 15).await?;
    let result=sqlx::query("insert into private.launch_begin_grant(token_hash,run_id,actor,session_id,provider_origin,jwks_uri,verification_key,allow_roster,allow_grades,expires_at)
 select $1,id,auth.uid(),session_id,$2,$3,$4::text::jsonb,$5,$6,$7::text::timestamptz from private.launch_scope where manager and premium")
 .bind(hash(&token)).bind(issuer).bind(q.p_jwks_uri).bind(verification_key).bind(q.p_roster).bind(q.p_grades).bind(expiry).execute(db).await?;
    if result.rows_affected() != 1 {
        return Err(DENIED);
    }
    Ok(Value::String(token))
}
