//! Course receipts are shared by the direct, planning and company writers.
//! New receipts use JSONB numeric spelling. Accept early native receipts only
//! for the exact same typed request, including the explicit priced copy bit.
use super::{canonical, jsonb};
use crate::invoice_repository::ReadError;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const MAX_COURSE_JSONB_BYTES: usize = 524_288;

pub(in crate::invoice_repository) struct CourseDigest {
    current: [u8; 32],
    previous: Option<[u8; 32]>,
}

impl CourseDigest {
    pub(in crate::invoice_repository) fn management(
        dest: Option<&str>,
        publish: bool,
        payload: &Value,
        priced_copy: bool,
    ) -> Result<Self, ReadError> {
        Self::new(json!([dest, publish]), payload, priced_copy)
    }

    pub(in crate::invoice_repository) fn company(
        dest: &str,
        payload: &Value,
    ) -> Result<Self, ReadError> {
        Self::new(json!(["company-course-json-v1", dest]), payload, false)
    }

    fn new(prefix: Value, payload: &Value, priced_copy: bool) -> Result<Self, ReadError> {
        let mut prefix = canonical(&prefix);
        if prefix.pop() != Some(']') {
            return Err(ReadError::Invalid);
        }
        let start = Sha256::new()
            .chain_update(prefix.as_bytes())
            .chain_update(b", ");
        let end = if priced_copy { ", true]" } else { "]" };
        let hash = |bytes: &str| -> [u8; 32] {
            start
                .clone()
                .chain_update(bytes.as_bytes())
                .chain_update(end.as_bytes())
                .finalize()
                .into()
        };
        let normalized = jsonb(payload, MAX_COURSE_JSONB_BYTES).ok_or(ReadError::BadRequest)?;
        let original = canonical(payload);
        Ok(Self {
            current: hash(&normalized),
            previous: (original != normalized).then(|| hash(&original)),
        })
    }

    pub(in crate::invoice_repository) fn bytes(&self) -> &[u8] {
        &self.current
    }

    pub(in crate::invoice_repository) fn matches(&self, saved: &[u8]) -> bool {
        self.current.as_slice() == saved
            || self
                .previous
                .as_ref()
                .is_some_and(|old| old.as_slice() == saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn course_digest_accepts_payloads_between_196kib_and_512kib() {
        let mid = json!({ "course": { "syllabus": "a".repeat(220_000) } });
        assert!(CourseDigest::company("org", &mid).is_ok());

        let too_large = json!({ "course": { "syllabus": "a".repeat(MAX_COURSE_JSONB_BYTES) } });
        assert_eq!(
            CourseDigest::company("org", &too_large).err(),
            Some(ReadError::BadRequest)
        );
    }
}
