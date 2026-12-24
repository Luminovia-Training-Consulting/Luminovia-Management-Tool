//! Trusted LTI worker only. The caller verifies signed tool assertions and
//! deep-link JWTs against the exact registration and version first. Never pass
//! browser RPC traffic here. Set local role service_role in a fresh transaction,
//! pass the worker's configured installation and commit only on success.
use super::{
    ReadError, arguments,
    canonical::canonical,
    lti::{origin, setup::https},
    period::{stamp, utc},
};
use luminovia_domain::identifiers::parse_uuid_bytes;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Postgres, Row, Transaction, postgres::PgRow};
mod ags;
mod assertion {
    //! Verify signed tool assertions against the active deployment key. Only the
    //! untrusted issuer and deployment are used for the scoped key lookup.
    use super::*;
    use aws_lc_rs::signature::{
        ParsedPublicKey, RSA_PKCS1_2048_8192_SHA256, RsaPublicKeyComponents,
    };
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};

    const DEPLOYMENT: &str = "https://purl.imsglobal.org/spec/lti/claim/deployment_id";

    pub(super) struct Verifier {
        key: ParsedPublicKey,
        modulus_len: usize,
    }

    fn decode(part: &str) -> Result<Vec<u8>> {
        URL_SAFE_NO_PAD.decode(part).map_err(|_| BAD)
    }

    fn object(part: &str) -> Result<Value> {
        let v: Value = serde_json::from_slice(&decode(part)?).map_err(|_| BAD)?;
        if !v.is_object() {
            return Err(BAD);
        }
        Ok(v)
    }

    fn field(value: &Value, max: usize) -> Result<&str> {
        value
            .as_str()
            .filter(|s| {
                !s.is_empty()
                    && s.encode_utf16().count() <= max
                    && !s.bytes().any(|b| b < 32 || b == 127)
            })
            .ok_or(BAD)
    }

    fn seconds(value: &Value) -> Result<i64> {
        value
            .as_i64()
            .filter(|n| n.unsigned_abs() <= 9_007_199_254_740_991)
            .ok_or(BAD)
    }

    fn lifetime(claims: &Value) -> Result<i64> {
        let now = jiff::Timestamp::now().as_second();
        let issued = seconds(&claims["iat"])?;
        let expiry = seconds(&claims["exp"])?;
        if expiry <= now
            || !(now - 330..=now + 30).contains(&issued)
            || !(1..=300).contains(&(expiry - issued))
            || claims
                .get("nbf")
                .map(seconds)
                .transpose()?
                .is_some_and(|at| at > now)
        {
            return Err(DENIED);
        }
        Ok(expiry)
    }

    pub(super) fn public_key(key: &Value, kid: &str) -> Result<Verifier> {
        if key["kty"] != "RSA"
            || key["kid"] != kid
            || key.get("alg").is_some_and(|a| a != "RS256")
            || key.get("use").is_some_and(|u| u != "sig")
            || key.get("key_ops").is_some_and(|v| {
                !v.as_array()
                    .is_some_and(|ops| ops.iter().any(|op| op == "verify"))
            })
            || key.get("d").is_some()
        {
            return Err(DENIED);
        }
        let modulus = decode(field(&key["n"], 683)?)?;
        let exponent = decode(field(&key["e"], 8)?)?;
        let Some(&first_n) = modulus.first() else {
            return Err(DENIED);
        };
        let Some(&first_e) = exponent.first() else {
            return Err(DENIED);
        };
        if first_n == 0 || first_e == 0 {
            return Err(DENIED);
        }
        let n_bits = modulus
            .len()
            .checked_mul(8)
            .and_then(|bits| bits.checked_sub(first_n.leading_zeros() as usize))
            .ok_or(DENIED)?;
        if !(2048..=4096).contains(&n_bits) {
            return Err(DENIED);
        }
        let parsed = RsaPublicKeyComponents {
            n: modulus.as_slice(),
            e: exponent.as_slice(),
        }
        .to_parsed_public_key(&RSA_PKCS1_2048_8192_SHA256)
        .map_err(|_| DENIED)?;
        Ok(Verifier {
            key: parsed,
            modulus_len: modulus.len(),
        })
    }

    fn verify_signature(key: &Verifier, signed: &[u8], signature: &[u8]) -> Result<()> {
        if signature.len() != key.modulus_len {
            return Err(DENIED);
        }
        key.key.verify_sig(signed, signature).map_err(|_| DENIED)
    }

    pub(super) async fn verify(
        db: &mut PgConnection,
        installation: &str,
        credential: &str,
        audience: &str,
    ) -> Result<Value> {
        if credential.len() > 12_288 || audience.is_empty() {
            return Err(BAD);
        }
        let (signed, signature) = credential.rsplit_once('.').ok_or(BAD)?;
        let (header, payload) = signed.split_once('.').ok_or(BAD)?;
        let header = object(header)?;
        if header["alg"] != "RS256"
            || header.get("typ").is_some_and(|v| v != "JWT")
            || header
                .as_object()
                .ok_or(BAD)?
                .keys()
                .any(|k| !matches!(k.as_str(), "alg" | "kid" | "typ"))
        {
            return Err(DENIED);
        }
        let kid = field(&header["kid"], 80)?;
        let claims = object(payload)?;
        let iss = field(&claims["iss"], 255)?;
        let aud = &claims["aud"];
        if aud != audience
            && !aud
                .as_array()
                .is_some_and(|a| a.len() == 1 && a[0] == audience)
        {
            return Err(DENIED);
        }
        lifetime(&claims)?;
        let deployment = claims
            .get(DEPLOYMENT)
            .map(|d| d.as_str().ok_or(BAD))
            .transpose()?;
        let registration = lookup(db, installation, iss, deployment).await?;
        if registration.is_null() {
            return Err(DENIED);
        }
        let key = public_key(&registration["key"], kid)?;
        let signature = decode(signature)?;
        verify_signature(&key, signed.as_bytes(), &signature)?;
        let expiry = lifetime(&claims)?;
        let at = jiff::Timestamp::from_second(expiry).map_err(|_| BAD)?;
        Ok(json!({"claims":claims, "registration":registration, "expiresAt":at.to_string()}))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn rs256_accepts_independent_signature_only_for_bound_message_and_key() {
            // Fixed external PKCS#1 v1.5 / SHA-256 vector. No private material.
            let mut jwk = json!({"kid":"tool","kty":"RSA","e":"AQAB","n":"jxfNNGkzZg5qVm947R0uevUX1V1JE-mfZ8-DsGkffB51EOtKghpwWn1j3P6qCSeagiFCxzO5L7bKjniYGB9qKuLSslOeKzL-qf3CNVnQoLBqMTkIMh6oG7C1dGo0mWxT1CgbeNUYX6rzvFCX6Yyut_C-_bGFG60CKLQSCuheY9T7LsMNoKCzoRFG-CFWt-KcA6ir0DoJi9bC-9-Smvi_GfyDvDM5TzSCvNiEbMUTNc2VMWepnXwCdYDexVDqNQ6xXJa8PWlMAgiy5DxjWmla82l_eqVwPN6binEuQ7OQAL2W5i-WjUs2bh_T-8j0hE495hNgOootjUKe0QueythMLw"});
            let sig = decode("PTXFGqQJPK6P_FpPo_HkyMHO06xHbwSaYZ4OEMw3B6MfoBjwD4M_7MduE05sjI7t_J98Nw0SvDY6fjXqW-JW5dZv98YlOAKS3PSkosBwbOZMUiBPrr4y6AGd-bXEbiDpbeQS-8BfZ280bvu70ZMwkX-cwqzk5hVXbD_4MNdwC2erCKXvmJ9PqP2NMvTG9A_M2aB2FoHc5s5DDoFqfSWKtHfVk6akD3-sMCS6azSQQPheSPHs--UX2CVqlDEvRrHqwyjuZ5ZI3Tnvf98zHtu8_mWGBrNdLarxzrGoAqrkOeUj5pX_c5ZAHwT7AhjfWvo04Xe0GI-A33h_VV4LZ8a5_g").unwrap();
            let key = public_key(&jwk, "tool").unwrap();
            assert!(verify_signature(&key, b"header.payload", &sig).is_ok());
            assert!(verify_signature(&key, b"header.changed", &sig).is_err());
            assert!(verify_signature(&key, b"header.payload", &sig[1..]).is_err());
            assert!(public_key(&jwk, "other").is_err());
            for n in [vec![], vec![0; 256], vec![255; 255], vec![255; 513]] {
                jwk["n"] = json!(URL_SAFE_NO_PAD.encode(n));
                assert!(public_key(&jwk, "tool").is_err());
            }
        }
    }
}
mod dao;
mod protocol {
    //! Pure projections for the authenticated launch socket. Invalid input is
    //! distinct from a valid empty selection, which cancels resource selection.
    use serde_json::{Value, json};
    mod authorization {
        use super::bounded;
        use serde_json::{Value, json};
        fn valid_hint(value: &str) -> bool {
            value.len() == 64
                && value
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        }

