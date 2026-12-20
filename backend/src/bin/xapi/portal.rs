#[path = "../common/api_key_prefix.rs"]
mod api_key_prefix;
use super::*;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};

pub(super) struct Portal {
    pub(super) base: Url,
    pub(super) principal: String,
    token: String,
    client: Client,
}

impl Portal {
    pub(super) async fn login() -> Result<Self> {
        let portal = service(&env("LMS_XAPI_PORTAL_URL")?)?;
        if portal.scheme() != "https" || !matches!(portal.path(), "/backend" | "/backend/") {
            return Err(());
        }
        for key in ["PORTAL_RUST_STORAGE_ONLY", "PORTAL_RUST_EDGE_USERS"] {
            if std::env::var_os(key).is_some() && !flag(key)? {
                return Err(());
            }
        }
        for key in ["PORTAL_APP_ORIGIN", "SUPABASE_PUBLIC_URL"] {
            if std::env::var_os(key).is_some() {
                let url = service(&env(key)?)?;
                if url.origin() != portal.origin()
                    || (if key == "PORTAL_APP_ORIGIN" {
                        url.path() != "/"
                    } else {
                        !matches!(url.path(), "/backend" | "/backend/")
                    })
                {
                    return Err(());
                }
            }
        }
        let key = env("LMS_XAPI_PORTAL_PUBLISHABLE_KEY")?;
        if key.len() > 512
            || !key.strip_prefix("sb_publishable_").is_some_and(|s| {
                !s.is_empty()
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            })
        {
            return Err(());
        }
        let email = env("LMS_XAPI_PORTAL_EMAIL")?;
        let password = env("LMS_XAPI_PORTAL_PASSWORD")?;
        let client = client(15)?;
        let mut auth = portal.clone();
        auth.set_path("/backend/auth/v1/token");
        auth.set_query(Some("grant_type=password"));
        let response = client
            .post(auth)
            .header("apikey", &key)
            .header(CONTENT_TYPE, "application/json")
            .json(&json!({"email":email,"password":password}))
            .send()
            .await
            .map_err(|_| ())?;
        if !response.status().is_success() {
            return Err(());
        }
        let value: Value = bounded(response, 64 * 1024).await?;

        let token = value
            .get("access_token")
            .and_then(Value::as_str)
            .filter(|s| {
                !s.starts_with(api_key_prefix::SECRET)
                    && !s.is_empty()
                    && s.len() <= 16_384
                    && !s
                        .bytes()
                        .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
            })
            .ok_or(())?
            .to_owned();
        let principal = value
            .pointer("/user/id")
            .and_then(Value::as_str)
            .filter(|s| uuid(s))
            .ok_or(())?
            .to_owned();
        Ok(Self {
            base: portal,
            principal,
            token,
            client,
        })
    }

    pub(super) async fn export(&self, id: &str, from: &str, until: &str) -> Result<Option<Value>> {
        if !uuid(id) {
            return Err(());
        }
        millis(from)?;
        millis(until)?;
        let value = self
            .rpc(
                "course_xapi_statements",
                json!({"p_run_id":id,"p_from":from,"p_until":until}),
                8 * 1024 * 1024,
            )
            .await?;
        Ok(value)
    }

    pub(super) async fn monitor(&self, report: &super::windows::Report) -> Result<()> {
        let failure = if report.failure.is_number() || report.failure == "transport" {
            json!("delivery")
        } else {
            report.failure.clone()
        };
        let value=self.rpc("report_course_xapi_delivery",json!({
            "p_run_id":report.course,"p_through":report.through,"p_submitted":report.submitted,
            "p_retries":report.retries,"p_failure":failure
        }),4096).await?;
        if value == Some(Value::Bool(true)) {
            Ok(())
        } else {
            Err(())
        }
    }

    async fn rpc(&self, name: &str, args: Value, limit: usize) -> Result<Option<Value>> {
        if !matches!(
            name,
            "course_xapi_statements" | "report_course_xapi_delivery"
        ) {
            return Err(());
        }
        let mut url = self.base.clone();
        url.set_path(&format!("/backend/rest/v1/rpc/{name}"));
        let res = self
            .client
            .post(url)
            .header(AUTHORIZATION, format!("Bearer {}", self.token))
            .header(CONTENT_TYPE, "application/json")
            .json(&args)
            .send()
            .await
            .map_err(|_| ())?;
        let ok = res.status().is_success();
        let value = bounded(res, limit).await?;
        if ok {
            Ok(Some(value))
        } else if name == "course_xapi_statements" && value["code"] == "54000" {
            Ok(None)
        } else {
            Err(())
        }
    }
}

async fn bounded(response: reqwest::Response, limit: usize) -> Result<Value> {
    if response.content_length().is_some_and(|n| n > limit as u64) {
        return Err(());
    }
    let mut r = response;
    let mut bytes = Vec::new();
    while let Some(chunk) = r.chunk().await.map_err(|_| ())? {
        if bytes.len().saturating_add(chunk.len()) > limit {
            return Err(());
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| ())
}
