//! Offline source and ingress parity check. Run from the repository root or backend.
//! Reuse the release parser and the package planner's real retirement lists.
use luminovia_backend::{edge_inputs as edge, native_inputs as native, retired_inputs as retired};
use luminovia_domain::storage_gateway as gateway;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

// Independent expectations prevent simultaneous changes to a template and its
// parser from silently changing the destination of a service.
const ROUTES: &[(&str, &str, &str, &str)] = &[
    (
        "accounts",
        "nativeAccountCreate",
        "invite-lecturer",
        "crates/luminovia-workers/src/worker/invite_http.rs",
    ),
    (
        "accounts",
        "nativeAccountCreatePreflight",
        "invite-lecturer",
        "crates/luminovia-workers/src/worker/invite_http.rs",
    ),
    (
        "accounts",
        "nativeAccountInvites",
        "invite-lecturer",
        "crates/luminovia-workers/src/worker/invite_http.rs",
    ),
    (
        "accounts",
        "nativeAccountOpenApi",
        "platform-finance",
        "crates/luminovia-api/src/finance/portal/mod.rs",
    ),
    (
        "accounts",
        "nativeAccountUser",
        "platform-finance",
        "crates/luminovia-api/src/finance/portal/accounts/mod.rs",
    ),
    (
        "accounts",
        "nativeDeletions",
        "deletions",
        "crates/luminovia-workers/src/worker/deletion_http.rs",
    ),
    (
        "calendar-feed",
        "rustCalendar",
        "platform-finance",
        "crates/luminovia-api/src/calendar/mod.rs",
    ),
    (
        "company-integration",
        "nativeIntegration",
        "company-integration",
        "crates/luminovia-workers/src/worker/company_http.rs",
    ),
    (
        "course-documents",
        "nativeDocuments",
        "documents",
        "crates/luminovia-workers/src/worker/document_http.rs",
    ),
    (
        "files",
        "nativeAcademyRead",
        "platform-finance",
        "crates/luminovia-api/src/finance/mod.rs",
    ),
    (
        "files",
        "nativeBranding",
        "branding",
        "crates/luminovia-workers/src/worker/branding_http.rs",
    ),
    (
        "files",
        "nativeDocumentsDownload",
        "documents",
        "crates/luminovia-workers/src/worker/document_http.rs",
    ),
    (
        "files",
        "nativeFilesPreflight",
        "documents",
        "crates/luminovia-workers/src/worker/document_http.rs",
    ),
    (
        "files",
        "nativeUploads",
        "documents",
        "crates/luminovia-workers/src/worker/document_http.rs",
    ),
    (
        "human-login",
        "nativeLogin",
        "human-login",
        "crates/luminovia-workers/src/worker/login_http.rs",
    ),
    (
        "invite-lecturer",
        "nativeInvite",
        "invite-lecturer",
        "crates/luminovia-workers/src/worker/invite_http.rs",
    ),
    (
        "learning-lti",
        "nativeLti",
        "learning-lti",
        "crates/luminovia-workers/src/worker/lti_http.rs",
    ),
    (
        "learning-lti",
        "nativeLtiFull",
        "learning-lti",
        "crates/luminovia-workers/src/worker/lti_http.rs",
    ),
    (
        "mail-admin",
        "nativeMailAdmin",
        "platform-finance",
        "crates/luminovia-api/src/finance/mail_admin/mod.rs",
    ),
    (
        "portal-api",
        "nativePortal",
        "platform-finance",
        "crates/luminovia-api/src/finance/portal/mod.rs",
    ),
    (
        "portal-api",
        "nativePortalEvents",
        "platform-finance",
        "crates/luminovia-api/src/finance/portal/events.rs",
    ),
    (
        "website-enquiries",
        "nativeWebsite",
        "website-enquiry",
        "crates/luminovia-db/src/website_enquiry_http.rs",
    ),
];
const LEGACY: [&str; 2] = ["calendar-feed", "company-integration"];
fn root() -> PathBuf {
    if Path::new("backend/src").is_dir() {
        PathBuf::from(".")
    } else {
        PathBuf::from("..")
    }
}
fn read(root: &Path, path: &str) -> String {
    fs::read_to_string(root.join(path))
        .unwrap_or_else(|e| panic!("{path}: {e}"))
        .replace("\r\n", "\n")
}
fn scan(root: &Path, dir: &Path, found: &mut BTreeSet<String>) {
    if !dir.exists() {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        panic!("failed to read {}", dir.display());
    };
    for entry in entries {
        let Ok(entry) = entry else {
            panic!("failed to read dir entry in {}", dir.display());
        };
        let path = entry.path();
        let Ok(ty) = entry.file_type() else {
            panic!("failed to inspect {}", path.display());
        };
        if ty.is_dir() {
            scan(root, &path, found);
        } else if ty.is_file()
            && matches!(
                path.extension().and_then(|ext| ext.to_str()),
                Some("ts" | "js" | "mjs" | "mts")
            )
        {
            let Ok(rel) = path.strip_prefix(root) else {
                panic!("path {} outside root {}", path.display(), root.display());
            };
            let Some(file) = rel.to_str() else {
                panic!("non-UTF-8 path {}", rel.display());
            };
            found.insert(file.replace('\\', "/"));
        }
    }
}
fn check_entries(root: &Path, families: &BTreeSet<&str>) {
    let mut remaining = BTreeSet::new();
    scan(root, &root.join("supabase/functions"), &mut remaining);
    assert!(
        remaining.is_empty(),
        "retired Edge function sources still present: {remaining:?}"
    );
    let mut retired_entrypoints = BTreeSet::new();
    for family in families {
        retired_entrypoints.insert(format!("supabase/functions/{family}/index.ts"));
    }
    for name in LEGACY {
        let path = format!("supabase/functions/{name}/legacy.ts");
        assert!(
            retired::HISTORICAL.contains(&path.as_str()),
            "no retirement entry for {path}"
        );
        retired_entrypoints.insert(path);
    }
    let mut baseline: Vec<_> = native::BOOTSTRAP
        .iter()
        .filter(|(name, _)| !native::MIXED_ONLY.contains(name))
        .map(|(name, _)| format!("deploy/hostinger/supabase/upstream/volumes/db/{name}"))
        .collect();
    baseline.extend(
        ["backups/database-queries.json", "Caddyfile", "compose.yml"]
            .map(|p| format!("deploy/hostinger/{p}")),
    );
    let inputs = baseline.iter().map(String::as_str);
    assert!(
        native::inventory(inputs.clone(), Some(true)).is_ok(),
        "positive package control"
    );
    assert!(
        native::inventory(inputs.clone(), None).is_ok(),
        "positive default package control"
    );
    for file in retired_entrypoints {
        assert!(
            retired::HISTORICAL.contains(&file.as_str())
                || edge::GROUPS
                    .iter()
                    .any(|(_, paths)| paths.contains(&file.as_str())),
            "unclassified {file}"
        );
        assert!(
            native::inventory(inputs.clone().chain([file.as_str()]), Some(true)).is_err(),
            "native package accepted {file}"
        );
    }
    let calendar = read(root, "backend/crates/luminovia-api/src/calendar/mod.rs");
    assert!(
        calendar.contains("direct::snapshot(pool, hash)")
            && !calendar.contains("calendar_subscription_snapshot")
    );
    let company = read(
        root,
        "backend/crates/luminovia-db/src/invoice_repository/integration_worker/http.rs",
    );
    assert!(
        company.contains("company_integration::decide_route")
            && !company.contains("integration_course_index")
            && !company.contains("integration_course_operation")
    );
}
fn verify(root: &Path) {
    let caddy = read(root, "deploy/hostinger/Caddyfile");
    let Ok(groups) = gateway::parse(&caddy) else {
        panic!("managed gateway changed");
    };
    let Ok(routes) = gateway::function_routes(&groups) else {
        panic!("failed to extract function routes");
    };
    let mut expected = BTreeMap::<_, BTreeSet<_>>::new();
    for &(family, matcher, socket, source) in ROUTES {
        assert!(expected.entry(family).or_default().insert(matcher));
        let destination = format!("reverse_proxy @{matcher} unix//srv/.{socket}.sock {{");
        assert_eq!(
            caddy.lines().filter(|l| l.trim() == destination).count(),
            1,
            "{matcher}"
        );
        let handler = read(root, &format!("backend/{source}"));
        assert!(
            handler.contains(&format!("/functions/v1/{family}")),
            "missing {family} in {source}"
        );
    }
    let families = expected.keys().copied().collect::<BTreeSet<_>>();
    assert_eq!(families.len(), 11);
    expected.insert("human-recovery", BTreeSet::from(["storageRecovery"]));
    assert_eq!(routes, expected);
    check_entries(root, &families);
    let compose = read(root, "deploy/hostinger/compose.yml");
    for flag in caddy
        .split("{$PORTAL_RUST_")
        .skip(1)
        .filter_map(|s| s.split_once(":0}").map(|p| p.0))
    {
        let key = format!("PORTAL_RUST_{flag}");
        assert!(
            compose
                .lines()
                .any(|l| l.trim() == format!("{key}: ${{{key}:-0}}")
                    || l.trim() == format!("{key}: ${{{key}-0}}")),
            "missing {key}"
        );
    }
    let overlay = read(root, "deploy/hostinger/selfhost/compose.native.yml");
    assert!(
        overlay.contains("./caddy/Caddyfile:/etc/caddy/Caddyfile:ro")
            && (!overlay.contains("  functions:")
                || overlay.contains("  functions:\n    profiles:\n      - deno\n"))
    );
    let caddyfile = read(root, "deploy/hostinger/selfhost/caddy/Caddyfile");
    assert!(
        caddyfile.contains("@protected")
            && caddyfile.contains("respond 404")
            && !caddyfile.contains("functions:9000")
    );
    let reference = read(root, "docs/NATIVE_API.md");
    for (family, matchers) in routes {
        let list = matchers
            .iter()
            .map(|m| format!("\x60{m}\x60"))
            .collect::<Vec<_>>()
            .join(", ");
        assert!(
            reference
                .lines()
                .any(|l| l == format!("| \x60{family}\x60 | {list} |")),
            "reference mismatch: {family}"
        );
    }
    println!(
        "11 native families, {} socket matchers, retired Deno listeners, recovery 410, NO_EDGE 404, {} unversioned POST paths",
        ROUTES.len(),
        gateway::posts(&groups).len()
    );
}
fn main() {
    verify(&root());
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checkout_matches_native_route_contract() {
        verify(&root());
    }
    #[test]
    fn every_socket_handoff_is_required() {
        let caddy = read(&root(), "deploy/hostinger/Caddyfile");
        for &(_, matcher, socket, _) in ROUTES {
            let line = format!("reverse_proxy @{matcher} unix//srv/.{socket}.sock");
            assert!(
                gateway::parse(&caddy.replacen(&line, "reverse_proxy @fallback api:8000", 1))
                    .is_err(),
                "{matcher}"
            );
        }
    }
    #[test]
    fn missing_denials_and_relaxed_recovery_are_rejected() {
        let caddy = read(&root(), "deploy/hostinger/Caddyfile");
        for rule in [
            "respond @noEdgeFunctions 404",
            "respond @strictUnavailable 404",
            "respond @storageMutation 405",
            "respond @storageRecovery",
            "header_up -Authorization",
        ] {
            let changed = caddy.replace(rule, "# removed");
            assert_ne!(changed, caddy);
            assert!(gateway::parse(&changed).is_err(), "{rule}");
        }
    }
}