        /// Project the browser's OIDC authorization values onto the exact protocol
        /// fields consumed by the one-time launch worker.
        pub(super) fn project(input: &Value) -> Option<Value> {
            let body = input.as_object()?;
            if body.get("scope")?.as_str()? != "openid"
                || body.get("response_type")?.as_str()? != "id_token"
                || body.get("response_mode")?.as_str()? != "form_post"
                || body.get("prompt")?.as_str()? != "none"
            {
                return None;
            }

            let client_id = bounded(body.get("client_id")?, 255)?;
            let redirect_uri = bounded(body.get("redirect_uri")?, 1500)?;
            let login_hint = bounded(body.get("login_hint")?, 64)?;
            let lti_message_hint = bounded(body.get("lti_message_hint")?, 64)?;
            let nonce = bounded(body.get("nonce")?, 255)?;
            let state = bounded(body.get("state")?, 2048)?;
            if !valid_hint(login_hint)
                || !valid_hint(lti_message_hint)
                || !redirect_uri.starts_with("https://")
                || super::https(&input["redirect_uri"]).is_none()
            {
                return None;
            }

            Some(
                json!({"client_id":client_id,"redirect_uri":redirect_uri,"login_hint":login_hint,
        "lti_message_hint":lti_message_hint,"nonce":nonce,"state":state}),
            )
        }
    }
    mod grant {
        use serde_json::{Value, json};

