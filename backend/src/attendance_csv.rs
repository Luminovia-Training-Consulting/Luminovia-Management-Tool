//! Streaming, spreadsheet-safe rendering for an authorized attendance report.
//!
//! The caller supplies the facts selected by the authorization boundary. This
//! module performs no reads or mutations and writes the legacy CSV byte format
//! directly to the provided writer.

use std::io::{self, Write};

const HEADER: &str = "course_id,course,session_id,session_start,session_end,time_zone,user_id,name,status,arrival_at,departure_at,verified_minutes";

/// A preselected, authorized attendance report.
#[derive(Clone, PartialEq, Eq)]
pub struct AttendanceReport {
    pub course_id: String,
    pub course: String,
    pub time_zone: String,
    pub session: AttendanceSession,
    pub roster: Vec<AttendancePerson>,
}

/// The first session selected for this report.
#[derive(Clone, PartialEq, Eq)]
pub struct AttendanceSession {
    pub id: String,
    pub starts_at: String,
    pub ends_at: String,
}

/// A roster member and their selected-session attendance facts.
#[derive(Clone, PartialEq, Eq)]
pub struct AttendancePerson {
    pub user_id: String,
    pub name: String,
    pub attendance: AttendanceFacts,
}

/// Attendance values for the already selected session.
#[derive(Clone, PartialEq, Eq)]
pub struct AttendanceFacts {
    pub status: Option<String>,
    pub arrival_at: Option<String>,
    pub departure_at: Option<String>,
    pub minutes: Option<i64>,
}

/// Writes the UTF-8 BOM, CSV header, rows, and final CRLF to `writer`.
///
/// Every field is quoted. A cell beginning with ECMAScript whitespace or one
/// of `=`, `+`, `@`, or `-` receives a leading apostrophe before CSV quoting.
/// Returns the first I/O error without buffering the report in memory.
pub fn write_attendance_csv<W: Write>(report: &AttendanceReport, mut writer: W) -> io::Result<()> {
    writer.write_all(b"\xEF\xBB\xBF")?;
    writer.write_all(HEADER.as_bytes())?;
    writer.write_all(b"\r\n")?;

    for person in &report.roster {
        let fields = [
            report.course_id.as_str(),
            report.course.as_str(),
            report.session.id.as_str(),
            report.session.starts_at.as_str(),
            report.session.ends_at.as_str(),
            report.time_zone.as_str(),
            person.user_id.as_str(),
            person.name.as_str(),
            person.attendance.status.as_deref().unwrap_or("not_marked"),
            person.attendance.arrival_at.as_deref().unwrap_or(""),
            person.attendance.departure_at.as_deref().unwrap_or(""),
        ];
        for field in fields {
            write_cell(&mut writer, field)?;
            writer.write_all(b",")?;
        }
        write_cell(
            &mut writer,
            person
                .attendance
                .minutes
                .map(|minutes| minutes.to_string())
                .as_deref()
                .unwrap_or(""),
        )?;
        writer.write_all(b"\r\n")?;
    }

    Ok(())
}

fn write_cell<W: Write>(writer: &mut W, value: &str) -> io::Result<()> {
    writer.write_all(b"\"")?;
    if value
        .chars()
        .next()
        .is_some_and(is_formula_guarded_first_character)
    {
        writer.write_all(b"'")?;
    }
    let mut remaining = value;
    while let Some(quote) = remaining.find('"') {
        writer.write_all(&remaining.as_bytes()[..quote])?;
        writer.write_all(b"\"\"")?;
        remaining = &remaining[quote + 1..];
    }
    writer.write_all(remaining.as_bytes())?;
    writer.write_all(b"\"")
}

fn is_formula_guarded_first_character(character: char) -> bool {
    matches!(character, '=' | '+' | '@' | '-') || is_ecmascript_whitespace(character)
}