// Exercise the same dependency-free decision code the two live Rust
// handlers call, including their legacy characterization suites.
#[cfg(test)]
use luminovia_domain::{calendar_feed, company_integration};

#[cfg(test)]
mod legacy_routes {
    use super::{
        BTreeSet,
        company_integration::{Method, Operation, RouteDecision, decide_route},
        read, root, scan,
    };

    #[test]
    fn both_legacy_bindings_are_retired_in_favor_of_native_rust_handlers() {
        let root = root();
        for (name, old_operations, target, required) in [
            (
                "calendar-feed",
                &["calendar_subscription_snapshot"][..],
                "backend/crates/luminovia-api/src/calendar/mod.rs",
                "direct::snapshot(pool, hash)",
            ),
            (
                "company-integration",
                &["integration_course_index", "integration_course_operation"][..],
                "backend/crates/luminovia-db/src/invoice_repository/integration_worker/http.rs",
                "company_integration::decide_route",
            ),
        ] {
            let mut remaining = BTreeSet::new();
            scan(
                &root,
                &root.join(format!("supabase/functions/{name}")),
                &mut remaining,
            );
            assert!(
                remaining.is_empty(),
                "legacy edge scripts remain: {remaining:?}"
            );
            let rust = read(&root, target);
            assert!(rust.contains(required));
            for op in old_operations {
                assert!(!rust.contains(op));
            }
        }
    }

