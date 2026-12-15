use serde_json::{Value, json};

impl super::document_http::Service {
    pub(super) async fn deletion_upload_begin(
        &self,
        document_id: &str,
        version_id: &str,
    ) -> Result<String, (u16, &'static str)> {
        let request = json!({"p_document_id":document_id,"p_version_id":version_id});
        let bytes = serde_json::to_vec(&request).map_err(|_| (503, "deletion_unavailable"))?;
        let value = self
            .worker
            .call("deletion_upload_begin", &bytes)
            .await
            .map_err(|e| worker_error(e))?;
        value
            .as_str()
            .filter(|s| valid_uuid(s))
            .map(str::to_owned)
            .ok_or((503, "deletion_unavailable"))
    }

    pub(super) async fn deletion_upload_end(
        &self,
        lease_id: &str,
    ) -> Result<(), (u16, &'static str)> {
        let bytes = serde_json::to_vec(&json!({"p_lease_id":lease_id}))
            .map_err(|_| (503, "deletion_unavailable"))?;
        self.worker
            .call("deletion_upload_end", &bytes)
            .await
            .map(|_| ())
            .map_err(|e| worker_error(e))
    }

    pub(super) async fn protected_scan(
        &self,
        operation: &str,
        document_id: &str,
        version_id: &str,
        action: &str,
        lease_id: Option<&str>,
        sha256: Option<&str>,
        scanner_version: Option<&str>,
    ) -> Result<String, (u16, &'static str)> {
        if !matches!(
            operation,
            "learning_upload_scan" | "course_submission_scan" | "academy_course_material_scan"
        ) || !matches!(
            action,
            "begin" | "end" | "scan_error" | "rejected" | "clean"
        ) {
            return Err((400, "invalid_request"));
        }
        let request = json!({
            "p_document_id":document_id,"p_version_id":version_id,"p_action":action,
            "p_lease_id":lease_id,"p_sha256":sha256,"p_scanner_version":scanner_version
        });
        let bytes = serde_json::to_vec(&request).map_err(|_| (503, "deletion_unavailable"))?;
        let value = self
            .worker
            .call(operation, &bytes)
            .await
            .map_err(|e| worker_error(e))?;
        value
            .as_str()
            .filter(|s| valid_uuid(s) && lease_id.is_none_or(|lease| lease == *s))
            .map(str::to_owned)
            .ok_or((503, "deletion_unavailable"))
    }

    pub(super) async fn upload_scan_receipt(
        &self,
        operation: &str,
        request: &Value,
    ) -> Result<Value, (u16, &'static str)> {
        let bytes = serde_json::to_vec(request).map_err(|_| (503, "upload_failed"))?;
        self.worker
            .call(operation, &bytes)
            .await
            .map_err(worker_error)
    }
}

fn worker_error(error: &'static str) -> (u16, &'static str) {
    match error {
        "42501" => (403, "access_denied"),
        "PT409" => (409, "version_superseded"),
        _ => (503, "deletion_unavailable"),
    }
}

fn valid_uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}
