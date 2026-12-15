use serde::de::{MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::HashSet;
use std::fmt;

pub(super) struct Ordered<T>(pub(super) Vec<(String, T)>);

fn index_key(key: &str) -> Option<u32> {
    if key == "0" {
        return Some(0);
    }
    if key.is_empty() || key.starts_with('0') || !key.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let value = key.parse::<u64>().ok()?;
    (value < u32::MAX as u64).then_some(value as u32)
}

impl<'de, T> Deserialize<'de> for Ordered<T>
where
    T: Deserialize<'de>,
{
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct OrderedVisitor<T>(std::marker::PhantomData<T>);
        impl<'de, T> Visitor<'de> for OrderedVisitor<T>
        where
            T: Deserialize<'de>,
        {
            type Value = Ordered<T>;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("an object with unique string keys")
            }
            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut entries = Vec::new();
                let mut seen = HashSet::new();
                while let Some((key, value)) = map.next_entry::<String, T>()? {
                    if !seen.insert(key.clone()) {
                        return Err(serde::de::Error::custom("duplicate object key"));
                    }
                    entries.push((key, value));
                }
                let mut ordered = Ordered(entries);
                ordered.sort_keys();
                Ok(ordered)
            }
        }
        deserializer.deserialize_map(OrderedVisitor(std::marker::PhantomData))
    }
}

impl<T: Serialize> Serialize for Ordered<T> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (key, value) in &self.0 {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

impl<T> Ordered<T> {
    // JS enumerates canonical integer indices first, retaining insertion order otherwise.
    pub(super) fn sort_keys(&mut self) {
        self.0
            .sort_by_key(|(key, _)| index_key(key).unwrap_or(u32::MAX));
    }
}
