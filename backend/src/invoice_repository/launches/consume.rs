use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Authorization {
    p_login_hint: String,
    p_message_hint: String,
    p_browser_proof: String,
    p_client_id: String,
    p_redirect_uri: String,
    p_nonce: String,
    p_state: String,
    #[serde(default)]
    p_service_claims: bool,
    #[serde(default)]
    p_message_claims: bool,
}
// Only emit claims derived from the locked deployment and the authorised placement.
// The signing service owns the issuer, service origins and private signing key.
fn message_claims(launch: &Value, role: &str) -> Value {
    let deep = launch["deep_link_data"].is_string();
    let mut claims = json!({
        "message_type": if deep { "LtiDeepLinkingRequest" } else { "LtiResourceLinkRequest" },
        "version": "1.3.0",
        "deployment_id": launch["id"],
        "target_link_uri": launch["target_uri"],
        "roles": [format!("http://purl.imsglobal.org/vocab/lis/v2/membership#{}", role)],
        "context": {
            "id": launch["context_id"],
            "type": ["http://purl.imsglobal.org/vocab/lis/v2/course#CourseOffering"]
        }
    });
    if !deep {
        claims["resource_link"] =
            json!({"id": launch.get("resource_link_id").unwrap_or(&launch["id"])});
        if let Some(custom) = launch["resource_custom"]
            .as_object()
            .filter(|map| !map.is_empty())
        {
            claims["custom"] = Value::Object(custom.clone());
        }
    }
    claims
}
fn hint(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
fn valid(s: &str, max: usize) -> bool {
    (1..=max).contains(&s.chars().count()) && !s.chars().any(char::is_control)
}
fn digest(s: &str) -> String {
    format!("{:x}", Sha256::digest(s.as_bytes()))
}
pub(super) async fn consume(db: &mut PgConnection, q: Authorization) -> Result<Value> {
    if !hint(&q.p_login_hint)
        || !hint(&q.p_message_hint)
        || !valid(&q.p_nonce, 255)
        || !valid(&q.p_state, 2048)
    {
        return Err(BAD);
    }
    let browser = id(&q.p_browser_proof)?;
    sqlx::query("select set_config('luminovia.launch_hint',$1,true),set_config('luminovia.launch_message',$2,true),set_config('luminovia.launch_browser',$3,true)")
 .bind(digest(&q.p_login_hint)).bind(digest(&q.p_message_hint)).bind(digest(&browser)).execute(&mut *db).await?;
    let tool = tool(db).await?;
    if text(&tool, "client_id")? != q.p_client_id
        || text(&tool, "redirect_uri")? != q.p_redirect_uri
    {
        return Err(DENIED);
    }
    let reg = text(&tool, "id")?;
    let portal = optional(&tool, "portal_origin")?;
    let link = optional(&tool, "resource_link_id")?;
    let selection = resolve(db, &tool, portal, link).await?;
    sqlx::query("delete from private.launch_consume_expire where registration_id=$1::text::uuid")
        .bind(reg)
        .execute(&mut *db)
        .await?;
    let expiry = expires(30)?;
    sqlx::query("insert into private.launch_consume_replay(registration_id,nonce_hash,state_hash,expires_at)
 values($1::text::uuid,$2,$3,$4::text::timestamptz)").bind(reg).bind(hash(&q.p_nonce)).bind(hash(&q.p_state)).bind(expiry).execute(&mut *db).await?;
    sqlx::query("insert into private.launch_consume_subject(registration_id,user_id) values($1::text::uuid,auth.uid())
 on conflict(registration_id,user_id) do nothing").bind(reg).execute(&mut *db).await?;
    let subject: String =
        sqlx::query_scalar("select subject_id::text from private.launch_consume_subject")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    let mut out = json!({"id":reg,"subject":subject,"client_id":q.p_client_id,
 "context_id":text(&tool,"context_id")?,"target_uri":selection.target,"redirect_uri":q.p_redirect_uri,"role":selection.role});
    if portal.is_some() {
        sqlx::query(
            "delete from private.launch_consume_purge where registration_id=$1::text::uuid",
        )
        .bind(reg)
        .execute(&mut *db)
        .await?;
        let data = secret()?;
        let expiry = expires(15)?;
        let result=sqlx::query("insert into private.launch_consume_selection(data_hash,registration_id,registration_version,actor,session_id,portal_origin,expires_at)
 select $1,registration,version,auth.uid(),session_id,portal_origin,$2::text::timestamptz from private.launch_scope")
 .bind(hash(&data)).bind(expiry).execute(&mut *db).await?;
        if result.rows_affected() != 1 {
            return Err(DENIED);
        }
        out["deep_link_data"] = Value::String(data);
    } else if let Some(link) = link {
        out["resource_link_id"] = json!(link);
        out["resource_custom"] = selection.custom.unwrap_or(Value::Null);
    }
    if flag(&tool, "ags_enabled")? {
        out["ags_enabled"] = Value::Bool(true);
        let lines: Vec<String> =
            sqlx::query_scalar("select id::text from private.launch_columns limit 2")
                .fetch_all(&mut *db)
                .await?;
        if let [line] = lines.as_slice() {
            out["ags_lineitem"] = json!(line)
        }
    }
    if flag(&tool, "nrps_enabled")? {
        out["nrps_enabled"] = Value::Bool(true)
    }
    let registered = tool.try_get::<Option<Vec<String>>, _>("registration_scopes")?;
    if q.p_message_claims {
        out["message_claims"] = message_claims(&out, selection.role);
        if out["deep_link_data"].is_string() {
            // Match selection::project: at most one resource, staged for review.
            // Only the signing gateway knows the public callback origin.
            let settings = json!({
                "accept_types": ["ltiResourceLink"],
                "accept_presentation_document_targets": ["window"],
                "accept_multiple": false,
                "accept_lineitem": out["ags_enabled"] == true,
                "auto_create": false,
            });
            out["deep_link_settings"] = settings;
        }
        // Bind the short-lived token to this one-time authorization. Entropy
        // failure rolls the transaction back before the hint is consumed.
        let issued = jiff::Timestamp::now().as_second();
        let token_id = crate::invoice_repository::request_keys::fresh()?;
        out["token_claims"] = json!({
            "iat": issued,
            "exp": issued + 120,
            "jti": token_id,
        });
    }
    if q.p_service_claims {
        const NRPS: &str =
            "https://purl.imsglobal.org/spec/lti-nrps/scope/contextmembership.readonly";
        let scopes = registered
            .as_ref()
            .map(|list| list.iter().map(String::as_str).collect::<Vec<_>>());
        let roster =
            out["nrps_enabled"] == true && scopes.as_ref().is_none_or(|s| s.contains(&NRPS));
        let mut claims = json!({"roster": roster});
        // Only relative paths leave the repository. The signing gateway owns the service origin.
        let launch = crate::lti_ags::Launch {
            id: reg,
            ags_enabled: out["ags_enabled"] == true,
            ags_lineitem: out["ags_lineitem"].as_str(),
            registration_scopes: scopes.as_deref(),
        };
        if let Some(ags) = crate::lti_ags::ags_claims("", launch).endpoint {
            claims["ags"] = json!({"scope":ags.scope,"lineitems":ags.lineitems});
            if let Some(line) = ags.lineitem {
                claims["ags"]["lineitem"] = Value::String(line);
            }
        }
        out["service_claims"] = claims;
    }
    if let Some(scopes) = registered {
        out["registration_scopes"] = json!(scopes);
    }
    // All preceding writes depend on the still-live hint. Consume it last.
    // Losing the race or hitting the expiry rolls back the entire transaction.
    let result =
        sqlx::query("delete from private.launch_consume_hint where registration_id=$1::text::uuid")
            .bind(reg)
            .execute(db)
            .await?;
    if result.rows_affected() != 1 {
        return Err(DENIED);
    }
    Ok(out)
}
