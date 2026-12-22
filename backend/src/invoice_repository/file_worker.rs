//! Trusted-service file lifecycle. Call through the private worker transport,
//! commit only on success, and keep each remote write under its upload lease.
use crate::file_verification::{
    FILE_VALIDATION_RECEIPT, SCANNER_PREFIX, accepted_file_receipt, format_receipt,
};
use crate::identifiers::parse_uuid_bytes;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sqlx::{PgConnection, Postgres, Row, Transaction};

mod academy_asset_input {
    use serde::Deserialize;
    use serde_json::Value;

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct AssetQuery {
        mode: String,
        query: [(String, String); 2],
    }

    /// Require exactly one mode and one canonical, nonnegative version.
    pub fn academy_asset_input(body: &[u8]) -> Value {
        let Ok(input) = serde_json::from_slice::<AssetQuery>(body) else {
            return Value::Null;
        };
        if !matches!(input.mode.as_str(), "academy-logo" | "academy-pwa-icon") {
            return Value::Null;
        }
        let get = |key| {
            input
                .query
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.as_str())
        };
        if get("mode") != Some(input.mode.as_str()) {
            return Value::Null;
        }
        let Some(raw) = get("expected_version") else {
            return Value::Null;
        };
        match raw.parse::<i32>() {
            Ok(n) if n >= 0 && raw == n.to_string() => Value::from(n),
            _ => Value::Null,
        }
    }
}
mod academy_public_asset {
    use serde::Deserialize;
    use serde_json::{Value, json};

    #[derive(Deserialize)]
    struct Brand<'a> {
        version: i64,
        name: &'a str,
        short_name: &'a str,
        theme_color: &'a str,
    }

    fn brand_valid(value: &Value) -> Option<Brand<'_>> {
        // Project just the four public fields. Do not copy or disclose extra metadata.
        let brand = Brand::deserialize(value).ok()?;
        if brand.version <= 0
            || brand.version > i32::MAX as i64
            || brand.name.is_empty()
            || brand.name.encode_utf16().count() > 144
            || brand.short_name.is_empty()
            || brand.short_name.encode_utf16().count() > 40
            || brand.theme_color.len() != 7
            || !brand.theme_color.starts_with('#')
            || !brand.theme_color.as_bytes()[1..]
                .iter()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
        {
            return None;
        }
        Some(brand)
    }
    fn first<'a>(query: &'a [(String, String)], name: &str) -> Option<&'a str> {
        query
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
    fn variant(value: &str) -> bool {
        matches!(value, "icon_192" | "icon_512" | "maskable_512")
    }

    /// Project a query and optional authorized brand facts into the stable public asset contract.
    pub fn academy_public_asset_value(query: &[(String, String)], brand: Option<&Value>) -> Value {
        let Some(mode) = first(query, "mode") else {
            return Value::Null;
        };
        if mode == "academy-pwa-manifest" {
            if query.len() != 1 {
                return Value::Null;
            }
            let Some(brand) = brand.and_then(brand_valid) else {
                return Value::Null;
            };
            let version = brand.version;
            let name = brand.name;
            let short = brand.short_name;
            let color = brand.theme_color;
            return json!({"manifest":{
                "id":"/","start_url":"/","scope":"/","display":"standalone",
                "name":name,"short_name":short,"description":name,"theme_color":color,"background_color":"#f8f5ee",
                "icons":[
                    {"sizes":"192x192","type":"image/png","src":format!("/backend/functions/v1/files?mode=academy-pwa-image&variant=icon_192&version={version}")},
                    {"sizes":"512x512","type":"image/png","src":format!("/backend/functions/v1/files?mode=academy-pwa-image&variant=icon_512&version={version}")},
                    {"sizes":"512x512","purpose":"maskable","type":"image/png","src":format!("/backend/functions/v1/files?mode=academy-pwa-image&variant=maskable_512&version={version}")},
                ],
            }});
        }
        if mode != "academy-pwa-image" {
            return Value::Null;
        }
        let Some(asset) = first(query, "variant").filter(|value| variant(value)) else {
            return Value::Null;
        };
        let revision = first(query, "version");
        if query.len() != if revision.is_some() { 3 } else { 2 } {
            return Value::Null;
        }
        let version = match revision {
            None => Value::Null,
            Some(raw) => {
                if raw.is_empty()
                    || raw.len() > 10
                    || raw.starts_with('0')
                    || !raw.bytes().all(|b| b.is_ascii_digit())
                {
                    return Value::Null;
                }
                let Ok(number) = raw.parse::<i64>() else {
                    return Value::Null;
                };
                if number > i32::MAX as i64 {
                    return Value::Null;
                }
                json!(number)
            }
        };
        json!({"variant":asset,"version":version})
    }

    /// IPC adapter for callers that already supply a JSON request body.
    pub fn academy_public_asset(body: &[u8]) -> Value {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Input {
            query: Vec<(String, String)>,
            brand: Option<Value>,
        }
        let Ok(input) = serde_json::from_slice::<Input>(body) else {
            return Value::Null;
        };
        academy_public_asset_value(&input.query, input.brand.as_ref())
    }
}
mod audit_dao;
pub(crate) mod document_download {
    //! Only authenticated private IPC supplies the facts of an existing document
    //! grant. Never accept a path, actor or worker operation from the public input.
    use super::*;
    use serde::Serialize;
    use std::io::{self, Write};

