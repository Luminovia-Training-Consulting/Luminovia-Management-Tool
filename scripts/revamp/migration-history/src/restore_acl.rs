//! Canonicalize PostgreSQL's one-dimensional aclitem[] output without a connection.
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    io::{self, Read},
};

const MAX_INPUT: u64 = 64 * 1024 * 1024;
const MAX_DESCRIPTORS: usize = 200_000;
const MAX_GRANTS: usize = 1_000_000;

#[derive(Clone, Copy, Deserialize)]
enum Kind {
    #[serde(rename = "r")]
    Relation,
    #[serde(rename = "f")]
    Function,
}
impl Kind {
    fn privileges(self) -> &'static [u8] {
        match self {
            Self::Relation => b"arwdDxtm",
            Self::Function => b"X",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Descriptor {
    #[serde(deserialize_with = "crate::restore_settings::nullable")]
    acl: Option<String>,
    owner: String,
    kind: Kind,
}

// None denotes the implicit PUBLIC grantee. A real role named PUBLIC is Some.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Grant {
    grantor: String,
    grantee: Option<String>,
    privilege: u8,
    grantable: bool,
}

fn invalid() -> io::Error {
    io::Error::other("Invalid restored privilege inventory")
}

fn array_items(mut input: &str) -> io::Result<Vec<String>> {
    input = input.trim();
    let mut count = None;
    if let Some(bounds) = input.strip_prefix('[') {
        let (bounds, tail) = bounds.split_once("]=").ok_or_else(invalid)?;
        let (lower, upper) = bounds.split_once(':').ok_or_else(invalid)?;
        let lower = lower.parse::<i32>().map_err(|_| invalid())?;
        let upper = upper.parse::<i32>().map_err(|_| invalid())?;
        count =
            Some(usize::try_from(i64::from(upper) - i64::from(lower) + 1).map_err(|_| invalid())?);
        input = tail;
    }
    let body = input
        .strip_prefix('{')
        .and_then(|s| s.strip_suffix('}'))
        .ok_or_else(invalid)?;
    let bytes = body.as_bytes();
    let mut position = 0;
    let mut entries = Vec::new();
    if body.trim().is_empty() {
        return if count.is_none_or(|n| n == 0) {
            Ok(entries)
        } else {
            Err(invalid())
        };
    }
    while position < bytes.len() {
        while bytes.get(position).is_some_and(u8::is_ascii_whitespace) {
            position += 1;
        }
        let quoted = bytes.get(position) == Some(&b'"');
        position += usize::from(quoted);
        let mut item = Vec::new();
        let mut end = 0;
        loop {
            let Some(&byte) = bytes.get(position) else {
                if quoted {
                    return Err(invalid());
                }
                break;
            };
            if byte == b'\\' {
                item.push(*bytes.get(position + 1).ok_or_else(invalid)?);
                end = item.len();
                position += 2;
            } else if quoted && byte == b'"' {
                position += 1;
                break;
            } else if !quoted && byte == b',' {
                break;
            } else {
                if !quoted && matches!(byte, b'"' | b'{' | b'}') {
                    return Err(invalid());
                }
                item.push(byte);
                if quoted || !byte.is_ascii_whitespace() {
                    end = item.len();
                }
                position += 1;
            }
        }
        item.truncate(end);
        if item.is_empty() || item.contains(&0) || (!quoted && item.eq_ignore_ascii_case(b"NULL")) {
            return Err(invalid());
        }
        entries.push(String::from_utf8(item).map_err(|_| invalid())?);
        while bytes.get(position).is_some_and(u8::is_ascii_whitespace) {
            position += 1;
        }
        if position == bytes.len() {
            break;
        }
        if bytes[position] != b',' || position + 1 == bytes.len() {
            return Err(invalid());
        }
        position += 1;
    }
    if count.is_some_and(|n| n != entries.len()) {
        return Err(invalid());
    }
    Ok(entries)
}

fn role(input: &str, delimiter: Option<char>) -> io::Result<(String, &str)> {
    if let Some(mut tail) = input.strip_prefix('"') {
        let mut name = String::new();
        loop {
            let (part, rest) = tail.split_once('"').ok_or_else(invalid)?;
            name.push_str(part);
            if let Some(escaped) = rest.strip_prefix('"') {
                name.push('"');
                tail = escaped;
            } else {
                tail = rest;
                break;
            }
        }
        let rest = match delimiter {
            Some(delimiter) => tail.strip_prefix(delimiter).ok_or_else(invalid)?,
            None if tail.is_empty() => tail,
            None => return Err(invalid()),
        };
        if name.is_empty() {
            return Err(invalid());
        }
        return Ok((name, rest));
    }
    let (name, rest) = match delimiter {
        Some(delimiter) => input.split_once(delimiter).ok_or_else(invalid)?,
        None => (input, ""),
    };
    if !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return Err(invalid());
    }
    Ok((name.to_owned(), rest))
}

