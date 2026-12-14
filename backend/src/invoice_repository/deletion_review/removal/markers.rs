//! Confirmation may change only these two fields before execution. Work on
//! copies of already readable rows. Never reconstruct restricted projections.
use super::super::snapshot::digest;
use super::*;
use crate::invoice_repository::canonical::canonical;

fn row(raw: &str) -> Result<Value> {
    let value = serde_json::from_str(raw).map_err(|_| INVALID)?;
    // Digests bind the exact original JSONB bytes. Fail closed if a future
    // field (for example a scaled decimal) cannot be reproduced losslessly.
    if canonical(&value) != raw {
        return Err(CHANGED);
    }
    Ok(value)
}

pub(super) fn original_profile(raw: &str) -> Result<String> {
    let mut value = row(raw)?;
    let active = value.get_mut("active").ok_or(CHANGED)?;
    if active.as_bool() != Some(false) {
        return Err(CHANGED);
    }
    *active = Value::Bool(true);
    Ok(digest(canonical(&value).as_bytes()))
}

pub(super) fn original_document(raw: &str) -> Result<String> {
    let mut value = row(raw)?;
    let stamp = value.get_mut("deleted_at").ok_or(CHANGED)?;
    match stamp {
        Value::Null => Ok(digest(raw.as_bytes())),
        Value::String(_) => {
            *stamp = Value::Null;
            Ok(digest(canonical(&value).as_bytes()))
        }
        _ => Err(CHANGED),
    }
}
