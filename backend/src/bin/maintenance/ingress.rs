//! Verify the fixed gateway template supplied in the reviewed release. This
//! deliberately does not evaluate arbitrary Caddy syntax or environment input.
use luminovia_backend::invoice_repository::routes;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Read},
};

#[cfg(all(unix, feature = "revamp-tools"))]
#[path = "sync_routes.rs"]
pub(crate) mod sync_routes;

const BAD: &str = "native route inventory mismatch";
const LIMIT: u64 = 512 * 1024;
const BOOTSTRAP: &[&str] = &[
    "/rest/v1/rpc/installation_capabilities",
    "/rest/v1/rpc/portal_access",
    "/rest/v1/rpc/get_my_permissions",
    "/rest/v1/rpc/academy_public_branding",
    "/rest/v1/rpc/academy_public_logo",
    "/rest/v1/rpc/academy_pwa_icon",
    "/rest/v1/rpc/academy_public_brand_links",
];
const MAIL: &str = "/rest/v1/rpc/mail_delivery_failures";
fn expected() -> Result<BTreeMap<&'static str, BTreeSet<&'static str>>, &'static str> {
    let mut groups = BTreeMap::<_, BTreeSet<_>>::new();
    for &path in routes::all() {
        groups
            .entry(routes::gateway(path).ok_or(BAD)?)
            .or_default()
            .insert(path);
    }
    // Clients predating the version headers still send valid editor,
    // template, draft and marketplace commands. Strict hosts must route
    // them to the same authenticated service instead of the final 404.
    let courses = ["rustCourseEditor", "rustInternalImport"]
        .into_iter()
        .map(|group| groups.get(group).ok_or(BAD))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .flat_map(|paths| paths.iter().copied())
        .collect();
    groups.insert("rustStorageCourses", courses);
    for &path in BOOTSTRAP.iter().chain([&MAIL]) {
        if routes::all().binary_search(&path).is_err() {
            return Err(BAD);
        }
    }
    groups
        .entry("rustBootstrap")
        .or_default()
        .extend(BOOTSTRAP.iter().copied());
    groups.entry("rustMailFailures").or_default().insert(MAIL);
    groups
        .entry("rustCalendar")
        .or_default()
        .insert("/functions/v1/calendar-feed");
    let mut post = BTreeSet::new();
    for (name, paths) in &groups {
        if prefix(name)?.iter().any(|rule| {
            rule.strip_prefix("method ")
                .is_some_and(|list| list.split_whitespace().any(|verb| verb == "POST"))
        }) {
            post.extend(paths.iter().copied());
        }
    }
    if !luminovia_backend::portal_route::covered_by(|path| post.contains(path)) {
        return Err(BAD);
    }
    Ok(groups)
}

fn switches(group: &str) -> Result<&'static [&'static str], &'static str> {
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
fn prefix(group: &str) -> Result<Vec<String>, &'static str> {
    let expression = switches(group)?
        .iter()
        .map(|name| format!(r#""{{$PORTAL_RUST_{name}:0}}" == "1""#))
        .collect::<Vec<_>>()
        .join(" && ");
    let mut lines = vec![format!("expression `{expression}`")];
    match group {
        "rustCalendar" => {}
        "rustBootstrap" => lines.push("method GET HEAD POST".into()),
        "rustMailFailures" => lines.push("method GET".into()),
        _ => lines.push("method POST".into()),
    }
    match group {
        "rustInternalImport" => lines.push("header X-Luminovia-Exchange internal-eur-v1".into()),
        "rustCourseEditor" => lines.push("header X-Luminovia-Editor course-v1".into()),
        _ => {}
    }
    Ok(lines)
}

fn input() -> Result<String, &'static str> {
    let mut raw = String::new();
    io::stdin()
        .take(LIMIT + 1)
        .read_to_string(&mut raw)
        .map_err(|_| BAD)?;
    if raw.len() as u64 > LIMIT {
        return Err(BAD);
    }
    Ok(raw)
}

/// Bind the unexpanded release definition to this build. Compose's rendered
/// service is separately checked after environment and overlay resolution.
pub(crate) fn verify_relay() -> Result<(), &'static str> {
    let raw = input()?;
    verify_relay_text(&raw)?;
    println!("native-relay-v1");
    Ok(())
}

