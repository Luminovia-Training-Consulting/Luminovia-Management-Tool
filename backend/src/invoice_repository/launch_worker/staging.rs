use super::*;
use std::collections::BTreeSet;
fn only(v: &Value, keys: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|o| o.keys().all(|k| keys.contains(&k.as_str())))
}
fn validate_item(v: &Value, t: &PgRow) -> Result<()> {
    let url = v["url"].as_str().ok_or(BAD)?;
    if !only(v, &["title", "url", "custom", "lineItem"])
        || !valid_title(v["title"].as_str().ok_or(BAD)?, 160)
        || !https(url)
        || origin(url) != origin(text(t, "target_uri")?)
    {
        return Err(BAD);
    }
    if let Some(args) = v.get("custom") {
        if canonical(args).len() > 4096 {
            return Err(BAD);
        }
        for (k, v) in args.as_object().ok_or(BAD)? {
            let s = v.as_str().ok_or(BAD)?;
            if !(1..=80).contains(&k.len())
                || !k.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                || s.chars().count() > 512
                || s.chars().any(char::is_control)
            {
                return Err(BAD);
            }
        }
    }
    if let Some(line) = v.get("lineItem") {
        if !t.try_get::<bool, _>("ags_enabled")? {
            return Err(DENIED);
        }
        if !only(
            line,
            &[
                "label",
                "scoreMaximum",
                "resourceId",
                "tag",
                "gradesReleased",
            ],
        ) || line.get("gradesReleased").is_some_and(|v| !v.is_boolean())
        {
            return Err(BAD);
        }
        ags::maximum(&line["scoreMaximum"])?;
        for (k, n) in [("label", 300), ("resourceId", 500), ("tag", 500)] {
            if let Some(v) = line.get(k) {
                let s = v.as_str().ok_or(BAD)?;
                if !valid_title(s, n) || s.chars().count() > n {
                    return Err(BAD);
                }
            }
        }
    }
    Ok(())
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receive {
    pub p_deployment: String,
    pub p_version: i32,
    pub p_data: String,
    pub p_item: Value,
}
pub async fn receive_lti_deep_link(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    body: &[u8],
) -> Result<Value> {
    receive(tx, installation, arguments(body).ok_or(BAD)?).await
}
pub async fn receive(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    s: Receive,
) -> Result<Value> {
    if !proof(&s.p_data) {
        return Err(BAD);
    }
    scope(
        tx,
        installation,
        "receive",
        Some(&s.p_deployment),
        Some(&s.p_data),
        None,
    )
    .await?;
    let t = tool(tx).await?;
    if t.try_get::<i32, _>("version")? != s.p_version || !t.try_get::<bool, _>("picker")? {
        return Err(DENIED);
    }
    let selection = if s.p_item.is_null() {
        None
    } else {
        validate_item(&s.p_item, &t)?;
        Some(s.p_item.to_string())
    };
    let row=sqlx::query("update private.lw_stage set responded=true,selection=$1::text::jsonb where not responded returning id::text,portal_origin")
      .bind(selection).fetch_optional(&mut **tx).await?.ok_or(DENIED)?;
    Ok(json!({"id":text(&row,"id")?,"origin":text(&row,"portal_origin")?}))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Register {
    #[serde(default)]
    pub p_response: bool,
    pub p_token: String,
    pub p_input: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    title: String,
    login: String,
    redirect: String,
    target: String,
    picker: Option<String>,
    jwks: String,
    scopes: Vec<String>,
}
async fn lock(db: &mut PgConnection, sql: &'static str) -> Result<()> {
    sqlx::query(sql).fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(())
}
pub async fn lti_complete_dynamic_registration(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    body: &[u8],
) -> Result<Value> {
    register(tx, installation, arguments(body).ok_or(BAD)?).await
}
pub async fn register(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    s: Register,
) -> Result<Value> {
    if !proof(&s.p_token) || !s.p_input.is_object() || canonical(&s.p_input).len() > 16384 {
        return Err(BAD);
    }
    let input: Input = serde_json::from_value(s.p_input).map_err(|_| BAD)?;
    let title = input.title.trim_matches(' ');
    if !valid_title(title, 140) {
        return Err(BAD);
    }
    let db = &mut **tx;
    scope(db, installation, "register", None, Some(&s.p_token), None).await?;
    let edition: String = sqlx::query_scalar("select edition::text from private.lw_course")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let internal = edition == "internal";
    lock(db, "select id from private.lw_run for no key update").await?;
    if internal {
        lock(db, "select singleton from private.lw_platform for share").await?;
    }
    lock(db, "select id from private.lw_org for share").await?;
    if internal {
        lock(
            db,
            "select organisation_id from private.lw_premium for share",
        )
        .await?;
    }
    let grant=sqlx::query("select provider_origin,jwks_uri,allow_roster,allow_grades from private.lw_grant for update")
        .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    lock(db, "select id from private.lw_session for share").await?;
    lock(db, "select id from private.lw_profile for share").await?;
    sqlx::query("select role from private.lw_roles order by role for share")
        .fetch_all(&mut *db)
        .await?;
    lock(db, "select run_id from private.lw_manager").await?;
    let provider = text(&grant, "provider_origin")?;
    if input.jwks != text(&grant, "jwks_uri")?
        || [&input.login, &input.redirect, &input.target]
            .into_iter()
            .chain(input.picker.iter())
            .any(|u| !https(u) || origin(u).is_none_or(|o| format!("https://{o}") != provider))
    {
        return Err(BAD);
    }
    if crate::invoice_repository::quota::reached(
        db,
        sqlx::query("select 1 from private.lw_existing limit 1 offset $1"),
        20,
    )
    .await?
    {
        return Err(BAD);
    }
    let roster = grant.try_get("allow_roster")?;
    let grades = grant.try_get("allow_grades")?;
    let scopes = input
        .scopes
        .into_iter()
        .filter(|s| allowed(s, roster, grades))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let row=sqlx::query("insert into private.lw_pending(id,run_id,title,client_id,login_uri,redirect_uri,target_uri,active,
 tool_public_key,nrps_enabled,ags_enabled,deep_link_uri,registration_scopes)
 select $9::text::uuid,run_id,$1,$10::text,$2,$3,$4,false,verification_key,$5,$6,$7,$8
 from private.lw_manager returning id::text,client_id")
        .bind(title).bind(&input.login).bind(&input.redirect).bind(&input.target).bind(scopes.iter().any(|s|s==ROSTER))
        .bind(scopes.iter().any(|s|s.starts_with(AGS))).bind(input.picker.as_deref()).bind(&scopes).bind(crate::invoice_repository::request_keys::fresh()?).bind(crate::invoice_repository::request_keys::fresh()?).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let deployment = text(&row, "id")?;
    if sqlx::query(crate::admin_activity::STAGED)
        .bind(json!({"registration":deployment,"active":false}).to_string())
        .execute(&mut *db)
        .await?
        .rows_affected()
        != 1
    {
        return Err(DENIED);
    }
    if sqlx::query("delete from private.lw_grant")
        .execute(db)
        .await?
        .rows_affected()
        != 1
    {
        return Err(DENIED);
    }
    // Construct the public response from the accepted grant, never the
    // requested scopes. The issuer, registration token and key stay private.
    let client = text(&row, "client_id")?;
    if !s.p_response {
        return Ok(json!({"id": deployment, "client_id": client, "scopes": scopes}));
    }
    let domain = reqwest::Url::parse(&input.target)
        .map_err(|_| BAD)?
        .origin()
        .ascii_serialization();
    let mut configuration = json!({
        "domain": domain.strip_prefix("https://").ok_or(BAD)?,
        "target_link_uri": input.target,
        "deployment_id": deployment,
        "claims": ["iss", "sub"],
    });
    if let Some(picker) = input.picker {
        configuration["messages"] = json!([{
            "type": "LtiDeepLinkingRequest",
            "target_link_uri": picker,
        }]);
    }
    let response = json!({
        "client_id": client,
        "client_name": title,
        "application_type": "web",
        "response_types": ["id_token"],
        "grant_types": ["implicit", "client_credentials"],
        "initiate_login_uri": input.login,
        "redirect_uris": [input.redirect],
        "jwks_uri": input.jwks,
        "token_endpoint_auth_method": "private_key_jwt",
        "scope": scopes.join(" "),
        "https://purl.imsglobal.org/spec/lti-tool-configuration": configuration,
    });
    Ok(json!({"id": deployment, "client_id": client, "scopes": scopes, "response": response}))
}
