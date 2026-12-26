//! Parse the fixed storage gateway both during packaging and at activation.
//! The caller supplies the appropriate route inventory for its build stage.
use std::collections::{BTreeMap, BTreeSet};

pub const BAD: &str = "native route inventory mismatch";

pub fn switches(group: &str) -> Result<&'static [&'static str], &'static str> {
    Ok(match group {
        "rustCalendar" => &["CALENDAR"],
        "rustStorageCourses" => &["STORAGE_ONLY", "NATIVE_ONLY", "FINANCE", "PRICING"],
        "rustBootstrap" | "rustMailFailures" | "rustFinance" => &["FINANCE"],
        "rustXapi" => &["XAPI", "FINANCE"],
        "rustChatRead" => &["CHAT", "FINANCE"],
        "rustChatWrite" => &["CHAT", "FINANCE", "PRICING"],
        "rustPlans" => &["PLANS", "FINANCE", "PRICING"],
        "rustDeletion" => &["DELETION", "FINANCE", "PRICING"],
        "rustMailWriter" => &["MAIL", "FINANCE", "PRICING"],
        "rustPricing" | "rustCourseEditor" | "rustInternalImport" => &["FINANCE", "PRICING"],
        _ => return Err(BAD),
    })
}
fn methods(group: &str) -> Option<&'static str> {
    match group {
        "rustCalendar" => None,
        "rustBootstrap" => Some("GET HEAD POST"),
        "rustMailFailures" => Some("GET"),
        _ => Some("POST"),
    }
}

// The public portal aliases carry no course-editor or import version
// headers. A gated route alone cannot cover the unversioned API.
pub fn posts<'a>(groups: &BTreeMap<&str, BTreeSet<&'a str>>) -> BTreeSet<&'a str> {
    groups
        .iter()
        .filter(|(group, _)| {
            !matches!(**group, "rustInternalImport" | "rustCourseEditor")
                && methods(group)
                    .is_some_and(|list| list.split_whitespace().any(|verb| verb == "POST"))
        })
        .flat_map(|(_, paths)| paths.iter().copied())
        .collect()
}