    #[test]
    fn private_feed_matches_legacy_wire_properties() {
        use super::calendar_feed::{Event, EventKind, Snapshot, render, same_facts};
        let private = Event {
            id: "c07c53ca-88d7-4609-ac99-d8413c200667",
            kind: EventKind::Private,
            title: "Fictional private event",
            time_zone: "Europe/Berlin",
            starts_at: "2026-10-25T00:30:00Z",
            ends_at: "2026-10-25T01:30:00Z",
            starts_ms: 1_792_888_200_000,
            ends_ms: 1_792_891_800_000,
        };
        let original = Snapshot {
            label: "Subscribed calendar",
            items: &[private],
        };
        let changed = Snapshot {
            items: &[Event {
                kind: EventKind::Assignment,
                ..private
            }],
            ..original
        };
        assert!(!same_facts(original, changed));
        let rendered = render(original, 0).unwrap();
        for property in [
            "BEGIN:VCALENDAR",
            "VERSION:2.0",
            "CLASS:PRIVATE",
            "TRANSP:OPAQUE",
            "REFRESH-INTERVAL;VALUE=DURATION:PT1H",
            "DTSTART:20261025T003000Z",
            "DTEND:20261025T013000Z",
            "X-LUMINOVIA-TIME-ZONE:Europe/Berlin",
        ] {
            assert!(
                rendered.lines().any(|line| line == property),
                "missing wire property {property}"
            );
        }
        assert!(
            rendered.contains("UID:private.c07c53ca-88d7-4609-ac99-d8413c200667@luminovia.org")
        );
        assert!(!rendered.contains("ORGANIZER") && !rendered.contains("METHOD:PUBLISH"));
    }
    #[test]
    fn integration_result_codes_agree_with_the_legacy_contract() {
        use super::company_integration::{RequestError, ResultStatus::*, map_result};
        for (result, code, error) in [
            (NotFound, 404, "not_found"),
            (Conflict, 409, "enrolment_unavailable"),
            (InvalidRequest, 400, "invalid_request"),
            (Denied, 401, "invalid_credential"),
            (RateLimited, 429, "rate_limited"),
            (Outage, 503, "integration_unavailable"),
        ] {
            let status = map_result(result);
            assert_eq!(status.http, code);
            assert_eq!(status.error, Some(error));
            assert_eq!(status.retry_after, (code == 429).then_some("60"));
        }
        let ok = map_result(Ok);
        assert_eq!(ok.http, 200);
        assert_eq!(ok.error, None);
        assert_eq!(ok.retry_after, None);
        assert_eq!(RequestError::InvalidQuery.response_status().http, 400);
        assert_eq!(
            RequestError::InvalidQuery.response_status().error,
            Some("invalid_query")
        );
        assert_eq!(RequestError::InvalidRequest.response_status().http, 400);
        assert_eq!(
            RequestError::InvalidRequest.response_status().error,
            Some("invalid_request")
        );
    }

    #[test]
    fn integration_public_and_legacy_aliases_choose_the_same_operation() {
        for path in ["/functions/v1/company-integration", "/company-integration"] {
            for (suffix, verb, op) in [
                ("", Method::Get, Operation::Courses),
                ("/participation", Method::Get, Operation::Report),
                ("/enrolments", Method::Post, Operation::Enrol),
            ] {
                let route = format!("{path}{suffix}");
                assert_eq!(
                    decide_route(&route, verb, false, true),
                    RouteDecision::Authenticate(op)
                );
                assert_eq!(
                    decide_route(&route, verb, true, true),
                    RouteDecision::BrowserOriginDenied
                );
                assert_eq!(
                    decide_route(&route, Method::Other, true, true),
                    RouteDecision::MethodNotAllowed {
                        allow: if verb == Method::Post { "POST" } else { "GET" }
                    }
                );
                assert_eq!(
                    decide_route(&format!("{route}/extra"), verb, false, true),
                    RouteDecision::NotFound
                );
            }
        }
    }
}
