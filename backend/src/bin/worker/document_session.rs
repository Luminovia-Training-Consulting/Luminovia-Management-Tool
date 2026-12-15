//! Caller-scoped site session for the course-document boundary. This client
//! carries only the request bearer and never uses a service-role credential.

use serde_json::{Value, json};

const RPCS: &[&str] = &[
    "portal_access",
    "academy_attendance_upload_status",
    "academy_course_material_status",
    "can_finalize_invoice_upload",
    "course_chat_upload_status",
    "course_h5p_upload_status",
    "course_scorm_upload_status",
    "course_submission_status",
    "expense_receipt_upload_status",
    "learning_portfolio_evidence_upload_status",
    "organisation_contract_upload_status",
    "reserve_academy_answer_key_pdf",
    "reserve_academy_attendance_pdf",
    "reserve_academy_course_chat_file",
    "reserve_academy_course_material",
    "reserve_academy_student_exam_pdf",
    "reserve_course_assignment_submission",
    "reserve_course_chat_document",
    "reserve_course_exam_submission",
    "reserve_course_h5p_package",
    "reserve_course_scorm_package",
    "reserve_course_submission",
    "reserve_document",
    "reserve_expense_receipt",
    "reserve_learning_portfolio_evidence",
    "reserve_message_document",
    "reserve_organisation_contract",
    "profile_avatar",
    "qualification_evidence_access",
    "contract_registration_candidates",
    "organisation_contract_download",
    "course_peer_feedback_attachment",
    "expense_receipt_download",
    "course_scorm_download",
    "course_h5p_download",
    "file_delivery_metadata",
    "job_source_metadata",
    "own_qualification_passport",
    "course_document_access",
    "retained_course_file_access",
    "course_chat_attachment_access",
    "wiki_attachment_access",
    "client_request_document_access",
    "course_submission_access",
    "course_teaching_outline_access",
    "learning_portfolio_evidence_access",
    "assignment_confirmation",
    "finance_statement",
];

impl super::document_http::Service {
    /// Mirrors storage-only `nativePortalActor`: resolve caller access and
    /// actor in one authenticated RPC; do not decode bearer claims locally.
    pub(super) async fn authenticate(&self, token: &str) -> Result<Option<String>, ()> {
        let value = match self
            .rpc(token, "portal_access", &json!({"p_include_actor":true}))
            .await
        {
            Ok(value) => value,
            Err(401 | 403) => return Ok(None),
            Err(_) => return Err(()),
        };
        let actor = match value.as_str() {
            Some(actor) if uuid(actor) => actor,
            _ => return Ok(None),
        };
        Ok(Some(actor.to_ascii_lowercase()))
    }

    pub(super) async fn rpc(&self, token: &str, name: &str, args: &Value) -> Result<Value, u16> {
        if !RPCS.contains(&name) || !args.is_object() {
            return Err(400);
        }
        let mut url = self.root.clone();
        url.set_path(&format!("/backend/rest/v1/rpc/{name}"));
        let finance = matches!(name, "assignment_confirmation" | "finance_statement");
        let limit = if finance && args["p_render_lines"] != true {
            2
        } else {
            4
        };
        let result =
            super::site::post_bounded(&self.client, &url, token, args, limit * 1024 * 1024).await?;
        if finance {
            let sheet = &result["data"];
            let matches = if name == "assignment_confirmation" {
                args["p_claim_id"]
                    .as_str()
                    .is_some_and(|id| sheet["claim_id"] == id.to_ascii_lowercase())
            } else {
                sheet["from"] == args["p_from"]
                    && sheet["until"] == args["p_until"]
                    && sheet["scope"]
                        == if args["p_all"] == true {
                            "management"
                        } else {
                            "own"
                        }
                    && sheet["claims"].is_array()
                    && sheet["totals"].is_array()
            };
            let valid_hash = result["hash"].as_str().is_some_and(|s| {
                s.len() == 64
                    && s.bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            });
            if !matches || sheet["type"] != name || !valid_hash {
                return Err(503);
            }
        }
        Ok(result)
    }
}
pub(super) fn uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}