pub fn prefix(group: &str) -> Result<Vec<String>, &'static str> {
    let expression = switches(group)?
        .iter()
        .map(|name| format!(r#""{{$PORTAL_RUST_{name}:0}}" == "1""#))
        .collect::<Vec<_>>()
        .join(" && ");
    let mut lines = vec![format!("expression `{expression}`")];
    if let Some(methods) = methods(group) {
        lines.push(format!("method {methods}"));
    }
    match group {
        "rustInternalImport" => lines.push("header X-Luminovia-Exchange internal-eur-v1".into()),
        "rustCourseEditor" => lines.push("header X-Luminovia-Editor course-v1".into()),
        _ => {}
    }
    Ok(lines)
}

// The storage profile depends on these blocks being consecutive and
// ahead of the general Supabase proxy, even after future template changes.
const STORAGE_ENTRY: &str = r#"route {
header >Cache-Control "no-store, private"
request_body {
max_size 104873984
}
@invalidStorageProfile {
expression `"{$PORTAL_RUST_STORAGE_ONLY:0}" != "0" && ("{$PORTAL_RUST_STORAGE_ONLY:0}" != "1" || "{$PORTAL_RUST_NATIVE_ONLY:0}" != "1")`
}
respond @invalidStorageProfile 503
@authAdmin path /auth/v1/admin /auth/v1/admin/*
respond @authAdmin 404
@maintenance {
file {
root /srv
try_files maintenance.enabled
}
}
header @maintenance Retry-After "60"
respond @maintenance "Kurze Wartung. Bitte gleich erneut versuchen. / Brief maintenance. Please try again shortly." 503
@strictInvalidRest {
path /rest/v1/*
expression `"{$PORTAL_RUST_NATIVE_ONLY:0}" == "1" && !{http.request.orig_uri}.matches("^/backend/rest/v1/([A-Za-z_][A-Za-z0-9_]*/?|rpc/[a-z_][a-z0-9_]*)([?].*)?$")`
}
respond @strictInvalidRest 404
@strictInvalidCalendar {
path /functions/v1/calendar-feed
expression `"{$PORTAL_RUST_NATIVE_ONLY:0}" == "1" && ({http.request.method} != "GET" || !{http.request.orig_uri}.matches("^/backend/functions/v1/calendar-feed([?].*)?$"))`
}
respond @strictInvalidCalendar 404
@strictBrandMethod {
expression `"{$PORTAL_RUST_NATIVE_ONLY:0}" == "1"`
path /rest/v1/rpc/academy_public_brand_links /rest/v1/rpc/academy_public_branding /rest/v1/rpc/academy_public_logo /rest/v1/rpc/academy_pwa_icon
not method GET HEAD
}
respond @strictBrandMethod 404
@strictSignedBootstrap {
expression `"{$PORTAL_RUST_NATIVE_ONLY:0}" == "1"`
path /rest/v1/rpc/portal_access /rest/v1/rpc/get_my_permissions
}
request_header @strictSignedBootstrap -apikey
@storageRecovery {
expression `"{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && {http.request.orig_uri}.matches("^/backend/functions/v1/human-recovery([?].*)?$")`
path /functions/v1/human-recovery
}
header @storageRecovery Content-Type application/json
header @storageRecovery Cache-Control no-store
respond @storageRecovery `{"error":"email_recovery_required"}` 410
@recoveryIngress {
expression `"{$PORTAL_RUST_STORAGE_ONLY:0}" == "0" && "{$PORTAL_RUST_RECOVERY_INGRESS:0}" == "1" && "{$PORTAL_API_UPSTREAM:api:8000}" == "api:8000" && {http.request.orig_uri}.matches("^/backend/functions/v1/human-recovery([?].*)?$")`
method POST OPTIONS
path /functions/v1/human-recovery
header !Authorization
header !apikey
header !sb-api-key
}
reverse_proxy @recoveryIngress unix//srv/.platform-finance.sock {
header_up -Authorization
header_up -apikey
header_up -Cookie
header_up -Referer
header_up -sb-api-key
header_up X-Real-IP {remote_host}
header_up -CF-Connecting-IP
header_down -X-Request-Id
transport http {
dial_timeout 2s
response_header_timeout 12s
}
}
@nativeAcademyRead {
expression `"{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && {http.request.orig_uri}.matches("^/backend/functions/v1/files[?].*$") && ({query.mode} == "academy-pwa-manifest" || {query.mode} == "academy-pwa-image")`
method GET HEAD
path /functions/v1/files
}
reverse_proxy @nativeAcademyRead unix//srv/.platform-finance.sock {
header_up -Authorization
header_up -Cookie
header_up -Referer
header_up -apikey
header_up -sb-api-key
header_up X-Real-IP {remote_host}
header_up -CF-Connecting-IP
header_down -X-Request-Id
transport http {
dial_timeout 2s
response_header_timeout 12s
}
}
@nativeWebsiteInvalid {
expression `("{$PORTAL_RUST_WEBSITE_INGRESS:0}" != "0" && "{$PORTAL_RUST_WEBSITE_INGRESS:0}" != "1") || ("{$PORTAL_RUST_WEBSITE_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" != "1")`
path /functions/v1/website-enquiries
}
respond @nativeWebsiteInvalid 503
@nativeWebsite {
expression `"{$PORTAL_RUST_WEBSITE_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && {http.request.orig_uri}.matches("^/backend/functions/v1/website-enquiries([?].*)?$")`
path /functions/v1/website-enquiries
}
reverse_proxy @nativeWebsite unix//srv/.website-enquiry.sock {
header_up -Authorization
header_up -apikey
header_up -sb-api-key
header_up -Cookie
header_up -Referer
header_up -Forwarded
header_up -X-Forwarded-For
header_up -X-Forwarded-Host
header_up -X-Forwarded-Proto
header_up -X-Real-IP
header_up -Proxy-Authorization
header_up -X-API-Key
header_up -X-Supabase-Api-Key
header_up -X-Auth-Token
transport http {
dial_timeout 2s
response_header_timeout 18s
}
}
@nativeLoginInvalid {
expression `("{$PORTAL_RUST_LOGIN_INGRESS:0}" != "0" && "{$PORTAL_RUST_LOGIN_INGRESS:0}" != "1") || ("{$PORTAL_RUST_LOGIN_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" != "1")`
path /functions/v1/human-login
}
respond @nativeLoginInvalid 503
@nativeLoginMalformed {
expression `"{$PORTAL_RUST_LOGIN_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && !{http.request.orig_uri}.matches("^/backend/functions/v1/human-login([?].*)?$")`
path /functions/v1/human-login
}
respond @nativeLoginMalformed 404
@nativeLogin {
expression `"{$PORTAL_RUST_LOGIN_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && {http.request.orig_uri}.matches("^/backend/functions/v1/human-login([?].*)?$")`
path /functions/v1/human-login
}
reverse_proxy @nativeLogin unix//srv/.human-login.sock {
header_up -Authorization
header_up -Cookie
header_up -apikey
header_up -sb-api-key
header_up -Forwarded
header_up -X-Forwarded-For
header_up -X-Forwarded-Host
header_up -X-Forwarded-Proto
header_up -X-Real-IP
header_up -Proxy-Authorization
header_up -X-API-Key
header_up -X-Supabase-Api-Key
header_up -X-Auth-Token
transport http {
dial_timeout 2s
response_header_timeout 12s
}
}
@nativeInviteInvalid {
expression `("{$PORTAL_RUST_INVITE_INGRESS:0}" != "0" && "{$PORTAL_RUST_INVITE_INGRESS:0}" != "1") || ("{$PORTAL_RUST_INVITE_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" != "1")`
path /functions/v1/invite-lecturer
}
respond @nativeInviteInvalid 503
@nativeInviteMalformed {
expression `"{$PORTAL_RUST_INVITE_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && !{http.request.orig_uri}.matches("^/backend/functions/v1/invite-lecturer([?].*)?$")`
path /functions/v1/invite-lecturer
}
respond @nativeInviteMalformed 404
@nativeInvite {
expression `"{$PORTAL_RUST_INVITE_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && {http.request.orig_uri}.matches("^/backend/functions/v1/invite-lecturer([?].*)?$")`
path /functions/v1/invite-lecturer
}
reverse_proxy @nativeInvite unix//srv/.invite-lecturer.sock {
header_up -Cookie
header_up -apikey
header_up -sb-api-key
header_up -Forwarded
header_up -X-Forwarded-For
header_up -X-Forwarded-Host
header_up -X-Forwarded-Proto
header_up -X-Real-IP
header_up -Proxy-Authorization
header_up -X-API-Key
header_up -X-Supabase-Api-Key
header_up -X-Auth-Token
transport http {
dial_timeout 2s
response_header_timeout 46s
}
}
@nativeDocumentsInvalid {
expression `("{$PORTAL_RUST_DOCUMENTS_INGRESS:0}" != "0" && "{$PORTAL_RUST_DOCUMENTS_INGRESS:0}" != "1") || ("{$PORTAL_RUST_DOCUMENTS_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" != "1")`
path /functions/v1/course-documents /functions/v1/course-documents/*
}
respond @nativeDocumentsInvalid 503
@nativeDocumentsMalformed {
expression `"{$PORTAL_RUST_DOCUMENTS_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && !{http.request.orig_uri}.matches("^/backend/functions/v1/course-documents([?].*)?$")`
path /functions/v1/course-documents /functions/v1/course-documents/*
}
respond @nativeDocumentsMalformed 404
@nativeDocumentsMethod {
expression `"{$PORTAL_RUST_DOCUMENTS_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && {http.request.method} != "POST" && {http.request.method} != "OPTIONS"`
path /functions/v1/course-documents
}
respond @nativeDocumentsMethod 405
@nativeDocuments {
expression `"{$PORTAL_RUST_DOCUMENTS_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && {http.request.orig_uri}.matches("^/backend/functions/v1/course-documents([?].*)?$")`
method POST OPTIONS
path /functions/v1/course-documents
}
reverse_proxy @nativeDocuments unix//srv/.documents.sock {
header_up -Cookie
header_up -apikey
header_up -sb-api-key
header_up -Forwarded
header_up -X-Forwarded-For
header_up -X-Forwarded-Host
header_up -X-Forwarded-Proto
header_up -X-Real-IP
header_up -Proxy-Authorization
header_up -X-API-Key
header_up -X-Supabase-Api-Key
header_up -X-Auth-Token
transport http {
dial_timeout 2s
response_header_timeout 70s
}
}
@nativeDocumentsDownload {
expression `"{$PORTAL_RUST_DOCUMENTS_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && {http.request.orig_uri}.matches("^/backend/functions/v1/files([?].*)?$")`
method POST
header_regexp Content-Type (?i)^application/json(;.*)?$
path /functions/v1/files
}
reverse_proxy @nativeDocumentsDownload unix//srv/.documents.sock {
header_up -Cookie
header_up -apikey
header_up -sb-api-key
header_up -Forwarded
header_up -X-Forwarded-For
header_up -X-Forwarded-Host
header_up -X-Forwarded-Proto
header_up -X-Real-IP
header_up -Proxy-Authorization
header_up -X-API-Key
header_up -X-Supabase-Api-Key
header_up -X-Auth-Token
transport http {
dial_timeout 2s
response_header_timeout 70s
}
}
@nativeBrandingInvalid {
expression `("{$PORTAL_RUST_BRANDING_INGRESS:0}" != "0" && "{$PORTAL_RUST_BRANDING_INGRESS:0}" != "1") || ("{$PORTAL_RUST_BRANDING_INGRESS:0}" == "1" && !("{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && "{$PORTAL_RUST_DOCUMENTS_INGRESS:0}" == "1" && "{$PORTAL_RUST_UPLOADS_INGRESS:0}" == "1"))`
path /functions/v1/files
}
respond @nativeBrandingInvalid 503
@nativeBranding {
expression `"{$PORTAL_RUST_BRANDING_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && "{$PORTAL_RUST_DOCUMENTS_INGRESS:0}" == "1" && "{$PORTAL_RUST_UPLOADS_INGRESS:0}" == "1" && ({query.mode} == "academy-logo" || {query.mode} == "academy-pwa-icon") && {http.request.orig_uri}.matches("^/backend/functions/v1/files[?].*$")`
method POST
path /functions/v1/files
}
reverse_proxy @nativeBranding unix//srv/.branding.sock {
header_up -Cookie
header_up -apikey
header_up -sb-api-key
header_up -Forwarded
header_up -X-Forwarded-For
header_up -X-Forwarded-Host
header_up -X-Forwarded-Proto
header_up -X-Real-IP
header_up -Proxy-Authorization
header_up -X-API-Key
header_up -X-Supabase-Api-Key
header_up -X-Auth-Token
transport http {
dial_timeout 2s
response_header_timeout 50s
}
}
@nativeFilesPreflight {
expression `"{$PORTAL_RUST_BRANDING_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && "{$PORTAL_RUST_DOCUMENTS_INGRESS:0}" == "1" && "{$PORTAL_RUST_UPLOADS_INGRESS:0}" == "1"`
method OPTIONS
path /functions/v1/files
}
reverse_proxy @nativeFilesPreflight unix//srv/.documents.sock {
header_up -Cookie
header_up -apikey
header_up -sb-api-key
header_up -Forwarded
header_up -X-Forwarded-For
header_up -X-Forwarded-Host
header_up -X-Forwarded-Proto
header_up -X-Real-IP
header_up -Proxy-Authorization
header_up -X-API-Key
header_up -X-Supabase-Api-Key
header_up -X-Auth-Token
transport http {
dial_timeout 2s
response_header_timeout 8s
}
}
@nativeUploadsInvalid {
expression `("{$PORTAL_RUST_UPLOADS_INGRESS:0}" != "0" && "{$PORTAL_RUST_UPLOADS_INGRESS:0}" != "1") || ("{$PORTAL_RUST_UPLOADS_INGRESS:0}" == "1" && ("{$PORTAL_RUST_DOCUMENTS_INGRESS:0}" != "1" || "{$PORTAL_RUST_STORAGE_ONLY:0}" != "1"))`
path /functions/v1/files
}
respond @nativeUploadsInvalid 503
@nativeUploadsModeInvalid {
method POST
header_regexp Content-Type (?i)^multipart/form-data(;.*)?$
expression `"{$PORTAL_RUST_UPLOADS_INGRESS:0}" == "1" && "{$PORTAL_RUST_DOCUMENTS_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && !({query.mode} == "academy-logo" || {query.mode} == "academy-pwa-icon") && !{http.request.orig_uri}.matches("^/backend/functions/v1/files(?:[?]mode=(assignment-submission|course-submission|scorm-package|h5p-package|academy-material|academy-student-exam|academy-course-chat|academy-attendance|academy-answer-key|exam-submission|portfolio-evidence|expense-receipt))?$")`
path /functions/v1/files
}
respond @nativeUploadsModeInvalid 400
@nativeUploads {
expression `"{$PORTAL_RUST_UPLOADS_INGRESS:0}" == "1" && "{$PORTAL_RUST_DOCUMENTS_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && {http.request.orig_uri}.matches("^/backend/functions/v1/files(?:[?]mode=(assignment-submission|course-submission|scorm-package|h5p-package|academy-material|academy-student-exam|academy-course-chat|academy-attendance|academy-answer-key|exam-submission|portfolio-evidence|expense-receipt))?$")`
method POST
header_regexp Content-Type (?i)^multipart/form-data(;.*)?$
path /functions/v1/files
}
reverse_proxy @nativeUploads unix//srv/.documents.sock {
header_up -Cookie
header_up -apikey
header_up -sb-api-key
header_up -Forwarded
header_up -X-Forwarded-For
header_up -X-Forwarded-Host
header_up -X-Forwarded-Proto
header_up -X-Real-IP
header_up -Proxy-Authorization
header_up -X-API-Key
header_up -X-Supabase-Api-Key
header_up -X-Auth-Token
transport http {
dial_timeout 2s
response_header_timeout 220s
}
}
@nativeLtiInvalid {
expression `("{$PORTAL_RUST_LTI_INGRESS:0}" != "0" && "{$PORTAL_RUST_LTI_INGRESS:0}" != "1") || ("{$PORTAL_RUST_LTI_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" != "1")`
path /functions/v1/learning-lti/token /functions/v1/learning-lti/token/* /functions/v1/learning-lti/memberships /functions/v1/learning-lti/memberships/* /functions/v1/learning-lti/ags /functions/v1/learning-lti/ags/*
}
respond @nativeLtiInvalid 503
@nativeLtiMalformed {
expression `"{$PORTAL_RUST_LTI_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && !{http.request.orig_uri}.matches("^/backend/functions/v1/learning-lti/(token|memberships/[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}|ags/[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}/lineitems(?:/[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}(?:/(?:scores|results))?)?)([?].*)?$")`
path /functions/v1/learning-lti/token /functions/v1/learning-lti/token/* /functions/v1/learning-lti/memberships /functions/v1/learning-lti/memberships/* /functions/v1/learning-lti/ags /functions/v1/learning-lti/ags/*
}
respond @nativeLtiMalformed 404
@nativeLti {
expression `"{$PORTAL_RUST_LTI_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && {http.request.orig_uri}.matches("^/backend/functions/v1/learning-lti/(token|memberships/[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}|ags/[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}/lineitems(?:/[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}(?:/(?:scores|results))?)?)([?].*)?$")`
path /functions/v1/learning-lti/token /functions/v1/learning-lti/token/* /functions/v1/learning-lti/memberships /functions/v1/learning-lti/memberships/* /functions/v1/learning-lti/ags /functions/v1/learning-lti/ags/*
}
reverse_proxy @nativeLti unix//srv/.learning-lti.sock {
header_up -Cookie
header_up -Referer
header_up -apikey
header_up -sb-api-key
header_up -Forwarded
header_up -X-Forwarded-For
header_up -X-Forwarded-Host
header_up -X-Forwarded-Proto
header_up -X-Real-IP
header_up -Proxy-Authorization
header_up -X-API-Key
header_up -X-Supabase-Api-Key
header_up -X-Auth-Token
transport http {
dial_timeout 2s
response_header_timeout 25s
}
}
@nativeLtiFullInvalid {
expression `("{$PORTAL_RUST_LTI_FULL_INGRESS:0}" != "0" && "{$PORTAL_RUST_LTI_FULL_INGRESS:0}" != "1") || ("{$PORTAL_RUST_LTI_FULL_INGRESS:0}" == "1" && ("{$PORTAL_RUST_LTI_INGRESS:0}" != "1" || "{$PORTAL_RUST_STORAGE_ONLY:0}" != "1"))`
path /functions/v1/learning-lti /functions/v1/learning-lti/ /functions/v1/learning-lti/jwks /functions/v1/learning-lti/jwks/* /functions/v1/learning-lti/registration /functions/v1/learning-lti/registration/* /functions/v1/learning-lti/deep-link-return /functions/v1/learning-lti/deep-link-return/*
}
respond @nativeLtiFullInvalid 503
@nativeLtiFullMalformed {
expression `"{$PORTAL_RUST_LTI_FULL_INGRESS:0}" == "1" && "{$PORTAL_RUST_LTI_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && !{http.request.orig_uri}.matches("^/backend/functions/v1/learning-lti(/jwks|/registration(/configuration)?|/deep-link-return)?([?].*)?$")`
path /functions/v1/learning-lti /functions/v1/learning-lti/ /functions/v1/learning-lti/jwks /functions/v1/learning-lti/jwks/* /functions/v1/learning-lti/registration /functions/v1/learning-lti/registration/* /functions/v1/learning-lti/deep-link-return /functions/v1/learning-lti/deep-link-return/*
}
respond @nativeLtiFullMalformed 404
@nativeLtiFull {
expression `"{$PORTAL_RUST_LTI_FULL_INGRESS:0}" == "1" && "{$PORTAL_RUST_LTI_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && {http.request.orig_uri}.matches("^/backend/functions/v1/learning-lti(/jwks|/registration(/configuration)?|/deep-link-return)?([?].*)?$")`
path /functions/v1/learning-lti /functions/v1/learning-lti/ /functions/v1/learning-lti/jwks /functions/v1/learning-lti/jwks/* /functions/v1/learning-lti/registration /functions/v1/learning-lti/registration/* /functions/v1/learning-lti/deep-link-return /functions/v1/learning-lti/deep-link-return/*
}
reverse_proxy @nativeLtiFull unix//srv/.learning-lti.sock {
header_up -Cookie
header_up -Referer
header_up -apikey
header_up -sb-api-key
header_up -Forwarded
header_up -X-Forwarded-For
header_up -X-Forwarded-Host
header_up -X-Forwarded-Proto
header_up -X-Real-IP
header_up -Proxy-Authorization
header_up -X-API-Key
header_up -X-Supabase-Api-Key
header_up -X-Auth-Token
transport http {
dial_timeout 2s
response_header_timeout 25s
}
}
@nativeMailAdminInvalid {
expression `("{$PORTAL_RUST_MAIL_ADMIN_INGRESS:0}" != "0" && "{$PORTAL_RUST_MAIL_ADMIN_INGRESS:0}" != "1") || ("{$PORTAL_RUST_MAIL_ADMIN_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" != "1")`
path /functions/v1/mail-admin
}
respond @nativeMailAdminInvalid 503
@nativeMailAdminMalformed {
expression `"{$PORTAL_RUST_MAIL_ADMIN_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && !{http.request.orig_uri}.matches("^/backend/functions/v1/mail-admin([?].*)?$")`
path /functions/v1/mail-admin
}
respond @nativeMailAdminMalformed 404
@nativeMailAdmin {
expression `"{$PORTAL_RUST_MAIL_ADMIN_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && {http.request.orig_uri}.matches("^/backend/functions/v1/mail-admin([?].*)?$")`
path /functions/v1/mail-admin
}
reverse_proxy @nativeMailAdmin unix//srv/.platform-finance.sock {
header_up -Cookie
header_up -apikey
header_up -sb-api-key
header_up -Forwarded
header_up -X-Forwarded-For
header_up -X-Forwarded-Host
header_up -X-Forwarded-Proto
header_up X-Real-IP {remote_host}
header_up -CF-Connecting-IP
header_up -Proxy-Authorization
header_up -X-API-Key
header_up -X-Supabase-Api-Key
header_up -X-Auth-Token
transport http {
dial_timeout 2s
response_header_timeout 95s
}
}
@nativeIntegrationInvalid {
expression `("{$PORTAL_RUST_INTEGRATION_INGRESS:0}" != "0" && "{$PORTAL_RUST_INTEGRATION_INGRESS:0}" != "1") || ("{$PORTAL_RUST_INTEGRATION_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" != "1")`
path /functions/v1/company-integration /functions/v1/company-integration/participation /functions/v1/company-integration/enrolments
}
respond @nativeIntegrationInvalid 503
@nativeIntegrationMalformed {
expression `"{$PORTAL_RUST_INTEGRATION_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && !{http.request.orig_uri}.matches("^/backend/functions/v1/company-integration(/participation|/enrolments)?([?].*)?$")`
path /functions/v1/company-integration /functions/v1/company-integration/participation /functions/v1/company-integration/enrolments
}
respond @nativeIntegrationMalformed 404
@nativeIntegration {
expression `"{$PORTAL_RUST_INTEGRATION_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && {http.request.orig_uri}.matches("^/backend/functions/v1/company-integration(/participation|/enrolments)?([?].*)?$")`
path /functions/v1/company-integration /functions/v1/company-integration/participation /functions/v1/company-integration/enrolments
}
reverse_proxy @nativeIntegration unix//srv/.company-integration.sock {
header_up -Cookie
header_up -Referer
header_up -apikey
header_up -sb-api-key
header_up -Forwarded
header_up -X-Forwarded-For
header_up -X-Forwarded-Host
header_up -X-Forwarded-Proto
header_up -X-Real-IP
header_up -Proxy-Authorization
header_up -X-API-Key
header_up -X-Supabase-Api-Key
header_up -X-Auth-Token
transport http {
dial_timeout 2s
response_header_timeout 12s
}
}
@nativePortalInvalid {
expression `("{$PORTAL_RUST_PORTAL_INGRESS:0}" != "0" && "{$PORTAL_RUST_PORTAL_INGRESS:0}" != "1") || ("{$PORTAL_RUST_PORTAL_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" != "1")`
path /functions/v1/portal-api/*
}
respond @nativePortalInvalid 503
@nativePortalMalformed {
expression `"{$PORTAL_RUST_PORTAL_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && !{http.request.orig_uri}.matches("^/backend/functions/v1/portal-api/(v1/[a-z][a-z0-9_]*|events)([?].*)?$")`
path /functions/v1/portal-api/*
}
respond @nativePortalMalformed 404
@nativePortal {
expression `"{$PORTAL_RUST_PORTAL_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && {http.request.orig_uri}.matches("^/backend/functions/v1/portal-api/v1/[a-z][a-z0-9_]*([?].*)?$")`
path /functions/v1/portal-api/*
}
reverse_proxy @nativePortal unix//srv/.platform-finance.sock {
header_up -Cookie
header_up -Referer
header_up -apikey
header_up -sb-api-key
header_up -Forwarded
header_up -X-Forwarded-For
header_up -X-Forwarded-Host
header_up -X-Forwarded-Proto
header_up X-Real-IP {remote_host}
header_up -CF-Connecting-IP
header_up -Proxy-Authorization
header_up -X-API-Key
header_up -X-Supabase-Api-Key
header_up -X-Auth-Token
transport http {
dial_timeout 2s
response_header_timeout 60s
}
}
@nativePortalEvents {
expression `"{$PORTAL_RUST_PORTAL_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && {http.request.orig_uri}.matches("^/backend/functions/v1/portal-api/events([?].*)?$")`
method GET OPTIONS
path /functions/v1/portal-api/events
}
reverse_proxy @nativePortalEvents unix//srv/.platform-finance.sock {
flush_interval -1
header_up -Cookie
header_up -Referer
header_up -apikey
header_up -sb-api-key
header_up -Forwarded
header_up -X-Forwarded-For
header_up -X-Forwarded-Host
header_up -X-Forwarded-Proto
header_up X-Real-IP {remote_host}
header_up -CF-Connecting-IP
header_up -Proxy-Authorization
header_up -X-API-Key
header_up -X-Supabase-Api-Key
header_up -X-Auth-Token
transport http {
dial_timeout 2s
response_header_timeout 60s
}
}
@nativeAccountInvitesInvalid {
expression `("{$PORTAL_RUST_ACCOUNT_INVITES_INGRESS:0}" != "0" && "{$PORTAL_RUST_ACCOUNT_INVITES_INGRESS:0}" != "1") || ("{$PORTAL_RUST_ACCOUNT_INVITES_INGRESS:0}" == "1" && ("{$PORTAL_RUST_INVITE_INGRESS:0}" != "1" || "{$PORTAL_RUST_STORAGE_ONLY:0}" != "1"))`
path /functions/v1/accounts/v1/invitations /functions/v1/accounts/v1/invitations/* /functions/v1/accounts/v1/company-participant-invitations /functions/v1/accounts/v1/company-participant-invitations/* /functions/v1/accounts/v1/academy/users /functions/v1/accounts/v1/academy/users/* /functions/v1/accounts/v1/academy/company-invitations /functions/v1/accounts/v1/academy/company-invitations/* /functions/v1/accounts/v1/academy/invitations /functions/v1/accounts/v1/academy/invitations/*
}
respond @nativeAccountInvitesInvalid 503
@nativeAccountInvitesMalformed {
expression `"{$PORTAL_RUST_ACCOUNT_INVITES_INGRESS:0}" == "1" && "{$PORTAL_RUST_INVITE_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && !{http.request.orig_uri}.matches("^/backend/functions/v1/accounts/v1/(invitations|invitations/[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}/retry|company-participant-invitations|academy/users|academy/company-invitations|academy/invitations/[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}/retry)([?].*)?$")`
path /functions/v1/accounts/v1/invitations /functions/v1/accounts/v1/invitations/* /functions/v1/accounts/v1/company-participant-invitations /functions/v1/accounts/v1/company-participant-invitations/* /functions/v1/accounts/v1/academy/users /functions/v1/accounts/v1/academy/users/* /functions/v1/accounts/v1/academy/company-invitations /functions/v1/accounts/v1/academy/company-invitations/* /functions/v1/accounts/v1/academy/invitations /functions/v1/accounts/v1/academy/invitations/*
}
respond @nativeAccountInvitesMalformed 404
@nativeAccountInvites {
expression `"{$PORTAL_RUST_ACCOUNT_INVITES_INGRESS:0}" == "1" && "{$PORTAL_RUST_INVITE_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && {http.request.orig_uri}.matches("^/backend/functions/v1/accounts/v1/(invitations|invitations/[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}/retry|company-participant-invitations|academy/users|academy/company-invitations|academy/invitations/[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}/retry)([?].*)?$")`
method POST OPTIONS
path /functions/v1/accounts/v1/invitations /functions/v1/accounts/v1/invitations/* /functions/v1/accounts/v1/company-participant-invitations /functions/v1/accounts/v1/company-participant-invitations/* /functions/v1/accounts/v1/academy/users /functions/v1/accounts/v1/academy/users/* /functions/v1/accounts/v1/academy/company-invitations /functions/v1/accounts/v1/academy/company-invitations/* /functions/v1/accounts/v1/academy/invitations /functions/v1/accounts/v1/academy/invitations/*
}
reverse_proxy @nativeAccountInvites unix//srv/.invite-lecturer.sock {
header_up -Cookie
header_up -Referer
header_up -apikey
header_up -sb-api-key
header_up -Forwarded
header_up -X-Forwarded-For
header_up -X-Forwarded-Host
header_up -X-Forwarded-Proto
header_up -X-Real-IP
header_up -Proxy-Authorization
header_up -X-API-Key
header_up -X-Supabase-Api-Key
header_up -X-Auth-Token
transport http {
dial_timeout 2s
response_header_timeout 65s
}
}
@nativeAccountCreateInvalid {
expression `("{$PORTAL_RUST_ACCOUNT_CREATE_INGRESS:0}" != "0" && "{$PORTAL_RUST_ACCOUNT_CREATE_INGRESS:0}" != "1") || ("{$PORTAL_RUST_ACCOUNT_CREATE_INGRESS:0}" == "1" && ("{$PORTAL_RUST_ACCOUNT_INVITES_INGRESS:0}" != "1" || "{$PORTAL_RUST_INVITE_INGRESS:0}" != "1" || "{$PORTAL_RUST_STORAGE_ONLY:0}" != "1"))`
path /functions/v1/accounts/v1/users
method POST
}
respond @nativeAccountCreateInvalid 503
@nativeAccountCreatePreflightInvalid {
expression `("{$PORTAL_RUST_ACCOUNT_CREATE_INGRESS:0}" != "0" && "{$PORTAL_RUST_ACCOUNT_CREATE_INGRESS:0}" != "1") || ("{$PORTAL_RUST_ACCOUNT_CREATE_INGRESS:0}" == "1" && ("{$PORTAL_RUST_ACCOUNT_INVITES_INGRESS:0}" != "1" || "{$PORTAL_RUST_INVITE_INGRESS:0}" != "1" || "{$PORTAL_RUST_STORAGE_ONLY:0}" != "1"))`
path /functions/v1/accounts/v1/users
method OPTIONS
header Access-Control-Request-Method POST
}
respond @nativeAccountCreatePreflightInvalid 503
@nativeAccountCreate {
expression `"{$PORTAL_RUST_ACCOUNT_CREATE_INGRESS:0}" == "1" && "{$PORTAL_RUST_ACCOUNT_INVITES_INGRESS:0}" == "1" && "{$PORTAL_RUST_INVITE_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && {http.request.orig_uri}.matches("^/backend/functions/v1/accounts/v1/users([?].*)?$")`
method POST
path /functions/v1/accounts/v1/users
}
@nativeAccountCreatePreflight {
expression `"{$PORTAL_RUST_ACCOUNT_CREATE_INGRESS:0}" == "1" && "{$PORTAL_RUST_ACCOUNT_INVITES_INGRESS:0}" == "1" && "{$PORTAL_RUST_INVITE_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && {http.request.orig_uri}.matches("^/backend/functions/v1/accounts/v1/users([?].*)?$")`
method OPTIONS
header Access-Control-Request-Method POST
path /functions/v1/accounts/v1/users
}
reverse_proxy @nativeAccountCreate unix//srv/.invite-lecturer.sock {
header_up -Cookie
header_up -Referer
header_up -apikey
header_up -sb-api-key
header_up -Forwarded
header_up -X-Forwarded-For
header_up -X-Forwarded-Host
header_up -X-Forwarded-Proto
header_up -X-Real-IP
header_up -Proxy-Authorization
header_up -X-API-Key
header_up -X-Supabase-Api-Key
header_up -X-Auth-Token
transport http {
dial_timeout 2s
response_header_timeout 65s
}
}
reverse_proxy @nativeAccountCreatePreflight unix//srv/.invite-lecturer.sock {
header_up -Cookie
header_up -Referer
header_up -apikey
header_up -sb-api-key
header_up -Forwarded
header_up -X-Forwarded-For
header_up -X-Forwarded-Host
header_up -X-Forwarded-Proto
header_up -X-Real-IP
header_up -Proxy-Authorization
header_up -X-API-Key
header_up -X-Supabase-Api-Key
header_up -X-Auth-Token
transport http {
dial_timeout 2s
response_header_timeout 65s
}
}
@nativeDeletionsInvalid {
expression `("{$PORTAL_RUST_DELETIONS_INGRESS:0}" != "0" && "{$PORTAL_RUST_DELETIONS_INGRESS:0}" != "1") || ("{$PORTAL_RUST_DELETIONS_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" != "1")`
path /functions/v1/accounts/v1/deletions /functions/v1/accounts/v1/deletions/*
}
respond @nativeDeletionsInvalid 503
@nativeDeletionsMalformed {
expression `"{$PORTAL_RUST_DELETIONS_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && !{http.request.orig_uri}.matches("^/backend/functions/v1/accounts/v1/deletions/(access|operations|resources|preview|confirm|operations/[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12})([?].*)?$")`
path /functions/v1/accounts/v1/deletions /functions/v1/accounts/v1/deletions/*
}
respond @nativeDeletionsMalformed 404
@nativeDeletionsMethod {
expression `"{$PORTAL_RUST_DELETIONS_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && {http.request.method} != "GET" && {http.request.method} != "POST" && {http.request.method} != "DELETE" && {http.request.method} != "OPTIONS"`
path /functions/v1/accounts/v1/deletions /functions/v1/accounts/v1/deletions/*
}
respond @nativeDeletionsMethod 405
@nativeDeletions {
expression `"{$PORTAL_RUST_DELETIONS_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && {http.request.orig_uri}.matches("^/backend/functions/v1/accounts/v1/deletions/(access|operations|resources|preview|confirm|operations/[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12})([?].*)?$")`
method GET POST DELETE OPTIONS
path /functions/v1/accounts/v1/deletions /functions/v1/accounts/v1/deletions/*
}
reverse_proxy @nativeDeletions unix//srv/.deletions.sock {
header_up -Cookie
header_up -Referer
header_up -apikey
header_up -sb-api-key
header_up -Forwarded
header_up -X-Forwarded-For
header_up -X-Forwarded-Host
header_up -X-Forwarded-Proto
header_up -X-Real-IP
header_up -Proxy-Authorization
header_up -X-API-Key
header_up -X-Supabase-Api-Key
header_up -X-Auth-Token
transport http {
dial_timeout 2s
response_header_timeout 55s
}
}
@nativeAccountOpenApi {
expression `"{$PORTAL_RUST_PORTAL_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && {http.request.orig_uri}.matches("^/backend/functions/v1/accounts/openapi[.]json([?].*)?$")`
method GET OPTIONS
path /functions/v1/accounts/openapi.json
}
reverse_proxy @nativeAccountOpenApi unix//srv/.platform-finance.sock {
header_up -Cookie
header_up -Referer
header_up -apikey
header_up -sb-api-key
header_up -Forwarded
header_up -X-Forwarded-For
header_up -X-Forwarded-Host
header_up -X-Forwarded-Proto
header_up X-Real-IP {remote_host}
header_up -CF-Connecting-IP
header_up -Proxy-Authorization
header_up -X-API-Key
header_up -X-Supabase-Api-Key
header_up -X-Auth-Token
transport http {
dial_timeout 2s
response_header_timeout 12s
}
}
@nativeAccountUser {
expression `"{$PORTAL_RUST_PORTAL_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && {http.request.orig_uri}.matches("^/backend/functions/v1/accounts/v1/(me|roles|sessions/current|users|users/[0-9a-fA-F-]+/(roles|status|organisations/[0-9a-fA-F-]+))([?].*)?$")`
method GET PATCH PUT DELETE OPTIONS
path /functions/v1/accounts/v1/*
}
reverse_proxy @nativeAccountUser unix//srv/.platform-finance.sock {
header_up -Cookie
header_up -Referer
header_up -apikey
header_up -sb-api-key
header_up -Forwarded
header_up -X-Forwarded-For
header_up -X-Forwarded-Host
header_up -X-Forwarded-Proto
header_up X-Real-IP {remote_host}
header_up -CF-Connecting-IP
header_up -Proxy-Authorization
header_up -X-API-Key
header_up -X-Supabase-Api-Key
header_up -X-Auth-Token
transport http {
dial_timeout 2s
response_header_timeout 12s
}
}"#;

const ACADEMY_OVERLAY: &str = r#"(academy_pwa_asset) {
route {
vars academy_pwa_static_fallback true
header >Cache-Control "no-cache, no-store, must-revalidate"
@academyPwaMaintenance file {
root /srv
try_files /maintenance.enabled
}
file_server @academyPwaMaintenance {
root /srv/current
}
@nativeAcademyOverlay expression `"{$PORTAL_RUST_STORAGE_ONLY:0}" == "1"`
reverse_proxy @nativeAcademyOverlay unix//srv/.platform-finance.sock {
header_up -apikey
header_up -sb-api-key
header_up X-Real-IP {remote_host}
header_up -CF-Connecting-IP
header_down -X-Request-Id
transport http {
dial_timeout 2s
response_header_timeout 12s
}
rewrite {args[0]}
header_up -Cookie
header_up -Authorization
header_up -Referer
header_up -If-None-Match
header_up -If-Modified-Since
@packageFallback status 404 429 5xx
handle_response @packageFallback {
file_server {
root /srv/current
}
}
}
reverse_proxy {$PORTAL_API_UPSTREAM:api:8000} {
rewrite {args[0]}
header_up -Cookie
header_up -Authorization
header_up -Referer
header_up -If-None-Match
header_up -If-Modified-Since
@packageFallback status 404 429 5xx
handle_response @packageFallback {
file_server {
root /srv/current
}
}
}
}
}"#;

const STORAGE_BOUNDARY: &str = r#"expression `"{$PORTAL_RUST_NATIVE_ONLY:0}" == "1"`
path /rest/v1/rpc /rest/v1/rpc/* /functions/v1/calendar-feed /functions/v1/calendar-feed/* /storage/v1/bucket /storage/v1/bucket/*
}
respond @strictUnavailable 404
@noEdgeFunctions {
expression `"{$PORTAL_RUST_NO_EDGE:0}" == "1"`
path /functions/v1 /functions/v1/*
}
respond @noEdgeFunctions 404
@storageMutation {
expression `"{$PORTAL_RUST_STORAGE_ONLY:0}" == "1"`
path /rest/v1/*
not method GET HEAD
}
respond @storageMutation 405
@strictTable {
expression `"{$PORTAL_RUST_NATIVE_ONLY:0}" == "1"`
path /rest/v1/*
}
request_header @strictTable -Cookie
@publicApi path /auth/v1/* /rest/v1/* /realtime/v1/* /storage/v1/* /functions/v1/*
reverse_proxy @publicApi {$PORTAL_API_UPSTREAM:api:8000} {
header_up -Referer
transport http {
dial_timeout 5s
response_header_timeout 150s
}
}
respond 404
}
}"#;

/// The release and the operator reference use the same fixed matcher
/// definitions. A rejection matcher alone is not a native replacement.
/// Inspect the pinned template only, never arbitrary host configuration.
pub fn function_routes(
    groups: &BTreeMap<&str, BTreeSet<&str>>,
) -> Result<BTreeMap<&'static str, BTreeSet<&'static str>>, &'static str> {
    let mut routes = BTreeMap::<_, BTreeSet<_>>::new();
    if !groups
        .get("rustCalendar")
        .is_some_and(|paths| paths.len() == 1 && paths.contains("/functions/v1/calendar-feed"))
        || !STORAGE_ENTRY
            .contains("respond @storageRecovery `{\"error\":\"email_recovery_required\"}` 410")
    {
        return Err(BAD);
    }
    routes.insert("calendar-feed", BTreeSet::from(["rustCalendar"]));
    routes.insert("human-recovery", BTreeSet::from(["storageRecovery"]));
    for proxy in STORAGE_ENTRY
        .lines()
        .filter(|line| line.starts_with("reverse_proxy @native"))
    {
        let (matcher, socket) = proxy
            .strip_prefix("reverse_proxy @")
            .and_then(|v| v.split_once(" unix//srv/."))
            .ok_or(BAD)?;
        if !socket.ends_with(".sock {") {
            return Err(BAD);
        }
        let marker = format!("@{matcher} {{\n");
        let (before, block) = STORAGE_ENTRY.split_once(&marker).ok_or(BAD)?;
        let (block, tail) = block.split_once("\n}\n").ok_or(BAD)?;
        if before.contains(proxy) || !tail.lines().any(|line| line == proxy) {
            return Err(BAD);
        }
        let paths = block
            .lines()
            .find_map(|line| line.strip_prefix("path "))
            .ok_or(BAD)?;
        let mut names = paths.split_whitespace().map(|path| {
            path.strip_prefix("/functions/v1/")
                .and_then(|path| path.split('/').next())
                .filter(|name| !name.is_empty())
        });
        let name = names.next().flatten().ok_or(BAD)?;
        if names.any(|other| other != Some(name))
            || !routes.entry(name).or_default().insert(matcher)
        {
            return Err(BAD);
        }
    }
    Ok(routes)
}

fn response_header_timeout(group: &str) -> &'static str {
    match group {
        "rustInternalImport" | "rustStorageCourses" | "rustPlans" | "rustPricing"
        | "rustFinance" | "rustChatRead" => "response_header_timeout 45s",
        _ => "response_header_timeout 12s",
    }
}

pub fn parse(raw: &str) -> Result<BTreeMap<&str, BTreeSet<&str>>, &'static str> {
    if raw.len() > 512 * 1024 {
        return Err(BAD);
    }
    let mut groups = BTreeMap::new();
    let mut lines = raw
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'));
    let mut overlay = false;
    let mut managed = false;
    let mut closed = false;
    while let Some(line) = lines.next() {
        if line == "(academy_pwa_asset) {" {
            if overlay
                || managed
                || !ACADEMY_OVERLAY
                    .lines()
                    .skip(1)
                    .all(|part| lines.next() == Some(part))
            {
                return Err(BAD);
            }
            overlay = true;
            continue;
        }
        if line == "handle_path /backend/* {" {
            if !overlay
                || managed
                || closed
                || !STORAGE_ENTRY.lines().all(|part| lines.next() == Some(part))
            {
                return Err(BAD);
            }
            managed = true;
            continue;
        }
        if line == "@strictUnavailable {" {
            if !managed
                || closed
                || !STORAGE_BOUNDARY
                    .lines()
                    .all(|part| lines.next() == Some(part))
            {
                return Err(BAD);
            }
            closed = true;
            managed = false;
            continue;
        }
        if !managed {
            if line.starts_with("@rust")
                || line.starts_with("@storageMutation")
                || line.contains("@recoveryIngress")
                || line.contains("@nativeAcademy")
                || line.contains("@nativeWebsite")
                || line.contains("@nativeIntegration")
                || line.contains("@nativeLogin")
                || line.contains("@nativeInvite")
                || line.contains("@nativeDocuments")
                || line.contains("@nativeUploads")
                || line.contains("@nativeBranding")
                || line.contains("@nativeFilesPreflight")
                || line.contains("@nativeLti")
                || line.contains("@nativeMailAdmin")
                || line.contains("@nativePortal")
                || line.contains("@nativeDeletions")
                || line.contains("@nativeAccountCreate")
                || line.contains("@nativeAccountOpenApi")
                || line.contains("@nativeAccountUser")
                || line.contains("@nativeAccountInvites")
                || line.contains("@storageRecovery")
                || line.contains("@publicApi")
            {
                return Err(BAD);
            }
            continue;
        }
        let group = line
            .strip_prefix('@')
            .and_then(|v| v.strip_suffix(" {"))
            .ok_or(BAD)?;
        let mut paths = BTreeSet::new();
        for part in prefix(group)? {
            if lines.next() != Some(part.as_str()) {
                return Err(BAD);
            }
        }
        let entries = lines
            .next()
            .and_then(|v| v.strip_prefix("path "))
            .ok_or(BAD)?;
        for endpoint in entries.split_whitespace() {
            if !paths.insert(endpoint) {
                return Err(BAD);
            }
        }
        let proxy = format!("reverse_proxy @{group} unix//srv/.platform-finance.sock {{");
        if paths.is_empty()
            || groups.insert(group, paths).is_some()
            || lines.next() != Some("}")
            || lines.next() != Some(proxy.as_str())
        {
            return Err(BAD);
        }
        if group == "rustCalendar" && lines.next() != Some("header_up -Authorization") {
            return Err(BAD);
        }
        if lines.next() != Some("header_up -Cookie")
            || lines.next() != Some("header_up -Referer")
            || (group != "rustBootstrap" && lines.next() != Some("header_up -apikey"))
            || lines.next() != Some("header_up X-Real-IP {remote_host}")
            || lines.next() != Some("header_up -CF-Connecting-IP")
            || ![
                "transport http {",
                "dial_timeout 2s",
                response_header_timeout(group),
                "}",
                "}",
            ]
            .into_iter()
            .all(|part| lines.next() == Some(part))
        {
            return Err(BAD);
        }
    }
    if !closed || groups.is_empty() {
        return Err(BAD);
    }
    Ok(groups)
}