        pub(super) fn project(input: &Value) -> Option<Value> {
            let course = input.get("course")?.as_str()?;
            luminovia_domain::identifiers::parse_uuid_bytes(course).ok()?;
            let initiation_value = input.get("initiation")?;
            let jwks_value = input.get("jwks")?;
            let initiation = super::https(initiation_value)?;
            let jwks = super::https(jwks_value)?;
            if initiation.origin() != jwks.origin() {
                return None;
            }
            let roster = input.get("roster")?.as_bool()?;
            let grades = input.get("grades")?.as_bool()?;
            let key = input.get("key")?;
            if key.get("alg").is_some_and(Value::is_null)
                || key.get("use").is_some_and(Value::is_null)
            {
                return None;
            }
            crate::invoice_repository::lti::setup::jwk(key).ok()?;
            super::super::assertion::public_key(key, key["kid"].as_str()?).ok()?;
            Some(json!({
                "course": course,
                "initiation": initiation_value.as_str()?,
                "jwks": jwks_value.as_str()?,
                "key": key,
                "roster": roster,
                "grades": grades,
            }))
        }
    }
    mod registration {
        use serde_json::{Value, json};

        const TOOL: &str = "https://purl.imsglobal.org/spec/lti-tool-configuration";
        const PLATFORM: &str = "https://purl.imsglobal.org/spec/lti-platform-configuration";

        /// Build the immutable public OIDC discovery document from canonical endpoints.
        pub(super) fn discovery(input: &Value) -> Option<Value> {
            let fields = input.as_object()?;
            if fields.len() != 2 || !fields.contains_key("issuer") || !fields.contains_key("base") {
                return None;
            }
            let issuer = input.get("issuer")?.as_str()?;
            let base = input.get("base")?.as_str()?;
            let identity = super::https(input.get("issuer")?)?;
            let service = super::https(input.get("base")?)?;
            if identity.query().is_some()
                || service.origin() != identity.origin()
                || !service
                    .path()
                    .starts_with(&format!("{}/", identity.path().trim_end_matches('/')))
            {
                return None;
            }
            let authorization = identity.join("/lti/authorize").ok()?.to_string();
            let scopes: Vec<&str> = std::iter::once("openid")
                .chain(std::iter::once(super::super::ROSTER))
                .chain(luminovia_domain::lti_ags::AGS_SCOPES.iter().copied())
                .collect();
            Some(json!({
                "issuer": issuer,
                "authorization_endpoint": authorization,
                "token_endpoint": format!("{base}/token"),
                "jwks_uri": format!("{base}/jwks"),
                "registration_endpoint": format!("{base}/registration"),
                "token_endpoint_auth_methods_supported": ["private_key_jwt"],
                "token_endpoint_auth_signing_alg_values_supported": ["RS256"],
                "scopes_supported": scopes,
                "response_types_supported": ["id_token"],
                "grant_types_supported": ["implicit", "client_credentials"],
                "id_token_signing_alg_values_supported": ["RS256"],
                "claims_supported": ["sub", "iss"],
                "subject_types_supported": ["pairwise"],
                (PLATFORM): {
                    "product_family_code": "luminovia-portal",
                    "version": "1.0",
                    "messages_supported": [
                        {"type": "LtiResourceLinkRequest"},
                        {"type": "LtiDeepLinkingRequest"}
                    ]
                }
            }))
        }