    pub struct DownloadPlan {
        metadata: Value,
        lookup: Option<(&'static str, Value)>,
    }

    #[derive(Serialize)]
    #[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
    #[cfg_attr(feature = "ts-bindings", ts(rename = "DocumentDownloadEnvelope"))]
    pub(crate) struct Envelope<'a> {
        request: &'a Value,
        facts: &'a Value,
    }

    impl DownloadPlan {
        pub fn prepare(body: &[u8]) -> Result<Self> {
            if body.len() > 32 * 1024 {
                return Err(BAD);
            }
            let envelope: Value = input(body)?;
            Self::prepare_parts(&envelope["request"], &envelope["facts"])
        }

        pub fn prepare_values(request: &Value, facts: &Value) -> Result<Self> {
            struct Bound(usize);
            impl Write for Bound {
                fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                    self.0 = self.0.saturating_add(bytes.len());
                    if self.0 > 32 * 1024 {
                        return Err(io::Error::other("size limit"));
                    }
                    Ok(bytes.len())
                }
                fn flush(&mut self) -> io::Result<()> {
                    Ok(())
                }
            }
            serde_json::to_writer(&mut Bound(0), &Envelope { request, facts }).map_err(|_| BAD)?;
            Self::prepare_parts(request, facts)
        }

        fn prepare_parts(request: &Value, facts: &Value) -> Result<Self> {
            let command = document_input::document_input_value(request).ok_or(DENIED)?;
            if command["delivery"] != "storage" {
                return Err(DENIED);
            }
            let kind = request["kind"].as_str().ok_or(DENIED)?;
            let file = id(request["id"].as_str().ok_or(DENIED)?)?;
            let sha = facts["sha256"]
                .as_str()
                .filter(|v| digest(v))
                .ok_or(DENIED)?;
            let (mime, filename) = document_headers::headers(facts).ok_or(DENIED)?;
            let mut metadata =
                json!({"sha256":sha,"filename":filename,"mime":mime,"exactSize":null});
            let version = || id(facts["version_id"].as_str().ok_or(DENIED)?);
            if matches!(
                kind,
                "participant_submission"
                    | "portfolio_evidence"
                    | "retained_course_file"
                    | "teaching_outline"
                    | "course_chat_attachment"
            ) {
                let limit = if matches!(kind, "participant_submission" | "portfolio_evidence") {
                    10
                } else {
                    100
                };
                let size = facts["size_bytes"]
                    .as_u64()
                    .filter(|s| (1..=limit * 1024 * 1024).contains(s))
                    .ok_or(DENIED)?;
                if version()? != id(request["version_id"].as_str().ok_or(DENIED)?)? {
                    return Err(DENIED);
                }
                metadata["exactSize"] = json!(size);
            }
            let lookup = match kind {
                "participant_submission" => Some((
                    "course_submission_storage_path",
                    json!({"p_run_id":file,"p_version_id":version()?}),
                )),
                "portfolio_evidence" => Some((
                    "learning_file_storage_path",
                    json!({"p_kind":"portfolio_evidence","p_version_id":version()?,"p_sha256":sha,"p_run_id":null,"p_round_number":null}),
                )),
                "retained_course_file" | "teaching_outline" => Some((
                    "file_evidence_metadata",
                    json!({"p_kind":"course","p_version_id":version()?,"p_sha256":sha}),
                )),
                "wiki_resource" => Some((
                    "wiki_attachment_storage_path",
                    json!({"p_id":file,"p_version_id":version()?}),
                )),
                "resource"
                | "exam"
                | "attendance_evidence"
                | "request_resource"
                | "course_chat_attachment" => {
                    metadata["path"] = path(&facts["object_path"])?;
                    None
                }
                _ => return Err(DENIED),
            };
            Ok(Self { metadata, lookup })
        }