fn is_ecmascript_whitespace(character: char) -> bool {
    matches!(
        character,
        '\u{0009}'..='\u{000D}'
            | '\u{0020}'
            | '\u{00A0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200A}'
            | '\u{2028}'..='\u{2029}'
            | '\u{202F}'
            | '\u{205F}'
            | '\u{3000}'
            | '\u{FEFF}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(roster: Vec<AttendancePerson>) -> AttendanceReport {
        AttendanceReport {
            course_id: "course-id".into(),
            course: "Fictional Course".into(),
            time_zone: "Europe/Berlin".into(),
            session: AttendanceSession {
                id: "session-id".into(),
                starts_at: "2026-11-01T08:00:00Z".into(),
                ends_at: "2026-11-01T09:00:00Z".into(),
            },
            roster,
        }
    }

    fn person(
        name: &str,
        status: Option<&str>,
        arrival: Option<&str>,
        departure: Option<&str>,
        minutes: Option<i64>,
    ) -> AttendancePerson {
        AttendancePerson {
            user_id: "user-id".into(),
            name: name.into(),
            attendance: AttendanceFacts {
                status: status.map(str::to_owned),
                arrival_at: arrival.map(str::to_owned),
                departure_at: departure.map(str::to_owned),
                minutes,
            },
        }
    }

    #[test]
    fn writes_bom_header_rows_and_final_crlf_with_unicode_and_nulls() {
        let report = report(vec![person("Zoë 東京", None, None, None, Some(0))]);
        let mut bytes = Vec::new();
        write_attendance_csv(&report, &mut bytes).unwrap();
        let text = std::str::from_utf8(&bytes[3..]).unwrap();
        assert!(bytes.starts_with(b"\xEF\xBB\xBF"));
        assert!(text.starts_with(HEADER));
        assert!(text.contains("\"Zoë 東京\",\"not_marked\",\"\",\"\",\"0\""));
        assert!(text.ends_with("\r\n"));
    }

    #[test]
    fn matches_legacy_typescript_csv_bytes_for_multiple_rows() {
        let report = report(vec![
            AttendancePerson {
                user_id: "user-1".into(),
                name: "Zoë 東京".into(),
                attendance: AttendanceFacts {
                    status: Some("excused".into()),
                    arrival_at: None,
                    departure_at: None,
                    minutes: Some(0),
                },
            },
            AttendancePerson {
                user_id: "user-2".into(),
                name: "=DUMMY(\"Quoted\", 1)".into(),
                attendance: AttendanceFacts {
                    status: Some("present".into()),
                    arrival_at: Some("2026-11-01T08:03:00Z".into()),
                    departure_at: Some("2026-11-01T09:00:00Z".into()),
                    minutes: Some(57),
                },
            },
        ]);
        let report = AttendanceReport {
            roster: {
                let mut roster = report.roster;
                roster.push(AttendancePerson {
                    user_id: "user-3".into(),
                    name: "Fictional third learner".into(),
                    attendance: AttendanceFacts {
                        status: None,
                        arrival_at: None,
                        departure_at: None,
                        minutes: None,
                    },
                });
                roster
            },
            ..report
        };
        let mut bytes = Vec::new();
        write_attendance_csv(&report, &mut bytes).unwrap();
        let expected = concat!(
            "\u{FEFF}",
            "course_id,course,session_id,session_start,session_end,time_zone,user_id,name,status,arrival_at,departure_at,verified_minutes\r\n",
            "\"course-id\",\"Fictional Course\",\"session-id\",\"2026-11-01T08:00:00Z\",\"2026-11-01T09:00:00Z\",\"Europe/Berlin\",\"user-1\",\"Zoë 東京\",\"excused\",\"\",\"\",\"0\"\r\n",
            "\"course-id\",\"Fictional Course\",\"session-id\",\"2026-11-01T08:00:00Z\",\"2026-11-01T09:00:00Z\",\"Europe/Berlin\",\"user-2\",\"'=DUMMY(\"\"Quoted\"\", 1)\",\"present\",\"2026-11-01T08:03:00Z\",\"2026-11-01T09:00:00Z\",\"57\"\r\n",
            "\"course-id\",\"Fictional Course\",\"session-id\",\"2026-11-01T08:00:00Z\",\"2026-11-01T09:00:00Z\",\"Europe/Berlin\",\"user-3\",\"Fictional third learner\",\"not_marked\",\"\",\"\",\"\"\r\n",
        );
        assert_eq!(bytes, expected.as_bytes());
    }

    #[test]
    fn escapes_quotes_and_guards_formula_prefixes_with_ecmascript_whitespace() {
        let report = report(vec![
            person("=SUM(\"A\",1)", Some("excused"), None, None, Some(0)),
            person("\u{FEFF}+formula", Some("present"), None, None, Some(12)),
            person("-1", Some("present"), None, None, Some(-3)),
            person("\u{0085}=formula", Some("present"), None, None, Some(1)),
        ]);
        let mut bytes = Vec::new();
        write_attendance_csv(&report, &mut bytes).unwrap();
        let text = std::str::from_utf8(&bytes[3..]).unwrap();
        assert!(text.contains("\"'=SUM(\"\"A\"\",1)\""));
        assert!(text.contains("\"'\u{FEFF}+formula\""));
        assert!(text.contains("\"'-1\""));
        assert!(text.contains("\"\u{0085}=formula\""));
        assert!(text.contains("\"excused\",\"\",\"\",\"0\""));
    }

    #[test]
    fn empty_roster_still_writes_bom_header_and_final_crlf() {
        let mut bytes = Vec::new();
        write_attendance_csv(&report(vec![]), &mut bytes).unwrap();
        assert_eq!(&bytes[3..], format!("{HEADER}\r\n").as_bytes());
    }

    struct FailingWriter {
        remaining: usize,
    }

    impl Write for FailingWriter {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if self.remaining == 0 {
                return Err(io::Error::other("injected write failure"));
            }
            let written = bytes.len().min(self.remaining);
            self.remaining -= written;
            Ok(written)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn propagates_writer_errors() {
        let error =
            write_attendance_csv(&report(vec![]), FailingWriter { remaining: 5 }).unwrap_err();
        assert_eq!(error.to_string(), "injected write failure");
    }
}
