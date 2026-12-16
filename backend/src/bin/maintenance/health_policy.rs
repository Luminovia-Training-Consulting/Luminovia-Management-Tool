//! Shared validation for public Auth keys and internal REST capabilities.
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};
use std::fmt;

pub(super) const JWKS_LIMIT: usize = 2 * 1024 * 1024;
pub(super) const REST_LIMIT: usize = 4096;
const PRIVATE_FIELDS: &[&str] = &["d", "k", "p", "q", "dp", "dq", "qi", "oth"];

// Parse directly through a visitor: serde_json::Value alone silently keeps
// the last occurrence of a member, including escaped spellings of a key.
struct Unique(Value);

impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(UniqueVisitor)
    }
}

struct UniqueVisitor;

impl<'de> Visitor<'de> for UniqueVisitor {
    type Value = Unique;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("JSON without duplicate object members")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut values: A) -> Result<Unique, A::Error> {
        let mut object = Map::new();
        while let Some(key) = values.next_key::<String>()? {
            if object.contains_key(&key) {
                return Err(de::Error::custom("duplicate object member"));
            }
            object.insert(key, values.next_value::<Unique>()?.0);
        }
        Ok(Unique(Value::Object(object)))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut values: A) -> Result<Unique, A::Error> {
        let mut array = Vec::new();
        while let Some(value) = values.next_element::<Unique>()? {
            array.push(value.0);
        }
        Ok(Unique(Value::Array(array)))
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Unique, E> {
        Ok(Unique(Value::String(value.to_owned())))
    }

    fn visit_bool<E: de::Error>(self, value: bool) -> Result<Unique, E> {
        Ok(Unique(Value::Bool(value)))
    }

    fn visit_i64<E: de::Error>(self, value: i64) -> Result<Unique, E> {
        Ok(Unique(Value::from(value)))
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> Result<Unique, E> {
        Ok(Unique(Value::from(value)))
    }

    fn visit_f64<E: de::Error>(self, value: f64) -> Result<Unique, E> {
        Ok(Unique(Value::from(value)))
    }

    fn visit_unit<E: de::Error>(self) -> Result<Unique, E> {
        Ok(Unique(Value::Null))
    }
}

fn bounded_json(body: &[u8], limit: usize) -> Option<Value> {
    if body.len() > limit {
        return None;
    }
    serde_json::from_slice::<Unique>(body)
        .ok()
        .map(|value| value.0)
}

pub(crate) fn public_jwks(body: &[u8]) -> bool {
    bounded_json(body, JWKS_LIMIT).is_some_and(|value| {
        value
            .get("keys")
            .and_then(Value::as_array)
            .is_some_and(|keys| {
                !keys.is_empty()
                    && keys.iter().all(|key| {
                        key.as_object().is_some_and(|fields| {
                            matches!(
                                fields.get("kty").and_then(Value::as_str),
                                Some("EC" | "RSA" | "OKP")
                            ) && !PRIVATE_FIELDS
                                .iter()
                                .any(|field| fields.contains_key(*field))
                        })
                    })
            })
    })
}

pub(crate) fn internal_rest_ready(body: &[u8]) -> bool {
    bounded_json(body, REST_LIMIT).is_some_and(|value| {
        value.get("edition").and_then(Value::as_str) == Some("internal")
            && value.get("licence_status").and_then(Value::as_str) == Some("not-required")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_jwks_accepts_supported_minimal_keys_and_bounded_metadata() {
        let jwks = br#"{"keys":[{"kty":"EC"},{"kty":"RSA","n":"AQ"},{"kty":"OKP"}],"meta":{"active":true,"versions":[1,-2,3.5,null]}}"#;
        assert!(public_jwks(jwks));
        let mut padded = jwks.to_vec();
        padded.resize(JWKS_LIMIT, b' ');
        assert!(public_jwks(&padded));
        padded.push(b' ');
        assert!(!public_jwks(&padded));
    }

    #[test]
    fn public_jwks_rejects_private_or_ambiguous_documents() {
        for body in [
            r#"{"keys":[]}"#,
            r#"{"keys":[null]}"#,
            r#"{"keys":[{"kty":"oct"}]}"#,
            r#"{"keys":[{"kty":false}]}"#,
            r#"{"keys":[{"kty":"EC","kty":"RSA"}]}"#,
            r#"{"keys":[],"\u006beys":[{"kty":"EC"}]}"#,
            r#"{"keys":[{"kty":"EC","meta":{"x":1,"x":2}}]}"#,
            r#"{"keys":[{"kty":"EC","\u0064":null}]}"#,
            r#"{"keys":[{"kty":"EC"}]} trailing"#,
        ] {
            assert!(!public_jwks(body.as_bytes()), "{body}");
        }
        for field in PRIVATE_FIELDS {
            let body = format!(r#"{{"keys":[{{"kty":"RSA","{field}":null}}]}}"#);
            assert!(!public_jwks(body.as_bytes()), "{field}");
        }
        assert!(!public_jwks(b"\xff"));
    }

    #[test]
    fn rest_requires_internal_capabilities_within_the_byte_limit() {
        let rest = br#"{"edition":"internal","licence_status":"not-required","features":[]}"#;
        let mut padded = rest.to_vec();
        padded.resize(REST_LIMIT, b' ');
        assert!(internal_rest_ready(&padded));
        padded.push(b' ');
        assert!(!internal_rest_ready(&padded));
        for body in [
            r#"{"edition":"internal"}"#,
            r#"{"edition":"external","licence_status":"not-required"}"#,
            r#"{"edition":"internal","licence_status":null}"#,
            r#"{"edition":"external","edition":"internal","licence_status":"not-required"}"#,
            r#"[{"edition":"internal","licence_status":"not-required"}]"#,
        ] {
            assert!(!internal_rest_ready(body.as_bytes()), "{body}");
        }
    }
}