        fn js_whitespace(c: char) -> bool {
            matches!(c,
        '\u{0009}'..='\u{000d}' | '\u{0020}' | '\u{00a0}' | '\u{1680}' |
        '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' |
        '\u{205f}' | '\u{3000}' | '\u{feff}')
        }
        fn object(value: &Value) -> bool {
            value.as_object().is_some()
        }
        fn contains(array: &Value, wanted: &str) -> bool {
            array
                .as_array()
                .is_some_and(|items| items.iter().any(|v| v.as_str() == Some(wanted)))
        }
        fn host(url: &reqwest::Url) -> Option<String> {
            let mut value = url.host_str()?.to_owned();
            if let Some(port) = url.port() {
                value.push(':');
                value.push_str(&port.to_string());
            }
            Some(value)
        }

        /// Extracts only the reviewed tool configuration fields from registration metadata.
        pub(super) fn project(input: &Value) -> Option<Value> {
            if !object(input) {
                return None;
            }
            let extension = input.get(TOOL)?;
            if !object(extension)
                || super::bounded(input.get("client_name")?, 140).is_none()
                || input.get("application_type")?.as_str() != Some("web")
                || input.get("token_endpoint_auth_method")?.as_str() != Some("private_key_jwt")
                || !contains(input.get("response_types")?, "id_token")
                || !contains(input.get("grant_types")?, "implicit")
                || !contains(input.get("grant_types")?, "client_credentials")
            {
                return None;
            }
            let redirects = input.get("redirect_uris")?.as_array()?;
            if !(1..=10).contains(&redirects.len()) {
                return None;
            }
            let scopes_source = match input.get("scope") {
                None | Some(Value::Null) => "",
                Some(v) => super::bounded(v, 2048)?,
            };
            let login_value = input.get("initiate_login_uri")?;
            let jwks_value = input.get("jwks_uri")?;
            let target_value = extension.get("target_link_uri")?;
            super::https(login_value)?;
            super::https(&redirects[0])?;
            super::https(jwks_value)?;
            let target = super::https(target_value)?;
            if extension.get("domain")?.as_str() != host(&target).as_deref() {
                return None;
            }

            let mut picker_url = None;
            if let Some(messages) = extension.get("messages").filter(|v| !v.is_null()) {
                let messages = messages.as_array()?;
                if messages.len() > 15 || messages.iter().any(|v| !object(v)) {
                    return None;
                }
                if let Some(message) = messages.iter().find(|m| {
                    m.get("type").and_then(Value::as_str) == Some("LtiDeepLinkingRequest")
                }) {
                    let picker = message
                        .get("target_link_uri")
                        .filter(|v| !v.is_null())
                        .unwrap_or(target_value);
                    super::https(picker)?;
                    picker_url = Some(picker);
                }
            }
            let title = super::bounded(input.get("client_name")?, 140)?;
            let login_raw = login_value.as_str()?;
            let redirect_raw = redirects[0].as_str()?;
            let jwks_raw = jwks_value.as_str()?;
            let target_raw = target_value.as_str()?;
            let mut seen = std::collections::HashSet::new();
            let scopes: Vec<_> = scopes_source
                .split(js_whitespace)
                .filter(|s| !s.is_empty() && seen.insert(*s))
                .collect();
            let picker = picker_url.and_then(Value::as_str);
            Some(json!({
                "title":title,
                "login":login_raw,
                "redirect":redirect_raw,
                "target":target_raw,
                "jwks":jwks_raw,
                "picker":picker,
                "scopes":scopes,
            }))
        }
    }
    mod selection {
        use serde_json::{Map, Value, json};