        /// Avoid taking a connection when the authorized grant carries its path.
        pub fn direct(self) -> std::result::Result<Value, Self> {
            if self.lookup.is_none() {
                Ok(self.metadata)
            } else {
                Err(self)
            }
        }

        pub async fn resolve(
            mut self,
            tx: &mut Transaction<'_, Postgres>,
            tenant: &str,
        ) -> Result<Value> {
            let (name, args) = self.lookup.ok_or(DENIED)?;
            let result = super::execute(tx, tenant, name, FileInput::Native(&args)).await?;
            self.metadata["path"] = path(if name == "file_evidence_metadata" {
                &result["object_path"]
            } else {
                &result
            })?;
            Ok(self.metadata)
        }
    }

    fn path(value: &Value) -> Result<Value> {
        let s = value.as_str().ok_or(DENIED)?;
        if s.len() > 2048
            || s.contains(['\\', '?', '#'])
            || s.chars().any(char::is_control)
            || s.split('/').any(|part| matches!(part, "" | "." | ".."))
        {
            return Err(DENIED);
        }
        Ok(value.clone())
    }
}
mod document_headers {
    use serde_json::Value;

    /// Produce the attachment metadata accepted by the course-document storage
    /// grant. The MIME allowlist prevents active content and unsafe parameters.
    pub(super) fn headers(facts: &Value) -> Option<(String, String)> {
        let mime = facts
            .get("mime_type")
            .and_then(Value::as_str)
            .unwrap_or("application/octet-stream");
        if mime.chars().any(char::is_control) {
            return None;
        }
        let mime = safe_mime(mime).unwrap_or_else(|| "application/octet-stream".into());
        let raw_name = facts
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("course-resource");
        let mut filename = String::new();
        for unit in raw_name.encode_utf16().take(120) {
            let c = char::from_u32(u32::from(unit)).unwrap_or('_');
            filename.push(
                if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                    c
                } else {
                    '_'
                },
            );
        }
        if filename.is_empty() || filename == "." || filename == ".." {
            return None;
        }
        Some((mime, filename))
    }

    fn safe_mime(value: &str) -> Option<String> {
        let mut parts = value.split(';');
        let media = parts.next()?.trim().to_ascii_lowercase();
        let allowed = matches!(
            media.as_str(),
            "application/octet-stream"
                | "application/pdf"
                | "application/zip"
                | "application/rtf"
                | "application/msword"
                | "application/vnd.ms-excel"
                | "application/vnd.ms-powerpoint"
                | "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
                | "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
                | "application/vnd.openxmlformats-officedocument.presentationml.presentation"
                | "application/vnd.oasis.opendocument.text"
                | "application/vnd.oasis.opendocument.spreadsheet"
                | "application/vnd.oasis.opendocument.presentation"
                | "image/jpeg"
                | "image/png"
                | "image/gif"
                | "image/webp"
                | "audio/mpeg"
                | "audio/ogg"
                | "audio/wav"
                | "video/mp4"
                | "video/webm"
                | "text/csv"
                | "text/plain"
        );
        if !allowed {
            return None;
        }
        let mut result = media;
        for parameter in parts {
            let (key, value) = parameter.trim().split_once('=')?;
            if !key.trim().eq_ignore_ascii_case("charset")
                || !value.trim().trim_matches('"').eq_ignore_ascii_case("utf-8")
                || !result.starts_with("text/")
            {
                return None;
            }
            if result.contains(';') {
                return None;
            }
            result.push_str("; charset=utf-8");
        }
        Some(result)
    }
}
mod document_input;
mod evidence;
mod file_request {
    use super::upload_mode::UploadMode;
    use crate::upload_policy::ArchiveFormat;
    use serde::Deserialize;
    use serde_json::{Value, json};