fn verify_relay_text(raw: &str) -> Result<(), &'static str> {
    let expected = include_str!("native-relay.yml");
    let (_, tail) = raw.split_once("\n  mail-relay:\n").ok_or(BAD)?;
    let service = expected.strip_prefix("  mail-relay:\n").ok_or(BAD)?;
    let rest = tail.strip_prefix(service).ok_or(BAD)?;
    if tail.contains("\n  mail-relay:\n")
        || !rest.starts_with("  # Transactional source")
        || !rest
            .split_once('\n')
            .is_some_and(|(_, next)| next.starts_with("  db:\n"))
    {
        return Err(BAD);
    }
    Ok(())
}

/// Verify the schema-5 no-Edge selfhost compose file from bounded stdin.
pub(crate) fn verify_native_compose() -> Result<(), &'static str> {
    let raw = input()?;
    verify_relay_text(&raw)?;
    let (_, body) = raw.split_once("\nservices:\n").ok_or(BAD)?;
    let (services, _) = body.split_once("\nnetworks:\n").ok_or(BAD)?;
    let (_, db_tail) = services.split_once("\n  db:\n").ok_or(BAD)?;
    let (db, _) = db_tail.split_once("\n  auth:\n").ok_or(BAD)?;
    let health = include_str!("native-health.yml");
    if db.matches("\n    healthcheck:\n").count() != 1
        || !db.contains(&format!("\n{health}      interval:"))
        || db.contains("psql")
        || db.contains("private.ensure_")
        || db.contains("maintenance.schedule")
    {
        return Err(BAD);
    }
    let services: Vec<_> = services
        .lines()
        .filter_map(|line| {
            let name = line.strip_prefix("  ")?.strip_suffix(':')?;
            (!name.is_empty()
                && name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
            .then_some(name)
        })
        .collect();
    if services
        != [
            "mail-relay",
            "db",
            "auth",
            "rest",
            "realtime",
            "storage",
            "api-gw",
            "mailpit",
        ]
    {
        return Err(BAD);
    }
    for forbidden in [
        "supabase/edge-runtime",
        "deno-cache",
        "/home/deno/",
        "deno.jsonc",
        "functions:",
        "/volumes/functions",
    ] {
        if raw.contains(forbidden) {
            return Err(BAD);
        }
    }
    use sha2::{Digest, Sha256};
    println!(
        "native-compose-v1 {:x} {:x}",
        Sha256::digest(include_bytes!("native-gateway.yml")),
        Sha256::digest(include_bytes!("native-mail-admin.yml"))
    );
    Ok(())
}

/// Preserve the listener's cluster reference without DNS queries or health
/// probes to a service that does not exist on native installations.
pub(crate) fn native_clusters() -> Result<(), &'static str> {
    output(clusters_text(&input()?)?)
}

fn clusters_text(raw: &str) -> Result<String, &'static str> {
    let names: Vec<_> = raw
        .lines()
        .filter_map(|l| l.strip_prefix("    name: "))
        .collect();
    if names != ["auth", "rest", "realtime", "storage", "functions"] {
        return Err(BAD);
    }
    let (head, edge) = raw.split_once("    name: functions\n").ok_or(BAD)?;
    if !edge.contains("address: functions\n") || edge.contains("  - '@type':") {
        return Err(BAD);
    }
    Ok(format!(
        "{head}    name: functions\n    connect_timeout: 5s\n    type: STATIC\n    load_assignment:\n      cluster_name: functions\n      endpoints: []\n"
    ))
}

pub(crate) fn verify() -> Result<(), &'static str> {
    validate(&input()?)?;
    println!("native-ingress-v1");
    Ok(())
}

/// Development code generation. Rewrite path lists only. Keep reviewed
/// methods, feature switches, headers, transport and ordering byte-for-byte.
/// Produce no output at all if another part of a managed matcher changed.
pub(crate) fn render() -> Result<(), &'static str> {
    output(routes_text(&input()?)?)
}

