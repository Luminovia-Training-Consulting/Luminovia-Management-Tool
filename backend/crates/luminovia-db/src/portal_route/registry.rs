//! One immutable contract shared with the API explorer. Decode once, before
//! serving requests. Preserve method order for preflight and Allow headers.
use super::{Action, ActionMethods, ActionValue, Method, Registries, TokenRoute};
use serde::{
    Deserialize, Deserializer,
    de::{Error, MapAccess, Visitor},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    marker::PhantomData,
    sync::LazyLock,
};

struct Ordered<T>(Vec<(String, T)>);
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Ordered<T> {
    fn deserialize<D: Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        struct Pairs<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for Pairs<T> {
            type Value = Ordered<T>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a route map with unique keys")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut entries = Vec::new();
                let mut seen = BTreeSet::new();
                while let Some((key, value)) = map.next_entry::<String, T>()? {
                    if !seen.insert(key.clone()) {
                        return Err(A::Error::custom("duplicate route key"));
                    }
                    entries.push((key, value));
                }
                Ok(Ordered(entries))
            }
        }
        decoder.deserialize_map(Pairs(PhantomData))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule<'a> {
    argument: &'a str,
    #[serde(borrow)]
    values: Vec<ActionValue<'a>>,
    target: Option<&'a str>,
    version: Option<&'a str>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Contract<'a> {
    #[serde(borrow)]
    portal_http_actions: Ordered<Ordered<Rule<'a>>>,
    portal_http_methods: Ordered<String>,
    portal_http_put_targets: Ordered<String>,
    portal_http_put_versions: Ordered<String>,
}
struct Tables<'a> {
    methods: BTreeMap<&'a str, Method>,
    actions: BTreeMap<&'a str, Vec<(Method, Action<'a>)>>,
    targets: BTreeMap<&'a str, &'a str>,
    versions: BTreeMap<&'a str, &'a str>,
}
fn valid_key(key: &str) -> bool {
    key.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}
fn decode<'a>(c: &'a Contract<'a>) -> Result<Tables<'a>, String> {
    let mut methods = BTreeMap::new();
    for (name, verb) in &c.portal_http_methods.0 {
        let method = super::wire::method(verb);
        if !valid_key(name) || matches!(method, Method::Options | Method::Other) {
            return Err(format!("invalid portal method entry: {name} ({verb})"));
        }
        methods.insert(name.as_str(), method);
    }
    let mut actions = BTreeMap::new();
    for (name, rules) in &c.portal_http_actions.0 {
        if !valid_key(name) || methods.contains_key(name.as_str()) || rules.0.is_empty() {
            return Err(format!("invalid portal action entry: {name}"));
        }
        let mut ordered = Vec::new();
        for (verb, r) in &rules.0 {
            let method = super::wire::method(verb);
            if !matches!(method, Method::Put | Method::Patch | Method::Delete)
                || r.values.is_empty()
                || !valid_key(r.argument)
                || r.target.into_iter().chain(r.version).any(|s| !valid_key(s))
            {
                return Err(format!("invalid portal action rule: {name} {verb}"));
            }
            ordered.push((
                method,
                Action {
                    argument: r.argument,
                    values: &r.values,
                    target: r.target,
                    version: r.version,
                },
            ));
        }
        actions.insert(name.as_str(), ordered);
    }
    let fields = |label: &str, table: &'a Ordered<String>| {
        table
            .0
            .iter()
            .map(|(name, key)| {
                if methods.get(name.as_str()) == Some(&Method::Put) && valid_key(key) {
                    Ok((name.as_str(), key.as_str()))
                } else {
                    Err(format!("invalid {label} mapping for {name}: {key}"))
                }
            })
            .collect::<Result<BTreeMap<_, _>, _>>()
    };
    let targets = fields("portalHttpPutTargets", &c.portal_http_put_targets)?;
    let versions = fields("portalHttpPutVersions", &c.portal_http_put_versions)?;
    if methods.is_empty() || actions.is_empty() {
        return Err("portal contract must define non-empty methods and actions".to_owned());
    }
    Ok(Tables {
        methods,
        actions,
        targets,
        versions,
    })
}
fn parse_contract(raw: &str) -> Result<Contract<'_>, String> {
    serde_json::from_str(raw).map_err(|err| format!("failed to parse portal contract JSON: {err}"))
}
static CONTRACT: LazyLock<Contract<'static>> = LazyLock::new(|| {
    parse_contract(include_str!("../../../../src/contracts/portal.json"))
        .unwrap_or_else(|err| panic!("invalid embedded contracts/portal.json: {err}"))
});
static TABLES: LazyLock<Tables<'static>> = LazyLock::new(|| {
    decode(&CONTRACT).unwrap_or_else(|err| panic!("invalid embedded contracts/portal.json: {err}"))
});
static RULES: LazyLock<BTreeMap<&'static str, ActionMethods<'static>>> = LazyLock::new(|| {
    TABLES
        .actions
        .iter()
        .map(|(&name, list)| (name, ActionMethods { ordered: list }))
        .collect()
});

pub(super) fn load(tokens: &'static [(&'static str, TokenRoute)]) -> Registries<'static> {
    Registries {
        tokens,
        operations: &TABLES.methods,
        actions: &RULES,
        put_targets: &TABLES.targets,
        put_versions: &TABLES.versions,
    }
}

pub fn valid_contract() -> bool {
    let paths = crate::invoice_repository::routes::all();
    covered_by(|path| paths.binary_search(&path).is_ok())
}

/// The portal facade forwards each alias to an authenticated RPC POST.
/// PUT target and version tables are subsets of methods, enforced in decode.
pub fn covered_by(mut registered: impl FnMut(&str) -> bool) -> bool {
    !TABLES.methods.is_empty()
        && !TABLES.actions.is_empty()
        && TABLES
            .methods
            .keys()
            .chain(TABLES.actions.keys())
            .all(|name| registered(&format!("/rest/v1/rpc/{name}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_portal_contract_parses_and_decodes() {
        let contract = parse_contract(include_str!("../../../../src/contracts/portal.json"))
            .expect("embedded contracts/portal.json must parse");
        let tables = decode(&contract).expect("embedded contracts/portal.json must decode");
        assert!(!tables.methods.is_empty());
        assert!(!tables.actions.is_empty());
        assert!(valid_contract());
    }

    #[test]
    fn malformed_portal_contract_returns_explicit_error() {
        let err = parse_contract("{not-json")
            .err()
            .expect("invalid JSON must fail");
        assert!(err.contains("failed to parse portal contract JSON"));

        let empty = parse_contract(
            r#"{
                "portalHttpActions": {},
                "portalHttpMethods": {},
                "portalHttpPutTargets": {},
                "portalHttpPutVersions": {}
            }"#,
        )
        .expect("empty contract schema parses");
        let decode_err = decode(&empty).err().expect("empty tables must fail decode");
        assert!(decode_err.contains("non-empty methods and actions"));
    }
}
