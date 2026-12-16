//! Reviewed systemd, proxy and operational files for the native binaries.
//! Standalone Compose replaces the mail overlay with the embedded version
//! and retires the transitional Compose override.
const COMMON: &[&str] = &[
    "managed-runtime.conf",
    "luminovia-maintenance.service",
    "luminovia-maintenance.timer",
    "luminovia-publication.service",
    "luminovia-publication.timer",
    "luminovia-alerts.service",
    "luminovia-alerts.timer",
    "luminovia-auth-events.service",
    "luminovia-auth-events.timer",
    "course-start-alerts.md",
    "luminovia-finance.service",
    "luminovia-finance-proxy.service",
    "luminovia-finance-proxy.socket",
    "luminovia-website-enquiry.service",
    "luminovia-website-enquiry.service.d/managed-runtime.conf",
    "luminovia-notices.service",
    "luminovia-notices.timer",
    "luminovia-notices.service.d/managed-runtime.conf",
    "luminovia-push.service",
    "luminovia-push.timer",
    "luminovia-push.service.d/managed-runtime.conf",
    "luminovia-webhook.service",
    "luminovia-webhook.service.d/managed-runtime.conf",
    "luminovia-website-proxy.service",
    "luminovia-website-proxy.socket",
    "luminovia-integration-proxy.service",
    "luminovia-integration-proxy.socket",
    "luminovia-lti-proxy.service",
    "luminovia-lti-proxy.socket",
    "luminovia-worker@launch.service.d/lti.conf",
    "luminovia-login-proxy.service",
    "luminovia-login-proxy.socket",
    "luminovia-invite-http.service",
    "luminovia-invite-http.service.d/creation.conf",
    "luminovia-invite-proxy.service",
    "luminovia-invite-proxy.socket",
    "luminovia-deletions-http.service",
    "luminovia-deletions-proxy.service",
    "luminovia-deletions-proxy.socket",
    "luminovia-worker@entry.service.d/login.conf",
    "luminovia-branding-proxy.service",
    "luminovia-branding-proxy.socket",
    "luminovia-worker@platform.service.d/branding.conf",
    "luminovia-documents-proxy.service",
    "luminovia-documents-proxy.socket",
    "luminovia-worker@files.service.d/documents.conf",
    "luminovia-worker@.service",
    "luminovia-worker@mail.service.d/isolation.conf",
    "luminovia-worker@webhook.service.d/isolation.conf",
    "luminovia-worker@removal.service.d/isolation.conf",
    "luminovia-worker@removal.service.d/account.conf",
    "native-removal-auth.yml",
    "native-database.conf",
    "native-database.md",
    "native-database.py",
    "native-database.yml",
    "native-mail.yml",
    "luminovia-finance.service.d/mail-admin.conf",
];
const TRANSITIONAL: &[&str] = &["native-compose.yml", "native-mail-admin.yml"];

pub(super) fn paths(standalone: bool) -> Vec<String> {
    let extra = if standalone { &[][..] } else { TRANSITIONAL };
    COMMON
        .iter()
        .chain(extra)
        .map(|name| format!("deploy/hostinger/finance/{name}"))
        .collect()
}

/// Resolve a NUL-delimited git ls-tree response against the selected release
/// profile. Output order follows Git, independent of the approved list order.
/// Validate the entire inventory before the packager opens a service file.
pub(super) fn blobs(tree: &str, standalone: bool) -> std::io::Result<Vec<(&str, &str)>> {
    use std::{collections::BTreeSet, io};
    let invalid = || io::Error::other("invalid native service inventory");
    let names = paths(standalone);
    let mut missing: BTreeSet<_> = names.iter().map(String::as_str).collect();
    if missing.is_empty() || missing.len() != names.len() {
        return Err(invalid());
    }
    let mut approved = Vec::with_capacity(names.len());
    for line in tree.strip_suffix('\0').ok_or_else(invalid)?.split('\0') {
        let (oid, path) = line
            .strip_prefix("100644 blob ")
            .and_then(|row| row.split_once('\t'))
            .ok_or_else(invalid)?;
        if oid.len() != 40
            || !oid
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
            || !missing.remove(path)
        {
            return Err(invalid());
        }
        approved.push((path, oid));
    }
    if !missing.is_empty() {
        return Err(invalid());
    }
    Ok(approved)
}

#[cfg(test)]
mod tests {
    use super::*;
    const OID: &str = "abcdef0123456789abcdef0123456789abcdef01";

    fn response(standalone: bool) -> String {
        paths(standalone)
            .into_iter()
            .rev()
            .map(|path| format!("100644 blob {OID}\t{path}\0"))
            .collect()
    }

    #[test]
    fn exact_profile_and_order_are_preserved() {
        for standalone in [false, true] {
            let input = response(standalone);
            let expected = paths(standalone);
            let rows = blobs(&input, standalone).unwrap();
            assert!(
                rows.into_iter()
                    .eq(expected.iter().rev().map(|name| (name.as_str(), OID)))
            );
            assert!(blobs(&input, !standalone).is_err());
        }
    }

    #[test]
    fn incomplete_duplicate_unapproved_and_malformed_trees_fail_closed() {
        let input = response(true);
        let (first, rest) = input.split_once('\0').unwrap();
        for bad in [
            String::new(),
            rest.to_owned(),
            format!("{input}{first}\0"),
            format!("{input}\0"),
            input.trim_end_matches('\0').to_owned(),
            input.replacen("100644", "120000", 1),
            input.replacen("100644", "100755", 1),
            input.replacen("blob", "tree", 1),
            input.replacen(OID, &OID.to_uppercase(), 1),
            input.replacen(OID, &OID[1..], 1),
            input.replacen('\t', " ", 1),
            input.replacen("/finance/", "/private/", 1),
        ] {
            assert!(blobs(&bad, true).is_err());
        }
    }
}