    use crate::upload_policy::MAX_FILE_SIZE as MAX_FILE_BYTES;
    const MAX_SCOPED_BYTES: usize = 10 * 1024 * 1024;

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        query: String,
        multipart: bool,
        #[serde(default)]
        download: Option<Value>,
    }

    /// Project the exact upload/read query modes into the native files policy.
    pub fn file_request(body: &[u8]) -> Value {
        let Ok(input) = serde_json::from_slice::<Input>(body) else {
            return Value::Null;
        };
        let Some((mode, learning_read_action)) = request_mode(&input.query, input.multipart) else {
            return Value::Null;
        };
        let scoped_intake = mode.is_some_and(|m| m != UploadMode::General);
        // Validate the bounded download command alongside the existing mode
        // projection so callers pay for one worker request. Authorization and
        // resource grants remain in the authenticated handlers/RPCs.
        // Older gateways only project the mode and validate the body locally.
        if let Some(download) = input.download.as_ref()
            && (input.multipart || !valid_download(download, learning_read_action))
        {
            return Value::Null;
        }
        json!({
            "scopedIntake":scoped_intake,
            "learningReadAction":learning_read_action,
            "archiveFormat":match mode.and_then(UploadMode::archive) {
                Some(ArchiveFormat::Scorm) => Some("scorm"),
                Some(ArchiveFormat::H5p) => Some("h5p"),
                _ => None,
            },
            "maxBytes":byte_limit(scoped_intake)
        })
    }

    fn byte_limit(scoped: bool) -> usize {
        if scoped {
            MAX_SCOPED_BYTES
        } else {
            MAX_FILE_BYTES
        }
    }

    /// Resolve the allowed multipart mode before consuming the body.
    pub fn multipart_limits(query: &str) -> Option<(usize, Option<ArchiveFormat>)> {
        let mode = request_mode(query, true)?.0?;
        Some((byte_limit(mode != UploadMode::General), mode.archive()))
    }

    fn request_mode(
        query: &str,
        multipart: bool,
    ) -> Option<(Option<UploadMode>, Option<&'static str>)> {
        let learning_read_action = match query {
            "?mode=scorm-download" => Some("course_scorm_download"),
            "?mode=h5p-download" => Some("course_h5p_download"),
            "?mode=peer-feedback-download" => Some("course_peer_feedback_download"),
            _ => None,
        };
        let mode = UploadMode::parse(query);
        let scoped_intake = mode.is_some_and(|m| m != UploadMode::General);
        if (mode.is_none() && learning_read_action.is_none())
            || (scoped_intake && !multipart)
            || (learning_read_action.is_some() && multipart)
        {
            return None;
        }
        Some((mode, learning_read_action))
    }

    /// Native downloads cannot select a scoped multipart upload.
    pub fn file_download_request(query: &str, download: &Value) -> bool {
        request_mode(query, false).is_some_and(|(_, action)| valid_download(download, action))
    }

    fn valid_download(value: &Value, learning_action: Option<&str>) -> bool {
        let Some(item) = value.as_object() else {
            return false;
        };
        let Some(action) = item.get("action").and_then(Value::as_str) else {
            return false;
        };
        if learning_action.is_some_and(|expected| action != expected) {
            return false;
        }
        let uuid = |key: &str| {
            item.get(key)
                .and_then(Value::as_str)
                .is_some_and(|s| super::parse_uuid_bytes(s).is_ok())
        };
        let exact = |keys: &[&str]| {
            item.len() == keys.len() && keys.iter().all(|key| item.contains_key(*key))
        };
        match action {
            "job_source_available" | "job_source_download" => {
                exact(&["action", "job_id", "source_id"]) && uuid("job_id") && uuid("source_id")
            }
            "avatar" => {
                uuid("user_id") && item.get("version_id").is_none_or(|_| uuid("version_id"))
            }
            "qualification_evidence_download" => uuid("evidence_id"),
            "contract_review_download" => {
                exact(&["action", "user_id", "version_id"]) && uuid("user_id") && uuid("version_id")
            }
            "organisation_contract_download" => {
                exact(&["action", "organisation_id", "id"]) && uuid("organisation_id") && uuid("id")
            }
            "course_peer_feedback_download" => {
                exact(&["action", "run_id", "round", "version_id"])
                    && uuid("run_id")
                    && uuid("version_id")
                    && item.get("round").and_then(Value::as_f64).is_some_and(|n| {
                        n.is_finite() && n.fract() == 0.0 && (1.0..=999_999_999.0).contains(&n)
                    })
            }
            "expense_receipt_download" => {
                exact(&["action", "expense_id", "version_id"])
                    && uuid("expense_id")
                    && uuid("version_id")
            }
            "course_scorm_download" | "course_h5p_download" => {
                exact(&["action", "run_id", "version_id"]) && uuid("run_id") && uuid("version_id")
            }
            "download" => uuid("id") && item.get("version_id").is_none_or(|_| uuid("version_id")),
            _ => false,
        }
    }
}
mod licence;
mod lifecycle;
mod paths;
mod pdf;
mod scanner_receipt {
    use serde::Deserialize;
    use serde_json::Value;
    use time::{Date, Month};

