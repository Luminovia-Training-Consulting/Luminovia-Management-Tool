//! Trusted service bridge for the portal edge adapter. A token ID and digest
//! must match one row before a subject is established. Rate changes survive
//! rejected plans. Native writes and last-used metadata share a savepoint.
use super::*;
use crate::{
    identifiers::parse_uuid_bytes,
    invoice_repository::{REQUEST, access, plan, targets},
};
use sqlx::Connection;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    p_id: String,
    p_secret_hash: String,
    p_operation: String,
    p_input: Value,
}
const PATH: &str = "/rpc/use_account_api_token";
const LIFECYCLE: [&str; 3] = ["status", "published", "archived"];

impl InvoiceRepository {
    /// Invoke only after the service credential has been verified by the edge
    /// adapter. Never register this method in signed-user RPC dispatch.
    pub async fn use_account_api_token(&self, tenant: &str, body: &[u8]) -> Result<Vec<u8>> {
        let p: Envelope = arguments(body).ok_or(BAD)?;
        let result = self.account_token_request(tenant, p).await?;
        serde_json::to_vec(&result).map_err(|_| INVALID)
    }

    /// The native portal already decoded and validated the arguments. Pass
    /// ownership through without constructing a second credential-bearing
    /// HTTP body. Both transports use the same grant and transaction checks.
    pub async fn execute_portal_token(
        &self,
        tenant: &str,
        (p_id, p_secret_hash): (String, String),
        p_operation: String,
        p_input: Value,
    ) -> Result<Value> {
        if !p_input.is_object() {
            return Err(BAD);
        }
        self.account_token_request(
            tenant,
            Envelope {
                p_id,
                p_secret_hash,
                p_operation,
                p_input,
            },
        )
        .await
    }

