use super::target::Target;
use luminovia_backend::identifiers::canonical_uuid;
use reqwest::{
    Client, Method, RequestBuilder, Url,
    header::{AUTHORIZATION, HeaderMap, HeaderValue},
};
use serde_json::{Value, json};

pub(super) struct Fixture {
    pub(super) client: Client,
    pub(super) base: Url,
    anon: String,
    service_key: String,
    password: String,
    session_limit: usize,
    pub(super) owned_ids: Vec<String>,
}

pub(super) struct Actor {
    pub(super) id: String,
    pub(super) headers: HeaderMap,
}

async fn send_ok(
    request: RequestBuilder,
    failure: &'static str,
) -> Result<reqwest::Response, &'static str> {
    let response = request.send().await.map_err(|_| failure)?;
    if response.status().is_success() {
        Ok(response)
    } else {
        Err(failure)
    }
}

async fn json_ok(request: RequestBuilder, failure: &'static str) -> Result<Value, &'static str> {
    let response = send_ok(request, failure).await?;
    let bytes = super::samples::body(response, 64 * 1024)
        .await
        .ok_or(failure)?;
    serde_json::from_slice(&bytes).map_err(|_| failure)
}

impl Fixture {
    pub(super) fn new(target: &Target) -> Result<Self, &'static str> {
        if !matches!(target.sessions, 15 | 25)
            || target.anon.is_empty()
            || target.service.is_empty()
            || target.password.is_empty()
            || target.base.scheme() != "http"
            || target.base.host_str() != Some("127.0.0.1")
            || target.base.path() != "/"
            || target.base.query().is_some()
            || target.base.fragment().is_some()
            || !target.base.username().is_empty()
            || target.base.password().is_some()
        {
            return Err("invalid QA fixture settings");
        }
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .map_err(|_| "could not initialize QA HTTP client")?;
        Ok(Self {
            client,
            base: target.base.clone(),
            anon: target.anon.clone(),
            service_key: target.service.clone(),
            password: target.password.clone(),
            session_limit: target.sessions,
            owned_ids: Vec::new(),
        })
    }

    pub(super) async fn actor(&mut self, name: &str) -> Result<Actor, &'static str> {
        if self.owned_ids.len() >= self.session_limit
            || name.is_empty()
            || name.len() > 48
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err("invalid QA actor request");
        }
        let email = format!("qa-{name}-{}@example.invalid", crate::uuid()?);
        let created: Value = json_ok(
            self.service(Method::POST, "/auth/v1/admin/users")
                .json(&json!({"email": email, "password": self.password, "email_confirm": true})),
            "could not create QA account",
        )
        .await?;
        let id = created
            .get("id")
            .or_else(|| created.get("user").and_then(|u| u.get("id")))
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .ok_or("invalid QA account response")?
            .to_owned();
        if !canonical_uuid(&id) {
            return Err("invalid QA account response");
        }
        self.owned_ids.push(id.clone());

        send_ok(
            self.service(Method::POST, "/rest/v1/user_roles")
                .header("Prefer", "return=minimal")
                .json(&json!({"user_id": id, "role": "lecturer"})),
            "could not assign QA role",
        )
        .await?;

        send_ok(
            self.service(Method::PATCH, &format!("/rest/v1/profiles?id=eq.{id}"))
                .header("Prefer", "return=minimal")
                .json(&json!({"display_name": format!("Fictional {name}")})),
            "could not name QA account",
        )
        .await?;

        let signed_in: Value = json_ok(
            self.client
                .post(self.url("/auth/v1/token?grant_type=password"))
                .header("apikey", &self.anon)
                .bearer_auth(&self.anon)
                .json(&json!({"email": email, "password": self.password})),
            "could not sign in QA account",
        )
        .await?;
        let access_token = signed_in
            .get("access_token")
            .and_then(Value::as_str)
            .filter(|token| !token.is_empty())
            .ok_or("invalid QA session response")?
            .to_owned();
        if signed_in
            .get("user")
            .and_then(|user| user.get("id"))
            .and_then(Value::as_str)
            != Some(id.as_str())
        {
            return Err("QA sign-in identity mismatch");
        }
        let mut headers = HeaderMap::new();
        headers.insert(
            "apikey",
            HeaderValue::from_str(&self.anon).map_err(|_| "invalid QA API key")?,
        );
        headers.insert("origin", HeaderValue::from_static(super::target::ORIGIN));
        headers.insert(
            AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {access_token}"))
                .map_err(|_| "invalid QA session token")?,
        );
        Ok(Actor { id, headers })
    }

    pub(super) async fn finish(self) -> Result<(), &'static str> {
        super::cleanup::rows(&self, &self.owned_ids).await?;
        let mut failed = false;
        for id in &self.owned_ids {
            failed |= send_ok(
                self.service(Method::DELETE, &format!("/auth/v1/admin/users/{id}")),
                "could not delete QA account",
            )
            .await
            .is_err();
        }
        if failed {
            Err("QA fixture cleanup failed")
        } else {
            Ok(())
        }
    }

    pub(super) fn service(&self, method: Method, path: &str) -> RequestBuilder {
        self.client
            .request(method, self.url(path))
            .header("apikey", &self.service_key)
            .bearer_auth(&self.service_key)
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base, path.trim_start_matches('/'))
    }
}