    const MAX_AGE_SECONDS: i64 = 14 * 24 * 60 * 60;
    const MAX_FUTURE_SECONDS: i64 = 24 * 60 * 60;

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        version: String,
    }

    /// Accept a fresh ClamAV ctime signature receipt and reject every extra field.
    pub fn scanner_receipt(body: &[u8]) -> Value {
        let valid = serde_json::from_slice::<Input>(body)
            .ok()
            .is_some_and(|input| scanner_version_valid(&input.version));
        Value::Bool(valid)
    }

    /// Shared typed policy for the worker and the existing JSON wire adapter.
    pub fn scanner_version_valid(value: &str) -> bool {
        valid_at(value, jiff::Timestamp::now().as_second())
    }

    fn valid_at(value: &str, now: i64) -> bool {
        let mut parts = value.split('/');
        let (Some(engine), Some(revision), Some(date), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return false;
        };
        if !valid_engine(engine) || !valid_revision(revision) {
            return false;
        }
        let Some(signature) = signature_seconds(date) else {
            return false;
        };
        let age = now.saturating_sub(signature);
        (-MAX_FUTURE_SECONDS..=MAX_AGE_SECONDS).contains(&age)
    }

    fn valid_engine(value: &str) -> bool {
        let Some(version) = value.strip_prefix(crate::file_verification::SCANNER_PREFIX) else {
            return false;
        };
        let core = match version.split_once(['-', '+']) {
            Some((core, suffix))
                if !suffix.is_empty()
                    && suffix
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-')) =>
            {
                core
            }
            Some(_) => return false,
            None => version,
        };
        let mut parts = core.split('.');
        (0..3).all(|_| {
            parts
                .next()
                .is_some_and(|part| !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit()))
        }) && parts.next().is_none()
    }

    fn valid_revision(value: &str) -> bool {
        !value.is_empty()
            && value.as_bytes()[0] != b'0'
            && value.bytes().all(|byte| byte.is_ascii_digit())
    }

    fn signature_seconds(value: &str) -> Option<i64> {
        if value.len() != 24
            || !value.is_ascii()
            || !matches!(
                &value[..3],
                "Mon" | "Tue" | "Wed" | "Thu" | "Fri" | "Sat" | "Sun"
            )
        {
            return None;
        }
        for (pos, byte) in value.bytes().enumerate().skip(3) {
            let valid = match pos {
                3 | 7 | 10 | 19 => byte == b' ',
                4..=6 => true, // month checked below
                8 => byte == b' ' || byte.is_ascii_digit(),
                13 | 16 => byte == b':',
                _ => byte.is_ascii_digit(),
            };
            if !valid {
                return None;
            }
        }
        let month = match &value[4..7] {
            "Jan" => Month::January,
            "Feb" => Month::February,
            "Mar" => Month::March,
            "Apr" => Month::April,
            "May" => Month::May,
            "Jun" => Month::June,
            "Jul" => Month::July,
            "Aug" => Month::August,
            "Sep" => Month::September,
            "Oct" => Month::October,
            "Nov" => Month::November,
            "Dec" => Month::December,
            _ => return None,
        };
        let date = Date::from_calendar_date(
            value[20..24].parse().ok()?,
            month,
            value[8..10].trim_start().parse().ok()?,
        )
        .ok()?;
        let time = date
            .with_hms(
                value[11..13].parse().ok()?,
                value[14..16].parse().ok()?,
                value[17..19].parse().ok()?,
            )
            .ok()?;
        Some(time.assume_utc().unix_timestamp())
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn signature_freshness_is_bounded_in_both_directions() {
            let version = "ClamAV 1.4.3/12345/Thu Jan  1 00:00:00 1970";
            assert!(valid_at(version, 0));
            assert!(valid_at(version, MAX_AGE_SECONDS));
            assert!(!valid_at(version, MAX_AGE_SECONDS + 1));
            assert!(valid_at(version, -MAX_FUTURE_SECONDS));
            assert!(!valid_at(version, -MAX_FUTURE_SECONDS - 1));
            for invalid in [
                version.replace("Jan  1", "Feb 31"),
                version.replace("12345", "0"),
                version.replace("00:00:00", "24:00:00"),
                format!("{version}/extra"),
            ] {
                assert!(!valid_at(&invalid, 0));
            }
        }
    }
}
mod upload_input;
mod upload_mode {
    use crate::upload_policy::ArchiveFormat;