        pub(super) fn project(input: &Value) -> Option<Value> {
            let items = input.as_array()?;
            if items.len() > 1 {
                return None;
            }
            let Some(item) = items.first() else {
                return Some(Value::Null);
            };
            if item.get("type")?.as_str()? != "ltiResourceLink"
                || super::bounded(item.get("title")?, 160).is_none()
                || super::bounded(item.get("url")?, 1500).is_none()
            {
                return None;
            }
            let raw_url = item.get("url")?.as_str()?;
            super::https(item.get("url")?)?;
            let empty = Map::new();
            let custom_map = match item.get("custom") {
                None => &empty,
                Some(v) => v.as_object()?,
            };
            if serde_json::to_string(custom_map)
                .ok()?
                .encode_utf16()
                .count()
                > 4096
                || custom_map.iter().any(|(key, value)| {
                    key.is_empty()
                        || key.len() > 80
                        || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                        || value
                            .as_str()
                            .is_none_or(|s| !s.is_empty() && super::bounded(value, 512).is_none())
                })
            {
                return None;
            }
            let mut result = json!({
                "title": item.get("title")?,
                "url": raw_url,
                "custom": custom_map,
            });
            if let Some(line_item) = item.get("lineItem") {
                let line = line_item.as_object()?;
                let maximum = line.get("scoreMaximum")?.as_f64()?;
                if !maximum.is_finite() || !(0.000001..=1_000_000_000_000.0).contains(&maximum) {
                    return None;
                }
                for key in ["label", "resourceId", "tag"] {
                    if let Some(value) = line.get(key) {
                        let text = super::bounded(value, if key == "label" { 300 } else { 500 })?;
                        if text.trim().is_empty() {
                            return None;
                        }
                    }
                }
                if line.get("gradesReleased").is_some_and(|v| !v.is_boolean()) {
                    return None;
                }
                let mut projected = Map::new();
                for key in [
                    "label",
                    "scoreMaximum",
                    "resourceId",
                    "tag",
                    "gradesReleased",
                ] {
                    if let Some(value) = line.get(key) {
                        projected.insert(key.to_owned(), value.clone());
                    }
                }
                result["lineItem"] = Value::Object(projected);
            }
            Some(result)
        }

        /// The gateway verifies the tool signature first and supplies the registered
        /// deployment independently. Only the binding and selected resource cross IPC.
        pub(super) fn response(input: &Value) -> Option<Value> {
            let registration = input["registration"].as_str().filter(|s| !s.is_empty());
            let data = input["data"].as_str().filter(|s| {
                s.len() == 64
                    && s.bytes()
                        .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
            });
            if input["message"] != "LtiDeepLinkingResponse"
                || input["version"] != "1.3.0"
                || registration.is_none()
                || registration != input["deployment"].as_str()
                || data.is_none()
            {
                return Some(json!({"authorized": false}));
            }
            let item = project(&input["items"])?;
            Some(json!({"authorized": true, "data": data?, "item": item}))
        }

