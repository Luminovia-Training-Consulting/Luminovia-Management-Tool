//! Adapt the private calendar reader and compatibility fixtures to the shared renderer.
//!
//! This boundary ignores additive RPC fields, preserves the exact ordered facts for
//! capability rechecks, and rejects malformed payloads before rendering private data.

use luminovia_backend::calendar_feed::{Event, EventKind, Snapshot as RenderSnapshot, render};
#[cfg(test)]
use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, Visitor, value::MapAccessDeserializer},
};
#[cfg(test)]
use std::fmt;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

pub(super) const MAX_ITEMS: usize = 2_000;
const MAX_LABEL_UTF16: usize = 80;

/// One validated event, including raw timestamp spellings used for exact equality.
#[derive(Clone, PartialEq, Eq)]
struct Item {
    id: String,
    kind: EventKind,
    title: String,
    starts_at: String,
    ends_at: String,
    starts_ns: i128,
    starts_ms: i64,
    ends_ms: i64,
    time_zone: String,
}

/// Ordered feed facts; equality intentionally includes every renderer input and raw date.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Snapshot {
    label: String,
    items: Vec<Item>,
}

#[cfg(test)]
#[derive(Deserialize)]
struct WireSnapshot {
    label: String,
    items: Vec<Object<WireItem>>,
}

#[cfg(test)]
#[derive(Deserialize)]
struct WireItem {
    id: String,
    kind: String,
    title: String,
    starts_at: String,
    ends_at: String,
    time_zone: String,
}

/// Require a JSON object while letting the wrapped struct stream map fields directly.
/// Derived structs then reject duplicate known fields and skip unknown values without
/// constructing an intermediate `serde_json::Value` tree.
#[cfg(test)]
struct Object<T>(T);

#[cfg(test)]
impl<'de, T> Deserialize<'de> for Object<T>
where
    T: Deserialize<'de>,
{
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct ObjectVisitor<T>(std::marker::PhantomData<T>);

        impl<'de, T> Visitor<'de> for ObjectVisitor<T>
        where
            T: Deserialize<'de>,
        {
            type Value = Object<T>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a JSON object")
            }

            fn visit_map<A>(self, map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                T::deserialize(MapAccessDeserializer::new(map)).map(Object)
            }
        }

        deserializer.deserialize_map(ObjectVisitor(std::marker::PhantomData))
    }
}

// Keep the full precision for ordering even though the renderer takes
// milliseconds. A pre-epoch partial millisecond rounds towards the past.
fn nanos(raw: &str) -> Option<i128> {
    if raw.as_bytes().get(17..19) == Some(b"60") {
        return None;
    }
    Some(
        OffsetDateTime::parse(raw, &Rfc3339)
            .ok()?
            .unix_timestamp_nanos(),
    )
}
fn millis(value: i128) -> Option<i64> {
    value.div_euclid(1_000_000).try_into().ok()
}
fn instant(raw: &str) -> Option<i64> {
    millis(nanos(raw)?)
}

pub(super) type FeedRow = (String, String, String, String, String, bool);

// Direct reads pin DateStyle and UTC in the transaction. Reuse each owned
// timestamp buffer instead of formatting and reparsing it via a second codec.
pub(super) fn utc(mut raw: String) -> Option<String> {
    if raw.as_bytes().get(10) != Some(&b' ') || !raw.ends_with("+00") {
        return None;
    }
    raw.replace_range(10..11, "T");
    raw.truncate(raw.len() - 3);
    raw.push('Z');
    Some(raw)
}

fn snapshot(
    label: String,
    rows: impl ExactSizeIterator<Item = Option<FeedRow>>,
) -> Option<Snapshot> {
    if rows.len() > MAX_ITEMS
        || label.encode_utf16().take(MAX_LABEL_UTF16 + 1).count() > MAX_LABEL_UTF16
    {
        return None;
    }
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let (id, title, starts_at, ends_at, time_zone, personal) = row?;
        if !luminovia_backend::identifiers::is_uuid_lower(&id) {
            return None;
        }
        let starts_ns = nanos(&starts_at)?;
        let starts_ms = millis(starts_ns)?;
        let ends_ms = instant(&ends_at)?;
        if ends_ms <= starts_ms {
            return None;
        }
        let kind = if personal {
            EventKind::Private
        } else {
            EventKind::Assignment
        };
        items.push(Item {
            id,
            title,
            time_zone,
            starts_at,
            ends_at,
            starts_ns,
            starts_ms,
            ends_ms,
            kind,
        });
    }
    Some(Snapshot { label, items })
}