    /// Shared by request admission and reservation. Only a bare URL permits
    /// general documents, even when the reservation worker is called directly.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub(super) enum UploadMode {
        General,
        AcademyMaterial,
        AcademyStudentExam,
        AcademyAnswerKey,
        AcademyCourseChat,
        AcademyAttendance,
        CourseSubmission,
        ExamSubmission,
        AssignmentSubmission,
        ScormPackage,
        H5PPackage,
        PortfolioEvidence,
        ExpenseReceipt,
    }
    impl UploadMode {
        pub(super) fn parse(query: &str) -> Option<Self> {
            Some(match query {
                "" => Self::General,
                "?mode=academy-material" => Self::AcademyMaterial,
                "?mode=academy-student-exam" => Self::AcademyStudentExam,
                "?mode=academy-answer-key" => Self::AcademyAnswerKey,
                "?mode=academy-course-chat" => Self::AcademyCourseChat,
                "?mode=academy-attendance" => Self::AcademyAttendance,
                "?mode=course-submission" => Self::CourseSubmission,
                "?mode=exam-submission" => Self::ExamSubmission,
                "?mode=assignment-submission" => Self::AssignmentSubmission,
                "?mode=scorm-package" => Self::ScormPackage,
                "?mode=h5p-package" => Self::H5PPackage,
                "?mode=portfolio-evidence" => Self::PortfolioEvidence,
                "?mode=expense-receipt" => Self::ExpenseReceipt,
                _ => return None,
            })
        }
        pub(super) fn target(self) -> Option<&'static str> {
            match self {
                UploadMode::AcademyMaterial
                | UploadMode::AcademyStudentExam
                | UploadMode::AcademyAnswerKey => Some("academy_course_id"),
                UploadMode::AcademyCourseChat => Some("academy_room_id"),
                UploadMode::AcademyAttendance => Some("academy_session_id"),
                UploadMode::CourseSubmission
                | UploadMode::ExamSubmission
                | UploadMode::AssignmentSubmission => Some("course_run_id"),
                UploadMode::ScormPackage => Some("scorm_course_id"),
                UploadMode::H5PPackage => Some("h5p_course_id"),
                UploadMode::General
                | UploadMode::PortfolioEvidence
                | UploadMode::ExpenseReceipt => None,
            }
        }
        pub(super) fn archive(self) -> Option<ArchiveFormat> {
            match self {
                UploadMode::ScormPackage => Some(ArchiveFormat::Scorm),
                UploadMode::H5PPackage => Some(ArchiveFormat::H5p),
                _ => None,
            }
        }
    }
}
pub use academy_asset_input::academy_asset_input;
pub use academy_public_asset::academy_public_asset;
pub(super) use academy_public_asset::academy_public_asset_value;
pub use document_download::DownloadPlan;
pub use document_input::{document_input, document_input_value};
pub use file_request::{file_download_request, file_request, multipart_limits};
pub use pdf::{PdfError, render_pdf, render_pdf_bytes, render_pdf_value};
pub use scanner_receipt::{scanner_receipt, scanner_version_valid};
pub use upload_input::{upload_input, upload_input_parts};

/// The Edge process passes only deployment settings, never request fields.
/// No host is returned: the transport must use its own configured address.
pub fn scanner_policy(body: &[u8]) -> Value {
    use crate::file_verification::{ScannerConfiguration, scanner_target};
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Settings {
        mode: Option<String>,
        hostname: Option<String>,
        port: Option<String>,
    }
    let Ok(input) = serde_json::from_slice::<Settings>(body) else {
        return Value::Null;
    };
    match scanner_target(ScannerConfiguration {
        mode: input.mode.as_deref(),
        hostname: input.hostname.as_deref(),
        port: input.port.as_deref(),
    }) {
        Ok(None) => json!({"format":FILE_VALIDATION_RECEIPT}),
        Ok(Some((_, port))) => json!({"port":port}),
        Err(()) => Value::Null,
    }
}