        #[cfg(test)]
        mod tests {
            use super::*;
            fn valid_item() -> Value {
                json!({"type":"ltiResourceLink","title":"Practice","url":"https://tool.example.invalid/item","custom":{"unit":"2"}})
            }
            #[test]
            fn deep_link_selection_projects_only_one_safe_resource_link() {
                let item = valid_item();
                assert_eq!(
                    project(&json!([item.clone()])),
                    Some(
                        json!({"title":"Practice","url":"https://tool.example.invalid/item","custom":{"unit":"2"}})
                    )
                );
                assert_eq!(project(&json!([])), Some(Value::Null));
                assert_eq!(project(&json!([item.clone(), item])), None);
                assert_eq!(project(&json!([{"type":"html","html":"x"}])), None);
                assert_eq!(
                    project(
                        &json!([{"type":"ltiResourceLink","title":"x","url":"http://tool.example.invalid"}])
                    ),
                    None
                );
            }
            #[test]
            fn deep_link_ags_metadata_requires_valid_maximum_and_fields() {
                let mut item = valid_item();
                item["lineItem"] = json!({"label":"Assignment","scoreMaximum":12.5,"resourceId":"worksheet","tag":"practice","gradesReleased":true});
                assert_eq!(
                    project(&json!([item.clone()])).unwrap()["lineItem"],
                    item["lineItem"]
                );
                for line in [
                    json!({"label":"x","scoreMaximum":0}),
                    json!({"label":" ","scoreMaximum":1}),
                    json!({"scoreMaximum":1,"gradesReleased":"yes"}),
                ] {
                    let mut bad = valid_item();
                    bad["lineItem"] = line;
                    assert_eq!(project(&json!([bad])), None);
                }
            }
            #[test]
            fn return_claims_bind_registration_deployment_and_nonce() {
                let base = json!({"registration":"deployment-1","deployment":"deployment-1","message":"LtiDeepLinkingResponse","version":"1.3.0","data":"a".repeat(64),"items":[]});
                assert_eq!(
                    response(&base),
                    Some(json!({"authorized":true,"data":"a".repeat(64),"item":null}))
                );
                for (key, value) in [
                    ("deployment", json!("other")),
                    ("version", json!("1.2.0")),
                    ("message", json!("launch")),
                    ("data", json!("A".repeat(64))),
                ] {
                    let mut bad = base.clone();
                    bad[key] = value;
                    assert_eq!(response(&bad), Some(json!({"authorized":false})));
                }
            }
        }
    }
    fn bounded(value: &Value, max: usize) -> Option<&str> {
        let text = value.as_str()?;
        (!text.is_empty()
            && text.encode_utf16().count() <= max
            && !text.bytes().any(|b| b < 32 || b == 127))
        .then_some(text)
    }
    fn https(value: &Value) -> Option<reqwest::Url> {
        let text = bounded(value, 1500)?;
        if text
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '\\' | '\u{feff}'))
        {
            return None;
        }
        let url = reqwest::Url::parse(text).ok()?;
        (url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none_or(str::is_empty))
        .then_some(url)
    }
    /// Accept only public form metadata. The signed client assertion is verified
    /// by the gateway and never belongs in this projection.
    fn service_grant(input: &Value) -> Option<Value> {
        if input.as_object()?.len() != 4 {
            return None;
        }
        if input["grant"] != "client_credentials" {
            return Some(json!({"error": "unsupported_grant_type"}));
        }
        if input["assertion_type"] != "urn:ietf:params:oauth:client-assertion-type:jwt-bearer" {
            return Some(json!({"error": "invalid_request"}));
        }
        let grades = input["grades"].as_bool()?;
        let raw = input["scope"].as_str()?;
        let requested =
            raw.trim_matches(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'));
        let mut scopes = Vec::new();
        for scope in requested.split(' ').filter(|s| !s.is_empty()) {
            if !super::allowed(scope, true, grades) {
                return Some(json!({"error": "invalid_scope"}));
            }
            if !scopes.contains(&scope) {
                scopes.push(scope);
            }
        }
        if scopes.is_empty() {
            return Some(json!({"error": "invalid_scope"}));
        }
        Some(json!({"scopes": scopes}))
    }

    pub fn project_protocol(body: &[u8]) -> Value {
        let Ok(payload) = serde_json::from_slice::<Value>(body) else {
            return Value::Null;
        };
        let Some(input) = payload.get("input") else {
            return Value::Null;
        };
        project_protocol_value(payload["kind"].as_str().unwrap_or_default(), input)
            .map_or(Value::Null, |value| json!({"value":value}))
    }

    /// Direct typed projection for the native HTTP adapter; the byte wrapper above
    /// remains the compatibility boundary for existing worker IPC callers.
    pub fn project_protocol_value(kind: &str, input: &Value) -> Option<Value> {
        match kind {
            "service_grant" => service_grant(input),
            "deep_link_response" => selection::response(input),
            "selection" => selection::project(input),
            "registration" => registration::project(input),
            "discovery" => registration::discovery(input),
            "authorization" => authorization::project(input),
            "grant" => grant::project(input),
            _ => None,
        }
    }
}
pub use protocol::{project_protocol, project_protocol_value};
mod roster;
mod roster_input {
    use luminovia_domain::identifiers::parse_uuid_bytes;
    use serde::Deserialize;
    use serde_json::{Value, json};

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Query {
        query: Vec<(String, String)>,
    }