fn routes_text(raw: &str) -> Result<String, &'static str> {
    let mut pending = expected()?;
    let mut generated = String::with_capacity(raw.len());
    let mut group = None;
    for line in raw.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with("@rust") {
            if group.is_some() {
                return Err(BAD);
            }
            group = Some(
                trimmed
                    .strip_prefix('@')
                    .and_then(|name| name.strip_suffix(" {"))
                    .ok_or(BAD)?,
            );
        }
        if trimmed.starts_with("path ")
            && let Some(name) = group.take()
        {
            let entries = pending.remove(name).ok_or(BAD)?;
            generated.push_str(&line[..line.len() - line.trim_start().len()]);
            generated.push_str("path");
            for entry in entries {
                generated.push(' ');
                generated.push_str(entry);
            }
            generated.push_str(if line.ends_with("\r\n") { "\r\n" } else { "\n" });
        } else {
            generated.push_str(line);
        }
    }
    if group.is_some() || !pending.is_empty() || generated.len() as u64 > LIMIT {
        return Err(BAD);
    }
    validate(&generated)?;
    Ok(generated)
}

fn output(generated: String) -> Result<(), &'static str> {
    use std::io::Write;
    io::stdout()
        .lock()
        .write_all(generated.as_bytes())
        .map_err(|_| BAD)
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
response_header_timeout 12s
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
response_header_timeout 12s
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
response_header_timeout 24s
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
header_up -X-Real-IP
header_up -Proxy-Authorization
header_up -X-API-Key
header_up -X-Supabase-Api-Key
header_up -X-Auth-Token
transport http {
dial_timeout 2s
response_header_timeout 35s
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
expression `"{$PORTAL_RUST_PORTAL_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && !{http.request.orig_uri}.matches("^/backend/functions/v1/portal-api/v1/[a-z][a-z0-9_]*([?].*)?$")`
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
@nativeAccountUser {
expression `"{$PORTAL_RUST_PORTAL_INGRESS:0}" == "1" && "{$PORTAL_RUST_STORAGE_ONLY:0}" == "1" && {http.request.orig_uri}.matches("^/backend/functions/v1/accounts/v1/(me|roles|users|users/[0-9a-fA-F-]+/(roles|status|organisations/[0-9a-fA-F-]+))([?].*)?$")`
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
header_up -X-Real-IP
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

fn validate(raw: &str) -> Result<(), &'static str> {
    let mut pending = expected()?;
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
                || !pending.is_empty()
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
        let mut paths = pending.remove(group).ok_or(BAD)?;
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
            if !paths.remove(endpoint) {
                return Err(BAD);
            }
        }
        let proxy = format!("reverse_proxy @{group} unix//srv/.platform-finance.sock {{");
        if !paths.is_empty() || lines.next() != Some("}") || lines.next() != Some(proxy.as_str()) {
            return Err(BAD);
        }
        if group == "rustCalendar" && lines.next() != Some("header_up -Authorization") {
            return Err(BAD);
        }
        if lines.next() != Some("header_up -Cookie")
            || lines.next() != Some("header_up -Referer")
            || (group != "rustBootstrap" && lines.next() != Some("header_up -apikey"))
            || ![
                "transport http {",
                "dial_timeout 2s",
                "response_header_timeout 12s",
                "}",
                "}",
            ]
            .into_iter()
            .all(|part| lines.next() == Some(part))
        {
            return Err(BAD);
        }
    }
    if !closed || !pending.is_empty() {
        return Err(BAD);
    }
    Ok(())
}

/// Generate the deployed matcher reference without a database connection.
/// A path can legitimately have more than one gateway (e.g. old editors).
pub(crate) fn reference() -> Result<(), &'static str> {
    output(reference_text()?)
}

