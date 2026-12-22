use serde_json::Value;
mod course {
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
}
mod numeric {
    // JSONB renders the numeric value of the transmitted token with its adjusted
    // decimal scale. Moving the decimal point on digits avoids a second f64 round.
    pub(super) fn append(out: &mut String, token: &str) -> Option<()> {
        let unsigned = token.strip_prefix('-').unwrap_or(token);
        let (mantissa, exponent) = match unsigned.split_once(['E', 'e']) {
            Some((mantissa, exponent)) => (mantissa, exponent.parse::<i32>().ok()?),
            None => (unsigned, 0),
        };
        let offset = mantissa.find('.').unwrap_or(mantissa.len());
        let digits = mantissa.replace('.', "");
        let significant = digits.trim_start_matches('0');
        let skipped = digits.len() - significant.len();
        let point = i32::try_from(offset)
            .ok()?
            .checked_add(exponent)?
            .checked_sub(i32::try_from(skipped).ok()?)?;
        let count = i32::try_from(significant.len()).ok()?;
        // Unconstrained PostgreSQL numeric limits. Reject before allocating padding.
        if point > 131_072 || count.checked_sub(point)? > 16_383 {
            return None;
        }
        if token.starts_with('-') && !significant.is_empty() {
            out.push('-');
        }
        if point <= 0 || significant.is_empty() {
            out.push('0');
            if point < 0 || !significant.is_empty() {
                out.push('.');
                out.extend(std::iter::repeat_n('0', (-point) as usize));
                out.push_str(significant);
            }
        } else if point >= count {
            out.push_str(significant);
            out.extend(std::iter::repeat_n('0', (point - count) as usize));
        } else {
            let (integer, fraction) = significant.split_at(point as usize);
            out.push_str(integer);
            out.push('.');
            out.push_str(fraction);
        }
        Some(())
    }
}
pub(super) use course::CourseDigest;

// Keep the original number spelling for previously issued Rust receipts.
pub(super) fn canonical(value: &Value) -> String {
    let mut out = String::new();
    if encode(value, &mut out, None).is_none() {
        panic!("receipt encoding has no size or numeric limit");
    }
    out
}

// Match JSONB text for externally persisted hashes and payload limits.
pub(super) fn jsonb(value: &Value, max_bytes: usize) -> Option<String> {
    let mut out = String::new();
    encode(value, &mut out, Some(max_bytes))?;
    Some(out)
}

fn encode(value: &Value, out: &mut String, jsonb_limit: Option<usize>) -> Option<()> {
    match value {
        Value::Array(values) => {
            out.push('[');
            for (index, v) in values.iter().enumerate() {
                if index != 0 {
                    out.push_str(", ");
                }
                encode(v, out, jsonb_limit)?;
            }
            out.push(']');
        }
        Value::Object(obj) => {
            let mut entries: Vec<_> = obj.iter().collect();
            // JSONB orders keys by byte length, then by UTF-8 bytes.
            entries.sort_unstable_by(|(a, _), (b, _)| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
            out.push('{');
            for (index, (key, v)) in entries.into_iter().enumerate() {
                if index != 0 {
                    out.push_str(", ");
                }
                if jsonb_limit.is_some() && key.contains('\0') {
                    return None;
                }
                out.push_str(&serde_json::to_string(key).ok()?);
                out.push_str(": ");
                encode(v, out, jsonb_limit)?;
            }
            out.push('}');
        }
        Value::Number(n) if jsonb_limit.is_some() => numeric::append(out, &n.to_string())?,
        Value::String(s) if jsonb_limit.is_some() && s.contains('\0') => return None,
        _ => out.push_str(&value.to_string()),
    }
    if jsonb_limit.is_some_and(|limit| out.len() > limit) {
        return None;
    }
    Some(())
}