fn append_item(grants: &mut Vec<Grant>, item: &str, kind: Kind) -> io::Result<()> {
    let (grantee, tail) = role(item, Some('='))?;
    let (rights, grantor) = tail.split_once('/').ok_or_else(invalid)?;
    let (grantor, _) = role(grantor, None)?;
    if grantor.is_empty() {
        return Err(invalid());
    }
    let grantee = (!grantee.is_empty()).then_some(grantee);
    // aclexplode emits one grant per bit within an item. Two separate
    // ACL items still produce two rows, even if they are identical.
    let mut bits = BTreeMap::<u8, bool>::new();
    let mut rights = rights.bytes().peekable();
    while let Some(privilege) = rights.next() {
        if !kind.privileges().contains(&privilege) {
            return Err(invalid());
        }
        let option = rights.next_if_eq(&b'*').is_some();
        *bits.entry(privilege).or_default() |= option;
    }
    grants.extend(bits.into_iter().map(|(privilege, grantable)| Grant {
        grantor: grantor.clone(),
        grantee: grantee.clone(),
        privilege,
        grantable,
    }));
    Ok(())
}

fn grants(input: &Descriptor) -> io::Result<Vec<Grant>> {
    if input.owner.is_empty() || input.owner.contains('\0') {
        return Err(invalid());
    }
    let mut grants = Vec::new();
    if let Some(acl) = &input.acl {
        for item in array_items(acl)? {
            append_item(&mut grants, &item, input.kind)?;
            if grants.len() > MAX_GRANTS {
                return Err(invalid());
            }
        }
    } else {
        for &privilege in input.kind.privileges() {
            grants.push(Grant {
                grantor: input.owner.clone(),
                grantee: Some(input.owner.clone()),
                privilege,
                grantable: false,
            });
        }
        if matches!(input.kind, Kind::Function) {
            grants.push(Grant {
                grantor: input.owner.clone(),
                grantee: None,
                privilege: b'X',
                grantable: false,
            });
        }
    }
    grants.sort_unstable();
    Ok(grants)
}

fn classes(inputs: &[Descriptor]) -> io::Result<Vec<usize>> {
    if inputs.len() > MAX_DESCRIPTORS {
        return Err(invalid());
    }
    let mut known = BTreeMap::new();
    let mut classes = Vec::with_capacity(inputs.len());
    let mut total = 0;
    for input in inputs {
        let acl = grants(input)?;
        total += acl.len();
        if total > MAX_GRANTS {
            return Err(invalid());
        }
        let next = known.len();
        classes.push(*known.entry(acl).or_insert(next));
    }
    Ok(classes)
}

pub(crate) fn run() -> io::Result<()> {
    let mut body = Vec::new();
    io::stdin()
        .lock()
        .take(MAX_INPUT + 1)
        .read_to_end(&mut body)?;
    if body.len() as u64 > MAX_INPUT {
        return Err(invalid());
    }
    let inputs: Vec<Descriptor> = serde_json::from_slice(&body).map_err(|_| invalid())?;
    serde_json::to_writer(io::stdout().lock(), &classes(&inputs)?).map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn item(acl: Option<&str>, kind: &str) -> Descriptor {
        serde_json::from_value(json!({"acl":acl,"owner":"owner","kind":kind})).unwrap()
    }

    #[test]
    fn canonicalizes_defaults_order_options_and_multiplicity() {
        let entries = [
            item(None, "r"),
            item(Some("{owner=amtrwdDx/owner}"), "r"),
            item(None, "f"),
            item(Some("{owner=X/owner,=X/owner}"), "f"),
            item(Some(r#"{owner=X/owner,"\"PUBLIC\"=X/owner"}"#), "f"),
            item(Some("{=X/owner,owner=X/owner,=X/owner}"), "f"),
            item(Some("{owner=X/owner,=X*/owner}"), "f"),
            item(Some("{=XX*/owner,owner=X/owner}"), "f"),
            item(Some("{}"), "r"),
            item(Some("{}"), "f"),
        ];
        assert_eq!(classes(&entries).unwrap(), [0, 0, 1, 1, 2, 3, 4, 4, 5, 5]);
    }

    #[test]
    fn decodes_both_quoting_layers_and_rejects_malformed_entries() {
        let acl = r#"[0:0]={"\"a,b=\"\"c\"\"/d\"=X*/\"grant/owner\""}"#;
        let parsed = grants(&item(Some(acl), "f")).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].grantee.as_deref(), Some("a,b=\"c\"/d"));
        assert_eq!(parsed[0].grantor, "grant/owner");
        assert!(parsed[0].grantable);
        for bad in [
            "{NULL}",
            "{=X/}",
            "{=**/owner}",
            "{=a/owner}",
            "{=X/owner,}",
            "{{=X/owner}}",
            "[0:1]={=X/owner}",
        ] {
            assert!(grants(&item(Some(bad), "f")).is_err(), "{bad}");
        }
        assert!(
            serde_json::from_value::<Descriptor>(json!({"acl":null,"owner":"owner","kind":"x"}))
                .is_err()
        );
    }
}