    /// Typed result shared by the private IPC command and the native HTTP adapter.
    /// Keeping query cardinality checks here avoids parsing a worker-produced JSON
    /// object back into a second representation on the HTTP path.
    pub struct RosterInput<'a> {
        pub role_name: Option<&'a str>,
        pub role: Option<&'a str>,
        pub after: Option<&'a str>,
        pub limit: u16,
        pub rlid: Option<&'a str>,
    }

    pub fn parse_roster_query(query: &[(String, String)]) -> Option<RosterInput<'_>> {
        let (mut role_name, mut after, mut rlid, mut limit) = (None, None, None, None);
        for (name, value) in query {
            let field = match name.as_str() {
                "role" => &mut role_name,
                "after" => &mut after,
                "rlid" => &mut rlid,
                "limit" => &mut limit,
                _ => continue,
            };
            if field.replace(value.as_str()).is_some() {
                return None;
            }
        }
        let role = role_name.map(|name| {
            name.strip_prefix("http://purl.imsglobal.org/vocab/lis/v2/membership#")
                .unwrap_or(name)
        });
        if role.is_some_and(|role| !matches!(role, "Instructor" | "Learner"))
            || after.is_some_and(|s| parse_uuid_bytes(s).is_err())
            || rlid.is_some_and(|s| parse_uuid_bytes(s).is_err())
        {
            return None;
        }
        let raw = limit.unwrap_or("100");
        let limit = match raw.parse::<u16>() {
            Ok(n) if (1..=200).contains(&n) && raw == n.to_string() => n,
            _ => return None,
        };
        Some(RosterInput {
            role_name,
            role,
            after,
            limit,
            rlid,
        })
    }

    /// Preserve duplicate query parameters until their cardinality has been checked.
    pub fn roster_input(body: &[u8]) -> Value {
        let Ok(input) = serde_json::from_slice::<Query>(body) else {
            return Value::Null;
        };
        let Some(parsed) = parse_roster_query(&input.query) else {
            return Value::Null;
        };
        json!({"roleName":parsed.role_name,"role":parsed.role,"after":parsed.after,
        "limit":parsed.limit,"rlid":parsed.rlid})
    }
}
pub use roster_input::{parse_roster_query, roster_input};
mod staging;
pub use ags::{AgsRequest, execute_ags, lti_ags_service};
pub use roster::{
    ResourceMemberships, lti_course_memberships, lti_resource_memberships,
    lti_resource_memberships_typed,
};
pub use staging::{
    Receive, Register, lti_complete_dynamic_registration, receive, receive_lti_deep_link, register,
};