/// Validate a client avatar with a bounded standard-base64 input. This pure
/// projection intentionally does not acquire a database connection.
pub fn validate_avatar(body: &[u8]) -> Value {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        base64: String,
        max_exclusive: usize,
    }
    const LIMIT: usize = 2 * 1024 * 1024 + 1;
    let Ok(input) = serde_json::from_slice::<Input>(body) else {
        return Value::Null;
    };
    if !(58..=LIMIT).contains(&input.max_exclusive)
        || input.base64.len() > (input.max_exclusive - 1).div_ceil(3) * 4
    {
        return Value::Null;
    }
    // STANDARD requires canonical padding and rejects nonzero trailing bits.
    let Ok(bytes) = STANDARD.decode(input.base64) else {
        return Value::Null;
    };
    validate_avatar_bytes(&bytes, input.max_exclusive)
        .map(|(width, height)| json!({"width": width, "height": height}))
        .unwrap_or(Value::Null)
}

/// Direct native callers already hold the bytes. Only the IPC boundary
/// serializes dimensions into JSON.
pub fn validate_avatar_bytes(bytes: &[u8], max_exclusive: usize) -> Option<(u32, u32)> {
    if !(58..=2 * 1024 * 1024 + 1).contains(&max_exclusive) {
        return None;
    }
    super::png::validate(bytes, max_exclusive)
}

pub const FILE_WORKER_ROUTES: &[&str] = &[
    "/rest/v1/rpc/deletion_upload_begin",
    "/rest/v1/rpc/deletion_upload_end",
    "/rest/v1/rpc/start_document_upload_scan",
    "/rest/v1/rpc/complete_document_upload",
    "/rest/v1/rpc/record_document_upload_scan_failure",
    "/rest/v1/rpc/file_evidence_metadata",
    "/rest/v1/rpc/record_evidence_download",
    "/rest/v1/rpc/record_document_download",
    "/rest/v1/rpc/record_job_source_download",
    "/rest/v1/rpc/record_admin_file_download",
    "/rest/v1/rpc/learning_file_storage_path",
    "/rest/v1/rpc/course_submission_storage_path",
    "/rest/v1/rpc/wiki_attachment_storage_path",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerError {
    Denied,
    BadRequest,
    Superseded,
    StateChanged,
    Unavailable,
}
impl WorkerError {
    pub fn code(self) -> &'static str {
        match self {
            Self::Denied => "42501",
            Self::BadRequest => "22023",
            Self::Superseded => "PT409",
            Self::StateChanged => "55000",
            Self::Unavailable => "58000",
        }
    }
}
impl From<sqlx::Error> for WorkerError {
    fn from(error: sqlx::Error) -> Self {
        match error.as_database_error().and_then(|e| e.code()).as_deref() {
            Some("42501") => Self::Denied,
            Some("22023" | "22P02" | "23514") => Self::BadRequest,
            Some("PT409") => Self::Superseded,
            Some("55000") => Self::StateChanged,
            _ => Self::Unavailable,
        }
    }
}
type Result<T> = std::result::Result<T, WorkerError>;
use WorkerError::{
    BadRequest as BAD, Denied as DENIED, StateChanged as STATE, Superseded as STALE,
};

const DELETION_LOCK: &str = "permanent-deletion";

/// Native requests borrow server-constructed fields. The private socket must
/// deserialize straight into the target type so duplicate keys are rejected.
pub enum FileInput<'a> {
    Wire(&'a [u8]),
    Native(&'a Value),
}
impl FileInput<'_> {
    pub(super) fn object<T: DeserializeOwned>(self) -> Option<T> {
        match self {
            Self::Wire(bytes) => super::arguments(bytes),
            Self::Native(value) if value.is_object() => T::deserialize(value).ok(),
            _ => None,
        }
    }

    fn parse<T: DeserializeOwned>(self) -> Result<T> {
        match self {
            Self::Wire(bytes) => input(bytes),
            Self::Native(value) => T::deserialize(value).map_err(|_| BAD),
        }
    }
}

