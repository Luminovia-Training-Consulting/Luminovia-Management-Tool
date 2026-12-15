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
struct Tables {
    methods: BTreeMap<&'static str, Method>,
    actions: BTreeMap<&'static str, Vec<(Method, Action<'static>)>>,
    targets: BTreeMap<&'static str, &'static str>,
    versions: BTreeMap<&'static str, &'static str>,
}
fn valid_key(key: &str) -> bool {
    key.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}
fn decode(c: &'static Contract<'static>) -> Option<Tables> {
    let mut methods = BTreeMap::new();
    for (name, verb) in &c.portal_http_methods.0 {
        let method = super::wire::method(verb);
        if !valid_key(name) || matches!(method, Method::Options | Method::Other) {
            return None;
        }
        methods.insert(name.as_str(), method);
    }
    let mut actions = BTreeMap::new();
    for (name, rules) in &c.portal_http_actions.0 {
        if !valid_key(name) || methods.contains_key(name.as_str()) || rules.0.is_empty() {
            return None;
        }
        let mut ordered = Vec::new();
        for (verb, r) in &rules.0 {
            let method = super::wire::method(verb);
            if !matches!(method, Method::Put | Method::Patch | Method::Delete)
                || r.values.is_empty()
                || !valid_key(r.argument)
                || r.target.into_iter().chain(r.version).any(|s| !valid_key(s))
            {
                return None;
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
    let fields = |table: &'static Ordered<String>| {
        table
            .0
            .iter()
            .map(|(name, key)| {
                (methods.get(name.as_str()) == Some(&Method::Put) && valid_key(key))
                    .then_some((name.as_str(), key.as_str()))
            })
            .collect::<Option<BTreeMap<_, _>>>()
    };
    let targets = fields(&c.portal_http_put_targets)?;
    let versions = fields(&c.portal_http_put_versions)?;
    Some(Tables {
        methods,
        actions,
        targets,
        versions,
    })
}
static CONTRACT: LazyLock<Option<Contract<'static>>> =
    LazyLock::new(|| serde_json::from_str(include_str!("../contracts/portal.json")).ok());
static TABLES: LazyLock<Option<Tables>> = LazyLock::new(|| decode(CONTRACT.as_ref()?));
static RULES: LazyLock<BTreeMap<&'static str, ActionMethods<'static>>> = LazyLock::new(|| {
    TABLES
        .iter()
        .flat_map(|t| t.actions.iter())
        .map(|(&name, list)| (name, ActionMethods { ordered: list }))
        .collect()
});

pub(super) fn load(tokens: &'static [(&'static str, TokenRoute)]) -> Option<Registries<'static>> {
    let t = TABLES.as_ref()?;
    Some(Registries {
        tokens,
        operations: &t.methods,
        actions: &RULES,
        put_targets: &t.targets,
        put_versions: &t.versions,
    })
}

pub fn valid_contract() -> bool {
    let paths = crate::invoice_repository::routes::all();
    covered_by(|path| paths.binary_search(&path).is_ok())
}

/// The portal facade forwards each alias to an authenticated RPC POST.
/// PUT target and version tables are subsets of methods, enforced in decode.
pub fn covered_by(mut registered: impl FnMut(&str) -> bool) -> bool {
    let Some(t) = TABLES.as_ref() else {
        return false;
    };
    !t.methods.is_empty()
        && !t.actions.is_empty()
        && t.methods
            .keys()
            .chain(t.actions.keys())
            .all(|name| registered(&format!("/rest/v1/rpc/{name}")))
}
