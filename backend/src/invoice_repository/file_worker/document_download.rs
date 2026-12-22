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
        let mut metadata = json!({"sha256":sha,"filename":filename,"mime":mime,"exactSize":null});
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
