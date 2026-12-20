//! Dependency-free iCalendar rendering and snapshot comparison for private feeds.

const MAX_OUTPUT_BYTES: usize = 2_000_000;
const MAX_ITEMS: usize = 2_000;
const JS_TIME_CLIP_MS: i64 = 8_640_000_000_000_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CalendarError {
    InvalidSnapshot,
    InvalidEvent,
    InvalidInstant,
    FeedTooLarge,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum EventKind {
    Assignment,
    Private,
}

impl EventKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Assignment => "assignment",
            Self::Private => "private",
        }
    }
}

#[derive(Clone, Copy)]
/// A feed event with valid Unicode text; epoch values must be parsed from paired raw fields.
pub struct Event<'a> {
    pub id: &'a str,
    pub kind: EventKind,
    pub title: &'a str,
    pub starts_at: &'a str,
    pub ends_at: &'a str,
    /// UTC epoch milliseconds parsed from `starts_at` at the trusted boundary.
    pub starts_ms: i64,
    /// UTC epoch milliseconds parsed from `ends_at` at the trusted boundary.
    pub ends_ms: i64,
    pub time_zone: &'a str,
}

#[derive(Clone, Copy)]
/// Ordered feed facts. All label and event text is valid UTF-8 by construction.
pub struct Snapshot<'a> {
    pub label: &'a str,
    pub items: &'a [Event<'a>],
}

fn valid_millis(millis: i64) -> bool {
    (-JS_TIME_CLIP_MS..=JS_TIME_CLIP_MS).contains(&millis)
}
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    y += i64::from(m <= 2);
    (y, m as u32, d as u32)
}
fn format_ical_time(millis: i64, out: &mut String) {
    let seconds = millis.div_euclid(1000);
    let days = seconds.div_euclid(86_400);
    let day_seconds = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    if (0..=9999).contains(&year) {
        out.push_str(&format!("{year:04}"));
    } else if year < 0 {
        out.push_str(&format!("{:06}", -year));
    } else {
        out.push_str(&format!("+{year:06}"));
    }
    out.push_str(&format!(
        "{month:02}{day:02}T{:02}{:02}{:02}Z",
        day_seconds / 3600,
        day_seconds / 60 % 60,
        day_seconds % 60
    ));
}

struct BoundedWriter {
    text: String,
    bytes: usize,
}
impl BoundedWriter {
    fn new() -> Self {
        Self {
            text: String::new(),
            bytes: 0,
        }
    }
    fn push(&mut self, s: &str) -> Result<(), CalendarError> {
        self.bytes = self
            .bytes
            .checked_add(s.len())
            .filter(|n| *n <= MAX_OUTPUT_BYTES)
            .ok_or(CalendarError::FeedTooLarge)?;
        self.text.push_str(s);
        Ok(())
    }
    fn line(&mut self, s: &str) -> Result<(), CalendarError> {
        if s.len() <= 75 {
            self.push(s)?;
            return self.push("\r\n");
        }
        let mut bytes = 0usize;
        let mut chunk = String::new();
        for ch in s.chars() {
            let size = ch.len_utf8();
            if bytes + size > 75 {
                self.push(&chunk)?;
                self.push("\r\n ")?;
                chunk.clear();
                bytes = 1;
            }
            chunk.push(ch);
            bytes += size;
        }
        self.push(&chunk)?;
        self.push("\r\n")
    }
    fn escaped_line(&mut self, key: &str, value: &str) -> Result<(), CalendarError> {
        let mut bytes = 0usize;
        let mut chunk = String::new();
        for ch in key.chars() {
            if bytes + ch.len_utf8() > 75 {
                self.push(&chunk)?;
                self.push("\r\n ")?;
                chunk.clear();
                bytes = 1;
            }
            chunk.push(ch);
            bytes += ch.len_utf8();
        }
        let emit = |piece: &str,
                    this: &mut Self,
                    chunk: &mut String,
                    bytes: &mut usize|
         -> Result<(), CalendarError> {
            for ch in piece.chars() {
                if *bytes + ch.len_utf8() > 75 {
                    this.push(chunk)?;
                    this.push("\r\n ")?;
                    chunk.clear();
                    *bytes = 1;
                }
                chunk.push(ch);
                *bytes += ch.len_utf8();
            }
            Ok(())
        };
        let mut chars = value.chars().peekable();
        while let Some(ch) = chars.next() {
            let ch = if ch == '\r' {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                '\n'
            } else {
                ch
            };
            let n = ch as u32;
            if !(ch == '\t' || ch == '\n' || (n >= 32 && n != 127)) {
                continue;
            }
            match ch {
                '\\' => emit("\\\\", self, &mut chunk, &mut bytes)?,
                '\n' => emit("\\n", self, &mut chunk, &mut bytes)?,
                ';' => emit("\\;", self, &mut chunk, &mut bytes)?,
                ',' => emit("\\,", self, &mut chunk, &mut bytes)?,
                _ => {
                    let mut buf = [0; 4];
                    emit(ch.encode_utf8(&mut buf), self, &mut chunk, &mut bytes)?;
                }
            }
        }
        self.push(&chunk)?;
        self.push("\r\n")
    }
}