    async fn account_token_request(&self, tenant: &str, p: Envelope) -> Result<Value> {
        if parse_uuid_bytes(&p.p_id).is_err()
            || p.p_secret_hash.len() != 64
            || !p
                .p_secret_hash
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Ok(json!({"error":"PT401"}));
        }
        let mut tx = self
            .writer
            .as_ref()
            .ok_or(ReadError::Unavailable)?
            .begin()
            .await?;
        sqlx::query("set transaction isolation level serializable, read write")
            .execute(&mut *tx)
            .await?;
        sqlx::query("set local role authenticated")
            .execute(&mut *tx)
            .await?;
        sqlx::query("set local statement_timeout = '3000ms'")
            .execute(&mut *tx)
            .await?;
        sqlx::query("set local datestyle = 'ISO, YMD'")
            .execute(&mut *tx)
            .await?;
        sqlx::query(REQUEST)
            .bind("{}")
            .bind("/rpc/installation_capabilities")
            .execute(&mut *tx)
            .await?;
        sqlx::query("select installation_id from private.portal_installation where installation_id=$1::text::uuid").bind(tenant).fetch_optional(&mut *tx).await?.ok_or(ReadError::Denied)?;
        sqlx::query(REQUEST)
            .bind("{}")
            .bind(PATH)
            .execute(&mut *tx)
            .await?;
        let result = process(&mut tx, p).await?;
        tx.commit().await?;
        Ok(result)
    }
}
async fn process(db: &mut PgConnection, p: Envelope) -> Result<Value> {
    let unauthorized = json!({"error":"PT401"});
    sqlx::query("select set_config('luminovia.service_token',$1,true),set_config('luminovia.service_digest',$2,true)").bind(p.p_id.to_ascii_lowercase()).bind(&p.p_secret_hash).execute(&mut *db).await?;
    let Some(user) = sqlx::query_scalar::<_, String>(
        "select id::text from private.staff_token_profile for share",
    )
    .fetch_optional(&mut *db)
    .await?
    else {
        return Ok(unauthorized);
    };
    let Some(token)=sqlx::query("select scopes,expires_at::text,revoked_at is not null revoked,window_started_at::text,window_requests::int from private.staff_token_meter where user_id=$1::text::uuid for update").bind(&user).fetch_optional(&mut *db).await? else{return Ok(unauthorized)};
    let now = jiff::Timestamp::now();
    let action_at = now.to_string();
    if token.try_get::<bool, _>("revoked")? || stamp(token.try_get("expires_at")?)? <= now {
        return Ok(unauthorized);
    }
    let claims = json!({"sub":user,"role":"authenticated","aal":"aal1"}).to_string();
    sqlx::query(REQUEST)
        .bind(&claims)
        .bind(PATH)
        .execute(&mut *db)
        .await?;
    let account:Option<Vec<String>>=sqlx::query_scalar("select g.scopes from private.staff_token_grants g join private.staff_token_account u on u.id=g.user_id join private.reader_identity a on a.id=u.id
 where a.operational and exists(select from private.staff_token_permissions)").fetch_optional(&mut *db).await?;
    let Some(current) = account else {
        return Ok(unauthorized);
    };
    let scopes = token.try_get::<Vec<String>, _>("scopes")?;
    if scopes.iter().any(|s| !current.contains(s)) {
        return Ok(unauthorized);
    }
    let Some((start, next)) = super::super::token_meter::charge(&token, now)? else {
        return Ok(json!({"error":"PT429"}));
    };
    let charged=sqlx::query("update private.staff_token_meter set window_started_at=$1::text::timestamptz,window_requests=$2").bind(start).bind(next).execute(&mut *db).await?;
    if charged.rows_affected() != 1 {
        return Err(INVALID);
    }
    sqlx::query("select set_config('luminovia.service_digest','',true)")
        .execute(&mut *db)
        .await?;
    let mut native = db.begin().await?;
    let outcome = invoke(&mut native, &user, &scopes, &p.p_operation, p.p_input).await;
    match outcome {
        Ok(value) => {
            sqlx::query("select set_config('request.path',$1,true),set_config('luminovia.service_digest',$2,true)").bind(PATH).bind(&p.p_secret_hash).execute(&mut *native).await?;
            let touch = sqlx::query(
                "update private.staff_token_meter set last_used_at=$1::text::timestamptz",
            )
            .bind(&action_at)
            .execute(&mut *native)
            .await?;
            if touch.rows_affected() != 1 {
                return Err(INVALID);
            }
            native.commit().await?;
            Ok(value)
        }
        Err(code) => {
            native.rollback().await?;
            Ok(json!({"error":code}))
        }
    }
}

fn code(e: ReadError) -> &'static str {
    match e {
        ReadError::Denied => "42501",
        ReadError::PasswordSetup | ReadError::AuthenticatorRequired => "PT401",
        ReadError::RateLimited => "PT429",
        ReadError::Conflict
        | ReadError::ExistingCourse
        | ReadError::AcademyCourseUnpublished
        | ReadError::AcademyCourseCapacityReached => "PT409",
        ReadError::BadRequest => "22023",
        ReadError::TooLarge => "54000",
        ReadError::FinancialReview => "PT403",
        _ => "PT500",
    }
}
fn kind(v: &Value) -> bool {
    matches!(v.as_str(), Some("job" | "course_template" | "course_run"))
}
async fn invoke(
    db: &mut PgConnection,
    user: &str,
    scopes: &[String],
    operation: &str,
    input: Value,
) -> std::result::Result<Value, &'static str> {
    let args = input.as_object().ok_or("22023")?;
    if !crate::invoice_repository::json_budget::fits(&input, 524_288) {
        return Err("22023");
    }
    let readable = scopes.iter().any(|s| s == "planning.read");
    let writable = scopes.iter().any(|s| s == "planning.write");
    let allowed = |names: &[&str]| args.keys().all(|name| names.contains(&name.as_str()));
    let path = match operation {
        "token_planning_targets" => {
            if !readable || !kind(&input["p_kind"]) {
                return Err("PT403");
            }
            if !allowed(&["p_kind", "p_query", "p_after_id", "p_limit"]) {
                return Err("22023");
            }
            "/rpc/platform_json_targets"
        }
        "token_planning_plan" => {
            if !allowed(&["p_document", "p_request_id", "p_apply"])
                || !input["p_apply"].is_boolean()
                || !input["p_request_id"].is_string()
            {
                return Err("22023");
            }
            let ops = input["p_document"]["operations"]
                .as_array()
                .ok_or("22023")?;
            let (courses,jobs):(bool,bool)=sqlx::query_as("select exists(select from private.reader_grants where permission='courses.manage'),exists(select from private.reader_grants where permission='jobs.manage')").fetch_one(&mut *db).await.map_err(|_|"PT500")?;
            for op in ops {
                if !kind(&op["kind"]) {
                    return Err("PT403");
                }
                match op["action"].as_str() {
                    Some("read") if readable => {}
                    Some("update")
                        if writable
                            && !LIFECYCLE.iter().any(|k| op["values"].get(*k).is_some()) => {}
                    _ => return Err("PT403"),
                }
                if !(if op["kind"] == "job" { jobs } else { courses }) {
                    return Err("42501");
                }
            }
            "/rpc/platform_json_plan"
        }
        _ => return Err("PT403"),
    };
    sqlx::query("select set_config('request.path',$1,true)")
        .bind(path)
        .execute(&mut *db)
        .await
        .map_err(|_| "PT500")?;
    access::authorize(db, user, path, false)
        .await
        .map_err(code)?;
    if operation == "token_planning_targets" {
        return targets::search_service(db, input).await.map_err(code);
    }
    let mut response = plan::execute_service(db, input).await.map_err(code)?;
    for item in response["results"].as_array_mut().ok_or("PT500")? {
        if let Some(fields) = item.get_mut("editable").and_then(Value::as_array_mut) {
            fields.retain(|v| !v.as_str().is_some_and(|s| LIFECYCLE.contains(&s)));
        }
    }
    Ok(response)
}