pub(super) fn from_rows(label: String, rows: Vec<FeedRow>) -> Option<Snapshot> {
    let mut feed = snapshot(
        label,
        rows.into_iter()
            .map(|(id, title, start, end, zone, personal)| {
                Some((id, title, utc(start)?, utc(end)?, zone, personal))
            }),
    )?;
    feed.items.sort_unstable_by(|a, b| {
        a.starts_ns
            .cmp(&b.starts_ns)
            .then_with(|| a.id.cmp(&b.id))
            .then_with(|| (a.kind == EventKind::Private).cmp(&(b.kind == EventKind::Private)))
    });
    Some(feed)
}

/// Decode one JSON object. Serde rejects missing or wrongly typed required fields;
/// unknown fields are ignored for additive RPC compatibility.
#[cfg(test)]
pub(super) fn decode(bytes: &[u8]) -> Option<Snapshot> {
    let wire: WireSnapshot = serde_json::from_slice::<Object<WireSnapshot>>(bytes)
        .ok()?
        .0;
    snapshot(
        wire.label,
        wire.items.into_iter().map(|Object(item)| {
            let personal = match item.kind.as_str() {
                "assignment" => false,
                "private" => true,
                _ => return None,
            };
            Some((
                item.id,
                item.title,
                item.starts_at,
                item.ends_at,
                item.time_zone,
                personal,
            ))
        }),
    )
}