fn valid_event(event: Event<'_>) -> Result<(), CalendarError> {
    if !crate::identifiers::is_uuid_lower(event.id) {
        return Err(CalendarError::InvalidEvent);
    }
    if !valid_millis(event.starts_ms) || !valid_millis(event.ends_ms) {
        return Err(CalendarError::InvalidInstant);
    }
    if event.ends_ms <= event.starts_ms {
        return Err(CalendarError::InvalidEvent);
    }
    Ok(())
}

/// Render deterministically, injecting the timestamp used for all VEVENT DTSTAMP fields.
/// The timestamp and each `*_ms` field are UTC epoch milliseconds parsed at the trusted
/// boundary; original timestamp strings are retained solely for `same_facts` comparisons.
pub fn render(snapshot: Snapshot<'_>, stamp_millis: i64) -> Result<String, CalendarError> {
    if snapshot.label.encode_utf16().take(81).count() > 80 || snapshot.items.len() > MAX_ITEMS {
        return Err(CalendarError::InvalidSnapshot);
    }
    if !valid_millis(stamp_millis) {
        return Err(CalendarError::InvalidInstant);
    }
    // Validate the complete input before emitting output, preserving error precedence.
    for event in snapshot.items {
        valid_event(*event)?;
    }
    let mut writer = BoundedWriter::new();
    for line in [
        "BEGIN:VCALENDAR",
        "VERSION:2.0",
        "PRODID:-//Luminovia//Private Calendar Feed//DE",
        "CALSCALE:GREGORIAN",
    ] {
        writer.line(line)?;
    }
    writer.escaped_line("X-WR-CALNAME:", snapshot.label)?;
    writer.line("REFRESH-INTERVAL;VALUE=DURATION:PT1H")?;
    let mut stamp_line = "DTSTAMP:".to_owned();
    format_ical_time(stamp_millis, &mut stamp_line);
    for event in snapshot.items {
        writer.line("BEGIN:VEVENT")?;
        let uid_line = format!("UID:{}.{}@luminovia.org", event.kind.as_str(), event.id);
        writer.line(&uid_line)?;
        writer.line(&stamp_line)?;
        for line in [
            {
                let mut s = "DTSTART:".to_owned();
                format_ical_time(event.starts_ms, &mut s);
                s
            },
            {
                let mut s = "DTEND:".to_owned();
                format_ical_time(event.ends_ms, &mut s);
                s
            },
        ] {
            writer.line(&line)?;
        }
        writer.escaped_line("SUMMARY:", event.title)?;
        writer.escaped_line("X-LUMINOVIA-TIME-ZONE:", event.time_zone)?;
        for line in ["CLASS:PRIVATE", "TRANSP:OPAQUE", "END:VEVENT"] {
            writer.line(line)?;
        }
    }
    writer.line("END:VCALENDAR")?;
    Ok(writer.text)
}