fn reference_text() -> Result<String, &'static str> {
    let mut document = String::new();
    document.push_str("# Native API gateway\n\n");
    document.push_str("Generated by `luminovia-maintenance --render-storage-reference` from the Rust request registry. Paths are relative to the backend base URL. A registered route still requires its configured services, authentication and permissions. Multiple rows for one path describe alternative gateway matchers.\n\n");
    document.push_str(&format!(
        "The registry contains {} distinct RPC paths. The calendar feed uses its own URL. In storage-only mode, `PORTAL_RUST_INTEGRATION_INGRESS=1` routes GET `/functions/v1/company-integration`, GET `/functions/v1/company-integration/participation` and POST `/functions/v1/company-integration/enrolments` to the integration worker. In storage-only mode, PORTAL_RUST_WEBSITE_INGRESS=1 directs /functions/v1/website-enquiries to the dedicated Rust listener, which accepts only POST. In storage-only mode, GET and HEAD requests to `/functions/v1/files` with `mode=academy-pwa-manifest` or `mode=academy-pwa-image` use the public Rust asset reader. Uploads and private downloads remain on the authenticated file gateway.\n\n",
        routes::all().len()
    ));
    document.push_str("See the [API reference](../../API_REFERENCE.md) for request formats and the [host guide](native-only-preflight.md) for activation.\n\n");
    let mut table = BTreeMap::new();
    for (group, paths) in expected()? {
        let rules = prefix(group)?;
        let methods = rules
            .iter()
            .find_map(|s| s.strip_prefix("method "))
            .unwrap_or("GET");
        let header = rules
            .iter()
            .find_map(|s| s.strip_prefix("header "))
            .unwrap_or("—");
        let settings = switches(group)?
            .iter()
            .map(|key| format!("`{key}`"))
            .collect::<Vec<_>>();
        for path in paths {
            table.insert(
                (path, group),
                format!(
                    "| `{path}` | {methods} | `{group}` | {} | {header} |\n",
                    settings.join(", ")
                ),
            );
        }
    }
    document.push_str("Each switch uses the `PORTAL_RUST_` prefix. All switches in a row must be enabled together.\n\n| Path | Methods | Matcher | Switches | Required routing header |\n| --- | --- | --- | --- | --- |\n");
    for row in table.values() {
        document.push_str(row);
    }
    Ok(document)
}

#[cfg(test)]
mod tests {
    use super::{BAD, validate};

    const TEMPLATE: &str = include_str!("../../../../deploy/hostinger/Caddyfile");

    #[test]
    fn recovery_ingress_requires_the_exact_guard_and_header_policy() {
        assert_eq!(validate(TEMPLATE), Ok(()));

        let (before, recovery_and_after) = TEMPLATE.split_once("@recoveryIngress {").unwrap();
        let (recovery, after) = recovery_and_after.split_once("@rustCalendar {").unwrap();
        let recovery = format!("@recoveryIngress {{{recovery}");
        for (from, to) in [
            ("method POST OPTIONS", "method POST OPTIONS DELETE"),
            ("path /functions/v1/human-recovery", "path /functions/v1/*"),
            (
                "{http.request.orig_uri}.matches(\"^/backend/functions/v1/human-recovery([?].*)?$\")",
                "{http.request.orig_uri}.matches(\"^/backend/functions/v1/.*$\")",
            ),
            (
                "\"{$PORTAL_API_UPSTREAM:api:8000}\" == \"api:8000\"",
                "\"{$PORTAL_API_UPSTREAM:api:8000}\" == \"api-ingress:8001\"",
            ),
            (
                "\"{$PORTAL_RUST_RECOVERY_INGRESS:0}\" == \"1\"",
                "\"{$PORTAL_RUST_RECOVERY_INGRESS:1}\" == \"1\"",
            ),
            ("header !Authorization", "header Authorization *"),
            ("header !Authorization", ""),
            ("header !apikey", "header apikey *"),
            ("header !apikey", ""),
            ("header !sb-api-key", "header sb-api-key *"),
            ("header !sb-api-key", ""),
            ("header_up -Authorization", "header_up Authorization"),
            ("header_up -apikey", "header_up apikey"),
            ("header_up -Cookie", "header_up Cookie"),
            ("header_up -Referer", "header_up Referer"),
            ("header_up -sb-api-key", "header_up sb-api-key"),
            ("header_down -X-Request-Id", "header_down X-Request-Id"),
        ] {
            let altered_recovery = recovery.replacen(from, to, 1);
            assert_ne!(altered_recovery, recovery);
            let changed = format!("{before}{altered_recovery}@rustCalendar {{{after}");
            assert_eq!(validate(&changed), Err(BAD), "mutation: {from}");
        }

        let duplicate = format!("{TEMPLATE}\n@recoveryIngress {{\n}}\n");
        assert_eq!(validate(&duplicate), Err(BAD));
    }
}
