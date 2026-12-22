//! Shared, fixed-origin account verification for finance and private workers.
use reqwest::{Client, Url, header::HeaderValue, redirect::Policy};
use std::{net::IpAddr, time::Duration};

pub(crate) fn endpoint(base: &str) -> Option<Url> {
    let (scheme, suffix) = base.split_once("://")?;
    // Check the raw URL before parsing can normalize path segments.
    let raw = suffix.strip_suffix('/').unwrap_or(suffix);
    let authority = raw.strip_suffix("/backend").unwrap_or(raw);
    if authority.is_empty()
        || authority.contains(['@', '/', '?', '#', '\\'])
        || authority
            .bytes()
            .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
    {
        return None;
    }
    let mut url = Url::parse(base).ok()?;
    match scheme {
        "https" => {}
        "http" => {
            let host = authority.parse::<axum::http::uri::Authority>().ok()?;
            let ip = host
                .host()
                .trim_matches(['[', ']'])
                .parse::<IpAddr>()
                .ok()?;
            if !ip.is_loopback()
                || url
                    .host_str()?
                    .trim_matches(['[', ']'])
                    .parse::<IpAddr>()
                    .ok()?
                    != ip
            {
                return None;
            }
        }
        _ => return None,
    }
    url.set_path(if raw == authority { "/" } else { "/backend/" });
    Some(url)
}

pub(crate) fn publishable_key(key: &str) -> Option<HeaderValue> {
    let suffix = key.strip_prefix("sb_publishable_")?;
    if suffix.is_empty()
        || !suffix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
    {
        return None;
    }
    let mut key = HeaderValue::from_str(key).ok()?;
    key.set_sensitive(true);
    Some(key)
}

pub(crate) fn client() -> Option<Client> {
    Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(4))
        .pool_max_idle_per_host(16)
        .pool_idle_timeout(Duration::from_secs(90))
        .tcp_keepalive(Duration::from_secs(30))
        .tcp_nodelay(true)
        .build()
        .ok()
}

// Absolute joins would silently discard the fixed reverse proxy prefix.
pub(crate) fn resource(base: &Url, path: &'static str) -> Url {
    let mut url = base.clone();
    url.set_path(&format!("{}{path}", base.path().trim_end_matches('/')));
    url
}

#[cfg(feature = "finance-db")]
pub(crate) mod session {
    use super::*;
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use luminovia_backend::{
        identifiers::UserId,
        invoice_repository::{Assurance, InvoiceSession},
    };
    use reqwest::{StatusCode, header::AUTHORIZATION};
    use std::time::{SystemTime, UNIX_EPOCH};

    const MAX_IDENTITY_BYTES: usize = 8 * 1024 * 1024;

    #[derive(serde::Deserialize)]
    struct Identity {
        id: String,
        role: String,
        aud: String,
        is_anonymous: bool,
        email: Option<String>,
        email_confirmed_at: Option<String>,
    }

    #[derive(serde::Deserialize)]
    struct Claims {
        sub: String,
        role: String,
        aud: String,
        aal: Assurance,
        session_id: String,
        iss: String,
        exp: u64,
    }