#[derive(Debug)]
pub enum WorkerError {
    Missing,
    Request(ReadError),
}
impl WorkerError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Missing => "PT404",
            Self::Request(ReadError::BadRequest) => "22023",
            Self::Request(ReadError::Denied) => "42501",
            Self::Request(ReadError::Conflict) => "40001",
            _ => "XX000",
        }
    }
}
impl From<sqlx::Error> for WorkerError {
    fn from(e: sqlx::Error) -> Self {
        Self::Request(e.into())
    }
}
impl From<ReadError> for WorkerError {
    fn from(e: ReadError) -> Self {
        Self::Request(e)
    }
}
type Result<T> = std::result::Result<T, WorkerError>;
const BAD: WorkerError = WorkerError::Request(ReadError::BadRequest);
const DENIED: WorkerError = WorkerError::Request(ReadError::Denied);
const INVALID: WorkerError = WorkerError::Request(ReadError::Invalid);
const ROSTER: &str = "https://purl.imsglobal.org/spec/lti-nrps/scope/contextmembership.readonly";
const AGS: &str = "https://purl.imsglobal.org/spec/lti-ags/scope/";
fn allowed(scope: &str, roster: bool, grades: bool) -> bool {
    (roster && scope == ROSTER)
        || (grades && luminovia_domain::lti_ags::AGS_SCOPES.contains(&scope))
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn text<'a>(r: &'a PgRow, k: &str) -> Result<&'a str> {
    Ok(r.try_get(k)?)
}
fn parse(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| INVALID)
}
fn proof(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
}
fn hash(s: &str) -> String {
    luminovia_domain::hex::encode_lower(&Sha256::digest(s.as_bytes()))
}
fn valid_title(s: &str, n: usize) -> bool {
    (1..=n).contains(&s.trim_matches(' ').chars().count()) && !s.chars().any(char::is_control)
}
fn date(s: &str) -> Result<jiff::Timestamp> {
    s.parse().map_err(|_| BAD)
}
async fn scope(
    db: &mut PgConnection,
    installation: &str,
    operation: &str,
    deployment: Option<&str>,
    token: Option<&str>,
    client: Option<&str>,
) -> Result<jiff::Timestamp> {
    if token.is_some_and(|s| !proof(s)) {
        return Err(DENIED);
    }
    local_context!(&mut *db,
        "lti_installation" => id(installation)?,
        "lti_operation" => operation,
        "lti_deployment" => deployment.map(id).transpose()?.unwrap_or_default(),
        "lti_proof" => token.map(hash).unwrap_or_default(),
        "lti_client" => client.unwrap_or_default(),
        "lti_item" => "",
        "lti_subject" => "",
        "TimeZone" => @fixed: "UTC",
    )
    .await?;
    crate::invoice_repository::row_dao::lw_identity()
        .optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(jiff::Timestamp::now())
}
async fn tool(db: &mut PgConnection) -> Result<PgRow> {
    crate::invoice_repository::projection_dao::lw_tool()
        .row_optional(db)
        .await?
        .ok_or(DENIED)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[serde(untagged)]
pub enum Registration {
    Verify {
        p_assertion: String,
        p_audience: String,
    },
    Lookup {
        p_client_id: String,
        p_deployment: Option<String>,
    },
}
pub async fn lti_service_registration(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    body: &[u8],
) -> Result<Value> {
    registration(tx, installation, arguments(body).ok_or(BAD)?).await
}
pub async fn registration(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    request: Registration,
) -> Result<Value> {
    match request {
        Registration::Verify {
            p_assertion,
            p_audience,
        } => assertion::verify(tx, installation, &p_assertion, &p_audience).await,
        Registration::Lookup {
            p_client_id,
            p_deployment,
        } => lookup(tx, installation, &p_client_id, p_deployment.as_deref()).await,
    }
}

async fn lookup(
    db: &mut PgConnection,
    installation: &str,
    client: &str,
    deployment: Option<&str>,
) -> Result<Value> {
    scope(db, installation, "lookup", deployment, None, Some(client)).await?;
    let rows = crate::invoice_repository::projection_dao::lw_tool_by_id()
        .row_all(db)
        .await?;
    let [r] = rows.as_slice() else {
        return Ok(Value::Null);
    };
    Ok(
        json!({"id":text(r,"id")?,"version":r.try_get::<i32,_>("version")?,"key":parse(text(r,"tool_public_key")?)?}),
    )
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Issue {
    pub p_deployment: String,
    pub p_version: i32,
    pub p_assertion_id: String,
    pub p_assertion_expiry: String,
    pub p_scopes: Vec<String>,
    #[serde(default)]
    pub p_token_response: bool,
}
pub async fn lti_issue_service_token(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    body: &[u8],
) -> Result<Value> {
    issue(tx, installation, arguments(body).ok_or(BAD)?).await
}
pub async fn issue(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    s: Issue,
) -> Result<Value> {
    let db = &mut **tx;
    let now = scope(db, installation, "issue", Some(&s.p_deployment), None, None).await?;
    let expiry = date(&s.p_assertion_expiry)?;
    if !(1..=255).contains(&s.p_assertion_id.chars().count())
        || expiry <= now
        || expiry.as_microsecond() - now.as_microsecond() > 360_000_000
        || !(1..=5).contains(&s.p_scopes.len())
        || s.p_scopes.iter().any(|a| !allowed(a, true, true))
    {
        return Err(BAD);
    }
    let t = crate::invoice_repository::projection_dao::lw_tool_by_id_locked()
        .row_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let roster = t.try_get("nrps_enabled")?;
    let grades = t.try_get("ags_enabled")?;
    let granted: Option<Vec<String>> = t.try_get("registration_scopes")?;
    if t.try_get::<i32, _>("version")? != s.p_version
        || s.p_scopes.iter().any(|a| {
            !allowed(a, roster, grades) || granted.as_ref().is_some_and(|g| !g.contains(a))
        })
    {
        return Err(DENIED);
    }
    let registration = text(&t, "id")?;
    crate::invoice_repository::mutation_dao::delete_lw_assertions(&mut *db, utc(now)).await?;
    dao::prune(db, utc(now), s.p_version).await?;
    if !dao::reserve(db, registration, s.p_assertion_id, utc(expiry)).await? {
        return Err(DENIED);
    }
    let mut entropy = [0u8; 32];
    getrandom::fill(&mut entropy).map_err(|_| INVALID)?;
    let token = luminovia_domain::hex::encode_lower(&Sha256::digest(entropy));
    const TOKEN_SECONDS: i64 = 300;
    let end = now
        .checked_add(jiff::SignedDuration::from_secs(TOKEN_SECONDS))
        .map_err(|_| INVALID)?;
    crate::invoice_repository::insert_dao::lw_tokens(
        db,
        Sha256::digest(token.as_bytes()).to_vec(),
        registration,
        s.p_version,
        &s.p_scopes,
        utc(end),
    )
    .await?;
    if s.p_token_response {
        let elapsed = jiff::Timestamp::now().as_microsecond() - now.as_microsecond();
        let remaining = TOKEN_SECONDS - elapsed.max(0) / 1_000_000;
        if remaining <= 0 {
            return Err(DENIED);
        }
        return Ok(json!({
            "access_token": token,
            "token_type": "Bearer",
            "expires_in": remaining,
            "scope": s.p_scopes.join(" "),
        }));
    }
    Ok(Value::String(token))
}
