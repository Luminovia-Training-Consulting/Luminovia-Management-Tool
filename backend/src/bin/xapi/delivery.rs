use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::time::Duration;

const RETRYABLE: [u16; 6] = [408, 429, 500, 502, 503, 504];

pub(super) struct Lrs {
    pub(super) endpoint: Url,
    pub(super) username: String,
    password: String,
    client: Client,
}

#[derive(Serialize)]
pub(super) struct Receipt {
    pub submitted: u64,
    pub retries: u64,
    pub pending: u64,
    pub failure: Value,
}

impl Lrs {
    pub(super) fn load() -> Result<Self> {
        let endpoint = super::service(&super::env("LMS_XAPI_LRS_ENDPOINT")?)?;
        let username = super::env("LMS_XAPI_LRS_USERNAME")?;
        let password = super::env("LMS_XAPI_LRS_PASSWORD")?;
        if username.contains(':') {
            return Err(());
        }
        let client = super::client(10)?;
        Ok(Self {
            endpoint,
            username,
            password,
            client,
        })
    }

    pub(super) async fn send(&self, archive: &Value) -> Result<Receipt> {
        super::profile::validate(archive)?;
        let statements = archive
            .get("statements")
            .and_then(Value::as_array)
            .ok_or(())?;

        let version = archive
            .get("xapi_version")
            .and_then(Value::as_str)
            .ok_or(())?;
        let mut target = self.endpoint.clone();
        let path = format!("{}/statements", target.path().trim_end_matches('/'));
        target.set_path(&path);
        let authorization = format!(
            "Basic {}",
            STANDARD.encode(format!("{}:{}", self.username, self.password))
        );
        let mut submitted = 0u64;
        let mut retries = 0u64;
        for statement in statements {
            let id = statement.get("id").and_then(Value::as_str).ok_or(())?;
            let body = serde_json::to_vec(statement).map_err(|_| ())?;
            let mut success = false;
            for attempt in 0..3 {
                let response = self
                    .client
                    .put(target.clone())
                    .query(&[("statementId", id)])
                    .header("Authorization", &authorization)
                    .header("Content-Type", "application/json")
                    .header("X-Experience-API-Version", version)
                    .body(body.clone())
                    .send()
                    .await;
                let (status, retry_after) = match response {
                    Ok(r) => {
                        let status = r.status().as_u16();
                        let after = r
                            .headers()
                            .get("retry-after")
                            .and_then(|h| h.to_str().ok())
                            .and_then(|s| s.parse::<u64>().ok());
                        drop(r);
                        (status, after)
                    }
                    Err(_) => (0, None),
                };
                if status == 204 {
                    submitted += 1;
                    success = true;
                    break;
                }
                if attempt == 2 || (status != 0 && !RETRYABLE.contains(&status)) {
                    return Ok(Receipt {
                        submitted,
                        retries,
                        pending: (statements.len() as u64) - submitted,
                        failure: if status == 0 {
                            json!("transport")
                        } else {
                            json!(status)
                        },
                    });
                }
                retries += 1;
                let backoff = 250u64.saturating_mul(1u64 << attempt);
                tokio::time::sleep(Duration::from_millis(
                    retry_after
                        .unwrap_or(0)
                        .saturating_mul(1000)
                        .max(backoff)
                        .min(5000),
                ))
                .await;
            }
            if !success {
                return Err(());
            }
        }
        Ok(Receipt {
            submitted,
            retries,
            pending: 0,
            failure: Value::Null,
        })
    }
}