/// Compare ordered facts byte-for-byte, including raw timestamp strings and parsed epochs.
pub fn same_facts(before: Snapshot<'_>, current: Snapshot<'_>) -> bool {
    before.label == current.label
        && before.items.len() == current.items.len()
        && before.items.iter().zip(current.items).all(|(a, b)| {
            a.id == b.id
                && a.kind == b.kind
                && a.title == b.title
                && a.starts_at == b.starts_at
                && a.ends_at == b.ends_at
                && a.starts_ms == b.starts_ms
                && a.ends_ms == b.ends_ms
                && a.time_zone == b.time_zone
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEM: Event<'static> = Event {
        id: "bb1f0c6e-1c6c-4f3d-adc5-a374e60dcd97",
        kind: EventKind::Assignment,
        title: "Fictional ä course",
        starts_at: "2026-10-25T00:30:00Z",
        ends_at: "2026-10-25T01:30:00Z",
        starts_ms: 1_792_888_200_000,
        ends_ms: 1_792_891_800_000,
        time_zone: "Europe/Berlin",
    };
    const STAMP: i64 = 1_797_156_000_000;

    #[test]
    fn exact_fixture_and_utc_dates() {
        let result = render(
            Snapshot {
                label: "Fictional calendar",
                items: &[ITEM],
            },
            STAMP,
        )
        .unwrap();
        assert_eq!(
            result,
            concat!(
                "BEGIN:VCALENDAR\r\n",
                "VERSION:2.0\r\n",
                "PRODID:-//Luminovia//Private Calendar Feed//DE\r\n",
                "CALSCALE:GREGORIAN\r\n",
                "X-WR-CALNAME:Fictional calendar\r\n",
                "REFRESH-INTERVAL;VALUE=DURATION:PT1H\r\n",
                "BEGIN:VEVENT\r\n",
                "UID:assignment.bb1f0c6e-1c6c-4f3d-adc5-a374e60dcd97@luminovia.org\r\n",
                "DTSTAMP:20261213T100000Z\r\n",
                "DTSTART:20261025T003000Z\r\n",
                "DTEND:20261025T013000Z\r\n",
                "SUMMARY:Fictional ä course\r\n",
                "X-LUMINOVIA-TIME-ZONE:Europe/Berlin\r\n",
                "CLASS:PRIVATE\r\n",
                "TRANSP:OPAQUE\r\n",
                "END:VEVENT\r\n",
                "END:VCALENDAR\r\n"
            )
        );
    }

    #[test]
    fn escaping_and_codepoint_folding() {
        let title = "👩‍🏫 ä ".repeat(20);
        let item = Event {
            title: &title,
            ..ITEM
        };
        let body = render(
            Snapshot {
                label: "Calendar\r\nBEGIN:VEVENT",
                items: &[item],
            },
            STAMP,
        )
        .unwrap();
        assert!(body.split("\r\n").all(|line| line.len() <= 75));
        let unfolded = body.replace("\r\n ", "");
        assert!(unfolded.contains(r"X-WR-CALNAME:Calendar\nBEGIN:VEVENT"));
    }

    #[test]
    fn dates_cover_timeclip_and_expanded_years() {
        let mut max = String::new();
        format_ical_time(JS_TIME_CLIP_MS, &mut max);
        assert_eq!(max, "+2757600913T000000Z");
        assert!(!valid_millis(JS_TIME_CLIP_MS + 1));
        assert!(!valid_millis(i64::MIN));
        assert!(!valid_millis(i64::MAX));
        let mut min = String::new();
        format_ical_time(-JS_TIME_CLIP_MS, &mut min);
        assert_eq!(min, "2718210420T000000Z");
    }

    #[test]
    fn snapshot_equality_is_ordered_and_keeps_raw_dates() {
        let b = Event {
            starts_at: "2026-01-01T00:00:00Z",
            ..ITEM
        };
        let c = Event {
            starts_at: "2025-12-31T19:00:00-05:00",
            ..ITEM
        };
        assert!(!same_facts(
            Snapshot {
                label: "x",
                items: &[b]
            },
            Snapshot {
                label: "x",
                items: &[c]
            }
        ));
        assert!(!same_facts(
            Snapshot {
                label: "x",
                items: &[ITEM]
            },
            Snapshot {
                label: "x",
                items: &[Event {
                    ends_ms: ITEM.ends_ms + 1,
                    ..ITEM
                }]
            }
        ));
        assert!(same_facts(
            Snapshot {
                label: "x",
                items: &[ITEM]
            },
            Snapshot {
                label: "x",
                items: &[ITEM]
            }
        ));
        assert!(!same_facts(
            Snapshot {
                label: "x",
                items: &[ITEM]
            },
            Snapshot {
                label: "x",
                items: &[Event {
                    starts_ms: ITEM.starts_ms + 1,
                    ..ITEM
                }]
            }
        ));
        let reversed = [
            ITEM,
            Event {
                id: "cc1f0c6e-1c6c-4f3d-adc5-a374e60dcd97",
                ..ITEM
            },
        ];
        assert!(!same_facts(
            Snapshot {
                label: "x",
                items: &reversed
            },
            Snapshot {
                label: "x",
                items: &[reversed[1], reversed[0]]
            }
        ));
    }

    #[test]
    fn input_limits_and_invalid_end() {
        assert_eq!(
            render(
                Snapshot {
                    label: &"x".repeat(81),
                    items: &[]
                },
                STAMP
            ),
            Err(CalendarError::InvalidSnapshot)
        );
        let bad = Event {
            ends_at: ITEM.starts_at,
            ends_ms: ITEM.starts_ms,
            ..ITEM
        };
        assert_eq!(
            render(
                Snapshot {
                    label: "x",
                    items: &[bad]
                },
                STAMP
            ),
            Err(CalendarError::InvalidEvent)
        );
        assert!(matches!(
            render(
                Snapshot {
                    label: "x",
                    items: &[]
                },
                i64::MIN
            ),
            Err(CalendarError::InvalidInstant)
        ));
        let valid_astral = "😀".repeat(40);
        assert!(
            render(
                Snapshot {
                    label: &valid_astral,
                    items: &[]
                },
                0
            )
            .is_ok()
        );
        let invalid_astral = "😀".repeat(41);
        assert_eq!(
            render(
                Snapshot {
                    label: &invalid_astral,
                    items: &[]
                },
                0
            ),
            Err(CalendarError::InvalidSnapshot)
        );
        let millisecond = Event {
            ends_ms: ITEM.starts_ms + 1,
            ..ITEM
        };
        assert!(
            render(
                Snapshot {
                    label: "x",
                    items: &[millisecond]
                },
                0
            )
            .is_ok()
        );
        let too_many = [ITEM; MAX_ITEMS + 1];
        assert_eq!(
            render(
                Snapshot {
                    label: "x",
                    items: &too_many
                },
                0
            ),
            Err(CalendarError::InvalidSnapshot)
        );
        let max_items = [ITEM; MAX_ITEMS];
        assert!(
            render(
                Snapshot {
                    label: "x",
                    items: &max_items
                },
                0
            )
            .is_ok()
        );
        let invalid_id = Event {
            id: "g0000000-0000-0000-0000-000000000000",
            ..ITEM
        };
        assert_eq!(
            render(
                Snapshot {
                    label: "x",
                    items: &[invalid_id]
                },
                0
            ),
            Err(CalendarError::InvalidEvent)
        );
    }

    #[test]
    fn rejects_missing_or_misplaced_uuid_separators() {
        for id in [
            "bb1f0c6e01c6c04f3d0adc50a374e60dcd97",
            "bb1f0c6-e1c6c-4f3d-adc5-a374e60dcd97",
        ] {
            assert_eq!(
                valid_event(Event { id, ..ITEM }),
                Err(CalendarError::InvalidEvent)
            );
        }
    }

    #[test]
    fn output_budget_is_enforced_incrementally() {
        let mut writer = BoundedWriter::new();
        writer.push(&"x".repeat(MAX_OUTPUT_BYTES - 81)).unwrap();
        writer.line(&"y".repeat(76)).unwrap();
        assert_eq!(writer.bytes, MAX_OUTPUT_BYTES);
        let mut too_large = BoundedWriter::new();
        too_large.push(&"x".repeat(MAX_OUTPUT_BYTES - 80)).unwrap();
        assert_eq!(
            too_large.line(&"y".repeat(76)),
            Err(CalendarError::FeedTooLarge)
        );
        let title = "x".repeat(1_100);
        let items = [Event {
            title: &title,
            ..ITEM
        }; MAX_ITEMS];
        assert_eq!(
            render(
                Snapshot {
                    label: "x",
                    items: &items
                },
                0
            ),
            Err(CalendarError::FeedTooLarge)
        );
    }
}