impl Snapshot {
    /// Render through the existing bounded implementation; invalid IDs, intervals,
    /// Unicode, or timestamps therefore fail closed at the same trusted boundary.
    pub(super) fn render(&self, stamp_ms: i64) -> Option<String> {
        let events: Vec<_> = self
            .items
            .iter()
            .map(|item| Event {
                id: &item.id,
                kind: item.kind,
                title: &item.title,
                starts_at: &item.starts_at,
                ends_at: &item.ends_at,
                starts_ms: item.starts_ms,
                ends_ms: item.ends_ms,
                time_zone: &item.time_zone,
            })
            .collect();
        render(
            RenderSnapshot {
                label: &self.label,
                items: &events,
            },
            stamp_ms,
        )
        .ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pre_epoch_submillisecond_timestamp_floors_to_previous_millisecond() {
        assert_eq!(instant("1969-12-31T23:59:59.999999Z"), Some(-1));
    }

    const ITEM: &str = r#"{"id":"bb1f0c6e-1c6c-4f3d-adc5-a374e60dcd97","kind":"assignment","title":"Fictional course","starts_at":"2026-10-25T02:30:00+02:00","ends_at":"2026-10-25T02:30:00+01:00","time_zone":"Europe/Berlin"}"#;

    fn payload(label: &str, items: &[&str]) -> Vec<u8> {
        format!(
            "{{\"label\":{},\"items\":[{}]}}",
            serde_json::to_string(label).unwrap(),
            items.join(",")
        )
        .into_bytes()
    }

    #[test]
    fn decodes_offsets_and_retains_raw_timestamp_equality() {
        let first = decode(&payload("Calendar", &[ITEM])).unwrap();
        let shifted = ITEM.replace("2026-10-25T02:30:00+02:00", "2026-10-25T00:30:00Z");
        let second = decode(&payload("Calendar", &[&shifted])).unwrap();
        assert_eq!(first.items[0].starts_ms, second.items[0].starts_ms);
        assert!(first != second);
        assert_eq!(first.items[0].starts_at, "2026-10-25T02:30:00+02:00");
        let body = first.render(1_797_156_000_000).unwrap();
        assert!(body.contains("DTSTART:20261025T003000Z\r\n"));
        assert!(body.contains("DTEND:20261025T013000Z\r\n"));
    }

    #[test]
    fn rejects_invalid_json_shapes_types_kinds_and_dates() {
        for bytes in [
            &b"null"[..],
            b"not json",
            br#"["x",[]]"#,
            br#"{"label":"x","label":"y","items":[]}"#,
            br#"{"label":null,"items":[]}"#,
            br#"{"label":"x","items":{}}"#,
            br#"{"label":"x","items":[{"id":1}]}"#,
            br#"{"label":"x","items":[["x"]]}"#,
            br#"{"label":"x","items":[{"id":"x","kind":"other","title":"x","starts_at":"2026-01-01T00:00:00Z","ends_at":"2026-01-02T00:00:00Z","time_zone":"UTC"}]}"#,
        ] {
            assert!(decode(bytes).is_none());
        }
        assert!(decode(&payload("x", &[ITEM])).is_some());
        let duplicate_id = ITEM.replacen(
            "\"id\":\"bb1f0c6e-1c6c-4f3d-adc5-a374e60dcd97\"",
            "\"id\":\"bb1f0c6e-1c6c-4f3d-adc5-a374e60dcd97\",\"id\":\"bb1f0c6e-1c6c-4f3d-adc5-a374e60dcd97\"",
            1,
        );
        assert!(decode(&payload("x", &[&duplicate_id])).is_none());
        for invalid in [
            "2026-01-01",
            "not-a-date",
            "2026-01-01T00:00:00",
            "2016-12-31T23:59:60Z",
        ] {
            let bad = ITEM.replace("2026-10-25T02:30:00+02:00", invalid);
            assert!(decode(&payload("x", &[&bad])).is_none());
        }
        let mut additive_item = ITEM.trim_end_matches('}').to_owned();
        additive_item.push_str(r#", "new_field": true}"#);
        assert!(decode(&payload("x", &[&additive_item])).is_some());
    }

    #[test]
    fn equality_covers_all_facts_and_order() {
        let base = decode(&payload("x", &[ITEM])).unwrap();
        for (from, to) in [
            ("Fictional course", "Changed course"),
            ("assignment", "private"),
            ("Europe/Berlin", "UTC"),
            ("2026-10-25T02:30:00+01:00", "2026-10-25T03:30:00+01:00"),
        ] {
            let changed = ITEM.replace(from, to);
            assert!(base != decode(&payload("x", &[&changed])).unwrap());
        }
        assert!(base != decode(&payload("other", &[ITEM])).unwrap());
        let other = ITEM.replace("bb1f0c6e", "cc1f0c6e");
        assert!(
            decode(&payload("x", &[ITEM, &other])).unwrap()
                != decode(&payload("x", &[&other, ITEM])).unwrap()
        );
        let mut extra = ITEM.trim_end_matches('}').to_owned();
        extra.push_str(r#", "ignored": {"nested": true}}"#);
        assert!(base == decode(&payload("x", &[&extra])).unwrap());
    }

    #[test]
    fn enforces_snapshot_and_renderer_limits() {
        assert!(decode(&payload(&"x".repeat(81), &[])).is_none());
        assert!(decode(&payload(&"😀".repeat(41), &[])).is_none());
        assert!(decode(&payload(&"😀".repeat(40), &[])).is_some());
        let too_many = format!(
            "{{\"label\":\"x\",\"items\":[{}]}}",
            vec![ITEM; MAX_ITEMS + 1].join(",")
        );
        assert!(decode(too_many.as_bytes()).is_none());

        let invalid_id = ITEM.replace("bb1f0c6e", "gb1f0c6e");
        assert!(decode(&payload("x", &[&invalid_id])).is_none());
        let misplaced_separator = ITEM.replace("bb1f0c6e-", "bb1f0c6-e");
        assert!(decode(&payload("x", &[&misplaced_separator])).is_none());
        let invalid_end = ITEM.replace("2026-10-25T02:30:00+01:00", "2026-10-25T02:30:00+02:00");
        assert!(decode(&payload("x", &[&invalid_end])).is_none());
        assert!(
            decode(&payload("x", &[ITEM]))
                .unwrap()
                .render(i64::MIN)
                .is_none()
        );
    }
}
