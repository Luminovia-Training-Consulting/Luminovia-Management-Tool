//! Validate the release profile against the switches used to collect files.
//! Only the named booleans cross the isolated build boundary.
use serde_json::Value;
use std::{ffi::OsStr, io};

pub(super) fn validate(
    profile: &OsStr,
    switches: Value,
    delivery: Option<&Value>,
) -> io::Result<()> {
    let invalid = || io::Error::other("invalid native package switches");
    let flags = switches.as_object().ok_or_else(invalid)?;
    let on = |name: &str| flags.get(name).and_then(Value::as_bool).ok_or_else(invalid);
    let storage = on("STORAGE_ONLY")?;
    let native_delivery = on("DELIVERY_ONLY")?;
    let no_edge = on("NO_EDGE")?;
    let compose = on("NATIVE_COMPOSE")?;
    let expected = match (storage, native_delivery, no_edge, compose) {
        (false, false, false, false) => "mixed",
        (true, _, false, false) if delivery.and_then(Value::as_bool) == Some(native_delivery) => {
            "storage-edge"
        }
        (true, true, true, false) => "4",
        (true, true, true, true) => "5",
        _ => return Err(invalid()),
    };
    if profile != expected {
        return Err(io::Error::other(
            "runtime profile disagrees with native package switches",
        ));
    }
    let lti = on("LTI_INGRESS")?;
    let full = on("LTI_FULL_INGRESS")?;
    let documents = on("DOCUMENTS_INGRESS")?;
    let uploads = on("UPLOADS_INGRESS")?;
    let branding = on("BRANDING_INGRESS")?;
    let invite = on("INVITE_INGRESS")?;
    let accounts = on("ACCOUNT_INVITES_INGRESS")?;
    let create = on("ACCOUNT_CREATE_INGRESS")?;
    let entry = on("ENTRY_WORKER")?;
    let delete = on("DELETIONS_INGRESS")?;
    let worker = on("REMOVAL_WORKER")?;
    let removal = on("REMOVAL_ACCOUNT")?;
    if flags.len() != 16 {
        return Err(invalid());
    }
    for (enabled, ready, message) in [
        (
            full,
            lti && storage,
            "Native LTI full ingress requires LTI ingress and storage-only mode.",
        ),
        (
            documents,
            storage,
            "Native documents ingress requires storage-only mode.",
        ),
        (
            branding,
            documents && uploads,
            "Native branding ingress requires documents and uploads.",
        ),
        (
            accounts,
            invite && storage,
            "Native account invitation ingress requires invite ingress and storage-only mode.",
        ),
        (
            create,
            accounts && entry,
            "Native account creation ingress requires account invitation ingress and the entry worker.",
        ),
        (
            delete,
            storage && worker && (removal || compose),
            "Native deletions ingress requires storage-only mode, the removal worker and either native Compose or account support.",
        ),
    ] {
        if enabled && !ready {
            return Err(io::Error::other(message));
        }
    }
    Ok(())
}