    fn claims(header: &HeaderValue, issuer: &str) -> Option<Claims> {
        let (scheme, token) = header.to_str().ok()?.split_once(' ')?;
        if !scheme.eq_ignore_ascii_case("bearer") {
            return None;
        }
        let mut parts = token.split('.');
        let head = parts.next()?;
        let payload = parts.next()?;
        let sig = parts.next()?;
        if parts.next().is_some() || head.is_empty() || sig.is_empty() {
            return None;
        }
        let claims: Claims = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).ok()?).ok()?;
        if claims.iss != issuer
            || claims.role != "authenticated"
            || claims.aud != "authenticated"
            || claims.exp <= SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs()
        {
            return None;
        }
        Some(claims)
    }

    // Only the response to the exact caller token is allowed to supply the
    // account. Local JWT decoding has no authority without this comparison.
    fn verified_session_with_email(
        claims: Claims,
        body: &[u8],
    ) -> Option<(InvoiceSession, Option<String>)> {
        let user: Identity = serde_json::from_slice(body).ok()?;
        if user.is_anonymous || user.role != claims.role || user.aud != claims.aud {
            return None;
        }
        let actor = user.id.parse::<UserId>().ok()?;
        if claims.sub.parse::<UserId>().ok()? != actor {
            return None;
        }
        let email = user
            .email_confirmed_at
            .filter(|at| !at.is_empty())
            .and(user.email);
        Some((
            InvoiceSession {
                actor,
                session_id: claims.session_id,
                assurance: claims.aal,
            },
            email,
        ))
    }

    #[cfg(test)]
    fn verified_session(claims: Claims, body: &[u8]) -> Option<InvoiceSession> {
        verified_session_with_email(claims, body).map(|(session, _)| session)
    }

    pub(crate) async fn authenticate(
        client: &Client,
        base: &Url,
        key: &HeaderValue,
        authorization: HeaderValue,
    ) -> Result<InvoiceSession, StatusCode> {
        authenticate_with_email(client, base, key, authorization)
            .await
            .map(|(session, _)| session)
    }

    pub(crate) async fn authenticate_with_email(
        client: &Client,
        base: &Url,
        key: &HeaderValue,
        mut authorization: HeaderValue,
    ) -> Result<(InvoiceSession, Option<String>), StatusCode> {
        let issuer = resource(base, "/auth/v1");
        let claims = claims(&authorization, issuer.as_str()).ok_or(StatusCode::UNAUTHORIZED)?;
        authorization.set_sensitive(true);
        let mut response = client
            .get(resource(base, "/auth/v1/user"))
            .header("apikey", key.clone())
            .header(AUTHORIZATION, authorization)
            .send()
            .await
            .map_err(|_| StatusCode::BAD_GATEWAY)?;
        match response.status() {
            StatusCode::OK => {}
            status @ (StatusCode::UNAUTHORIZED
            | StatusCode::FORBIDDEN
            | StatusCode::TOO_MANY_REQUESTS) => return Err(status),
            _ => return Err(StatusCode::BAD_GATEWAY),
        }
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| StatusCode::BAD_GATEWAY)?
        {
            if chunk.len() > MAX_IDENTITY_BYTES - body.len() {
                return Err(StatusCode::BAD_GATEWAY);
            }
            body.extend_from_slice(&chunk);
        }
        verified_session_with_email(claims, &body).ok_or(StatusCode::UNAUTHORIZED)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use serde_json::{Value, json};

        const ID: &str = "00000000-0000-4000-8000-000000000001";
        const ISSUER: &str = "https://cms.example.invalid/backend/auth/v1";
        fn session(change: Value, user_change: Value) -> Option<InvoiceSession> {
            let mut payload = json!({"sub":ID,"iss":ISSUER,"aud":"authenticated","role":"authenticated","session_id":ID,"exp":4102444800u64,"aal":"aal2"});
            let mut user =
                json!({"id":ID,"aud":"authenticated","role":"authenticated","is_anonymous":false});
            payload.as_object_mut()?.extend(change.as_object()?.clone());
            user.as_object_mut()?
                .extend(user_change.as_object()?.clone());
            let payload = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&payload).ok()?);
            let token =
                HeaderValue::from_str(&format!("Bearer fixture.{payload}.signature")).ok()?;
            verified_session(claims(&token, ISSUER)?, &serde_json::to_vec(&user).ok()?)
        }

        #[test]
        fn binds_verified_account_to_session_and_assurance() {
            for aal in ["aal1", "aal2"] {
                let result = session(json!({"aal":aal}), json!({})).unwrap();
                assert_eq!(result.actor.to_string(), ID);
                assert_eq!(result.session_id, ID);
                assert_eq!(json!(result.assurance), aal);
            }
            for change in [
                json!({"sub":"00000000-0000-4000-8000-000000000002"}),
                json!({"iss":"https://other.invalid"}),
                json!({"aud":"another"}),
                json!({"role":"service_role"}),
                json!({"aal":"other"}),
                json!({"exp":1}),
                json!({"session_id":null}),
            ] {
                assert!(session(change, json!({})).is_none());
            }
            for change in [
                json!({"is_anonymous":true}),
                json!({"role":"anon"}),
                json!({"aud":"another"}),
            ] {
                assert!(session(json!({}), change).is_none());
            }
        }
    }
}

#[cfg(feature = "finance-db")]
pub(crate) use session::authenticate;