pub async fn execute(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    path: &str,
    body: FileInput<'_>,
) -> Result<Value> {
    let route = path.strip_prefix("/rest/v1/rpc/").unwrap_or(path);
    let db = &mut **tx;
    if !FILE_WORKER_ROUTES
        .iter()
        .any(|path| path.strip_prefix("/rest/v1/rpc/") == Some(route))
    {
        return Err(DENIED);
    }
    // Pin the request only for a verified service role, in one round trip.
    worker_context!(&mut *db,
        "file_worker_installation" => id(installation)?,
        "file_worker_route" => route,
    )
    .await?
    .ok_or(DENIED)?;
    let licence::Licence {
        edition,
        active,
        readable,
    } = licence::load(db).await?;
    match route {
        "deletion_upload_begin" => lifecycle::begin(db, body.parse()?).await,
        "deletion_upload_end" => lifecycle::end(db, body.parse()?).await,
        "start_document_upload_scan" => {
            lifecycle::scan(db, body.parse()?, lifecycle::Scan::Start, &edition, active).await
        }
        "complete_document_upload" => {
            let p: Completion = body.parse()?;
            lifecycle::scan(
                db,
                p.target,
                lifecycle::Scan::Clean(&p.p_sha256, &p.p_scanner_version),
                &edition,
                active,
            )
            .await
        }
        "record_document_upload_scan_failure" => {
            let p: Failure = body.parse()?;
            let scan = match (
                p.p_outcome.as_str(),
                p.p_sha256.as_deref(),
                p.p_scanner_version.as_deref(),
            ) {
                ("scan_error", None, None) => lifecycle::Scan::Error,
                ("rejected", Some(sha), Some(scanner)) => lifecycle::Scan::Rejected(sha, scanner),
                _ => return Err(BAD),
            };
            lifecycle::scan(db, p.target, scan, &edition, active).await
        }
        "file_evidence_metadata" | "record_evidence_download" => {
            evidence::execute(
                db,
                body.parse()?,
                route == "record_evidence_download",
                readable,
            )
            .await
        }
        "record_document_download" => paths::document_download(db, body.parse()?).await,
        "record_job_source_download" => paths::source_download(db, body.parse()?).await,
        "record_admin_file_download" => paths::audit(db, body.parse()?).await,
        "learning_file_storage_path" => paths::learning(db, body.parse()?, readable).await,
        "course_submission_storage_path" => paths::submission(db, body.parse()?, readable).await,
        "wiki_attachment_storage_path" => paths::wiki(db, body.parse()?).await,
        _ => Err(DENIED),
    }
}
fn input<T: DeserializeOwned>(body: &[u8]) -> Result<T> {
    serde_json::from_slice(body).map_err(|_| BAD)
}

#[derive(Deserialize)]
struct Completion {
    #[serde(flatten)]
    target: lifecycle::LeaseTarget,
    p_sha256: String,
    p_scanner_version: String,
}

#[derive(Deserialize)]
struct Failure {
    #[serde(flatten)]
    target: lifecycle::LeaseTarget,
    p_outcome: String,
    p_sha256: Option<String>,
    p_scanner_version: Option<String>,
}

fn id(value: &str) -> Result<String> {
    parse_uuid_bytes(value).map_err(|_| BAD)?;
    Ok(value.to_ascii_lowercase())
}

pub(super) use crate::upload_policy::canonical_sha256 as digest;

/// Receipt length is a property of the upload channel. Neither academy
/// nor course submissions use the compact rejection format.
pub(super) enum Verdict {
    Clean,
    Rejected,
    ExtendedRejection,
}

impl Verdict {
    pub(super) fn audit(self, scanner: &str, edition: &str) -> Option<&'static str> {
        let limit = if matches!(self, Self::Rejected) {
            200
        } else {
            1024
        };
        if scanner.contains('\0') || scanner.chars().nth(limit).is_some() {
            return None;
        }
        match self {
            Self::Clean if format_receipt(scanner, edition) => Some("document.format_validated"),
            Self::Clean if scanner.starts_with(SCANNER_PREFIX) => Some("document.scan_clean"),
            Self::Rejected if scanner == SCANNER_PREFIX => None,
            Self::Rejected | Self::ExtendedRejection if scanner.starts_with(SCANNER_PREFIX) => {
                Some("document.scan_rejected")
            }
            _ => None,
        }
    }
}

async fn context(db: &mut PgConnection, key: &'static str, value: &str) -> Result<()> {
    super::context_dao::named(db, key, value).await?;
    Ok(())
}

async fn present(
    db: &mut PgConnection,
    query: crate::invoice_repository::row_dao::Rows,
) -> Result<()> {
    query.optional(db).await?.ok_or(DENIED)?;
    Ok(())
}

// Deletion confirmation records storage fences for all selected versions.
// Pending owner, uploader, job and room removals also fence the exact upload.
async fn fenced(db: &mut PgConnection, id: &str) -> Result<bool> {
    let facts: Option<(bool, bool)> =
        crate::invoice_repository::projection_dao::file_worker_fence_facts_for_document_id(id)
            .record_optional(db)
            .await?;
    Ok(facts.is_none_or(|(operation, storage)| operation || storage))
}
