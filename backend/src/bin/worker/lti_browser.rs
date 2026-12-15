//! Browser requests use the caller's live portal session. The platform key
//! signs only the result of a successful, one-use consume operation.
use super::{
    lti_claims,
    lti_http::{json, uuid},
    lti_sign::Signing,
    site,
};
use axum::{body::Body, response::Response};
use http_body_util::{BodyExt, Limited};
use hyper::{
    Request, StatusCode,
    body::Incoming,
    header::{self, HeaderValue},
};
use luminovia_backend::invoice_repository::launch_worker;
use reqwest::{Client, Url};
use serde_json::{Value, json};
use std::sync::Arc;

pub(super) struct Browser {
    pub(super) signing: Arc<Signing>,
    pub(super) origin: String,
    client: Client,
    root: Url,
}

type Failure = (u16, &'static str);
type Result<T> = std::result::Result<T, Failure>;
const UNAVAILABLE: Failure = (503, "temporarily_unavailable");
const SESSION: Failure = (401, "lti_session");
const BAD: Failure = (400, "lti_request");
const PREPARE: Failure = (403, "lti_prepare");
const GRANT: Failure = (403, "lti_registration_grant");
const LAUNCH: Failure = (403, "lti_launch");

impl Browser {
    pub(super) fn load(base: &Url) -> std::result::Result<Self, &'static str> {
        let origin = base.origin().ascii_serialization();
        let (root, client) = site::connect(&origin)?;
        let signing = Arc::new(Signing::load()?);
        if !super::lti_registration::valid_base(base.as_str(), signing.issuer(), &origin) {
            return Err("invalid LTI issuer");
        }
        Ok(Self {
            signing,
            origin,
            client,
            root,
        })
    }

    pub(super) async fn handle(&self, base: &str, request: Request<Incoming>) -> Response {
        let allowed = request
            .headers()
            .get(header::ORIGIN)
            .is_some_and(|o| o.as_bytes() == self.origin.as_bytes());
        let keys =
            request.uri().path().ends_with("/jwks") && request.method() == hyper::Method::GET;
        let mut response = if keys {
            json(200, self.signing.jwks())
        } else if !allowed {
            json(403, json!({"error":"lti_origin"}))
        } else if request.method() == hyper::Method::OPTIONS {
            let mut r = Response::new(Body::empty());
            *r.status_mut() = StatusCode::NO_CONTENT;
            r.headers_mut().insert(
                header::ACCESS_CONTROL_ALLOW_METHODS,
                HeaderValue::from_static("POST, OPTIONS"),
            );
            r.headers_mut().insert(
                header::ACCESS_CONTROL_ALLOW_HEADERS,
                HeaderValue::from_static("authorization, apikey, content-type, x-client-info"),
            );
            r
        } else if request.method() != hyper::Method::POST
            || request.uri().path() != "/functions/v1/learning-lti"
        {
            json(405, json!({"error":"lti_method"}))
        } else {
            match self.action(base, request).await {
                Ok(data) => json(200, data),
                Err((status, error)) => json(status, json!({"error":error})),
            }
        };
        response
            .headers_mut()
            .insert(header::VARY, HeaderValue::from_static("Origin"));
        if allowed && let Ok(origin) = HeaderValue::from_str(&self.origin) {
            response
                .headers_mut()
                .insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
        }
        response
    }

    async fn call(
        &self,
        bearer: &str,
        operation: &'static str,
        args: Value,
        denied: Failure,
    ) -> Result<Value> {
        let mut url = self.root.clone();
        url.set_path(&format!("/backend/rest/v1/rpc/{operation}"));
        let data = site::post_user(&self.client, &url, bearer, &args)
            .await
            .map_err(|code| if code == 503 { UNAVAILABLE } else { denied })?;
        if data.is_null() {
            return Err(denied);
        }
        Ok(data)
    }

    async fn action(&self, base: &str, request: Request<Incoming>) -> Result<Value> {
        let (parts, body) = request.into_parts();
        if !parts
            .headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/json"))
        {
            return Err((400, "lti_body"));
        }
        let bearer = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .filter(|s| {
                !s.is_empty()
                    && s.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
            })
            .ok_or(SESSION)?;
        let bytes = Limited::new(body, 8192)
            .collect()
            .await
            .map_err(|_| (413, "lti_request"))?
            .to_bytes();
        let input: Value = serde_json::from_slice(&bytes).map_err(|_| BAD)?;
        if !input.is_object() {
            return Err((400, "lti_body"));
        }
        let actor = self
            .call(
                bearer,
                "portal_access",
                json!({"p_include_actor":true}),
                SESSION,
            )
            .await?;
        if !actor.as_str().is_some_and(uuid) {
            return Err(SESSION);
        }
        let action = input["action"].as_str();
        if action == Some("register") {
            return self.register(base, bearer, &input).await;
        }
        if !input["proof"].as_str().is_some_and(uuid) {
            return Err((400, "lti_body"));
        }
        match action {
            Some("prepare") if input["registration"].as_str().is_some_and(uuid) => {
                self.prepare(bearer, &input).await
            }
            Some("authorize") => self.authorize(base, bearer, &input).await,
            _ => Err((400, "lti_action")),
        }
    }

    async fn register(&self, base: &str, bearer: &str, input: &Value) -> Result<Value> {
        let grant = project("grant", input).ok_or(GRANT)?;
        let mut initiation = https(&grant["initiation"])?;
        let result=self.call(bearer,"lti_begin_dynamic_registration",json!({
            "p_run_id":grant["course"],"p_initiation_uri":grant["initiation"],"p_jwks_uri":grant["jwks"],
            "p_tool_key":grant["key"],"p_roster":grant["roster"],"p_grades":grant["grades"]
        }),GRANT).await?;
        let token = result
            .as_str()
            .filter(|v| {
                v.len() == 64
                    && v.bytes()
                        .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
            })
            .ok_or(GRANT)?;
        replace(
            &mut initiation,
            &[
                (
                    "openid_configuration",
                    &format!("{base}/registration/configuration"),
                ),
                ("registration_token", token),
            ],
        );
        Ok(json!({"redirect":initiation.as_str()}))
    }

    async fn prepare(&self, bearer: &str, input: &Value) -> Result<Value> {
        let select = input["mode"] == "select";
        if input.get("mode").is_some() && !select {
            return Err((400, "lti_prepare"));
        }
        if select && input.get("resource").is_some() {
            return Err(PREPARE);
        }
        if input
            .get("resource")
            .is_some_and(|v| !v.as_str().is_some_and(uuid))
        {
            return Err((400, "lti_prepare"));
        }
        let mut args =
            json!({"p_registration_id":input["registration"],"p_browser_proof":input["proof"]});
        let operation = if select || input.get("resource").is_some() {
            args["p_resource_link_id"] = input["resource"].clone();
            args["p_portal_origin"] = json!(select.then_some(&self.origin));
            "prepare_lti_placement"
        } else {
            "prepare_lti_launch"
        };
        let data = self.call(bearer, operation, args, PREPARE).await?;
        let mut login = https(&data["login_uri"])?;
        https(&data["target_uri"])?;
        let field = |k: &str| data[k].as_str().ok_or(PREPARE);
        replace(
            &mut login,
            &[
                ("iss", self.signing.issuer()),
                ("client_id", field("client_id")?),
                ("lti_deployment_id", field("id")?),
                ("login_hint", field("login_hint")?),
                ("lti_message_hint", field("message_hint")?),
                ("target_link_uri", field("target_uri")?),
            ],
        );
        Ok(json!({"redirect":login.as_str(),"login_hint":data["login_hint"]}))
    }

    async fn authorize(&self, base: &str, bearer: &str, input: &Value) -> Result<Value> {
        let p = project("authorization", input).ok_or((400, "lti_authorization"))?;
        let launch=self.call(bearer,"consume_lti_launch",json!({
            "p_login_hint":p["login_hint"],"p_message_hint":p["lti_message_hint"],"p_browser_proof":input["proof"],
            "p_client_id":p["client_id"],"p_redirect_uri":p["redirect_uri"],"p_nonce":p["nonce"],"p_state":p["state"],
            "p_message_claims":true,"p_service_claims":true
        }),LAUNCH).await?;
        let claims = &launch["message_claims"];
        if launch["client_id"] != p["client_id"]
            || launch["redirect_uri"] != p["redirect_uri"]
            || claims["deployment_id"] != launch["id"]
            || claims["target_link_uri"] != launch["target_uri"]
            || claims["version"] != "1.3.0"
            || !claims["roles"].as_array().is_some_and(|r| !r.is_empty())
            || claims["context"]["id"] != launch["context_id"]
            || !launch["service_claims"]["roster"].is_boolean()
        {
            return Err(LAUNCH);
        }
        https(&launch["target_uri"])?;
        let extra = lti_claims::project(base, &launch).map_err(|_| LAUNCH)?;
        let nonce = p["nonce"].as_str().ok_or(BAD)?.to_owned();
        let key = self.signing.clone();
        let token = tokio::task::spawn_blocking(move || key.sign(&launch, &nonce, &extra))
            .await
            .map_err(|_| UNAVAILABLE)?
            .map_err(|_| UNAVAILABLE)?;
        Ok(json!({"redirect":p["redirect_uri"],"state":p["state"],"id_token":token}))
    }
}

fn project(kind: &str, input: &Value) -> Option<Value> {
    let bytes = serde_json::to_vec(&json!({"kind":kind,"input":input})).ok()?;
    launch_worker::project_protocol(&bytes)
        .get("value")
        .cloned()
}

fn https(value: &Value) -> Result<Url> {
    let raw = value.as_str().ok_or(BAD)?;
    let url = Url::parse(raw).map_err(|_| BAD)?;
    if !raw.starts_with("https://")
        || raw.encode_utf16().count() > 1500
        || raw.contains('\\')
        || raw.chars().any(char::is_whitespace)
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(BAD);
    }
    Ok(url)
}

fn replace(url: &mut Url, fields: &[(&str, &str)]) {
    let keep = url
        .query_pairs()
        .filter(|(k, _)| !fields.iter().any(|(name, _)| k == *name))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect::<Vec<_>>();
    url.query_pairs_mut()
        .clear()
        .extend_pairs(keep)
        .extend_pairs(fields.iter().copied());
}
