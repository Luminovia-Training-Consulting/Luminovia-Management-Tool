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
