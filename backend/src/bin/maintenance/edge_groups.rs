//! Only remove adapters whose ingress and worker handoff is already approved.
//! The installed controller independently pins each sorted path group.
#[path = "../common/delivery_inputs.rs"]
mod delivery_inputs;
use delivery_inputs::DELIVERY;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Read},
};

const INVALID: &str = "invalid_edge_handoff";

pub(crate) fn run() -> Result<(), &'static str> {
    let mut bytes = Vec::new();
    io::stdin()
        .lock()
        .take(4097)
        .read_to_end(&mut bytes)
        .map_err(|_| INVALID)?;
    if bytes.len() > 4096 {
        return Err(INVALID);
    }
    let flags: Vec<&str> = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
    let enabled: BTreeSet<_> = flags.iter().copied().collect();
    let has = |key: &str| enabled.contains(key);
    if enabled.len() != flags.len()
        || has("lti_full") && !has("lti")
        || has("branding") && !has("documents")
        || has("direct_accounts") && !(has("portal") && has("invite"))
        || has("relay") && !(has("delivery") && has("no_edge"))
        || has("no_edge") && !has("all_edge_handlers_native")
        || has("all_edge_handlers_native") && !GROUPS.iter().all(|(k, _)| *k == "no_edge" || has(k))
    {
        return Err(INVALID);
    }
    let groups: BTreeMap<_, _> = GROUPS
        .iter()
        .chain(DELIVERY)
        .copied()
        .filter(|(k, _)| has(k))
        .collect();
    if groups.len() != enabled.len() {
        return Err(INVALID);
    }
    serde_json::to_writer(io::stdout().lock(), &groups).map_err(|_| INVALID)
}

const GROUPS: &[(&str, &[&str])] = &[
    (
        "no_edge",
        &[
            "deploy/hostinger/selfhost/runtime/edge-runtime.d.ts",
            "deploy/hostinger/selfhost/runtime/index.ts",
            "deploy/hostinger/selfhost/runtime/memory-pressure.ts",
            "deploy/hostinger/selfhost/runtime/safe-log.ts",
            "deploy/hostinger/selfhost/runtime/worker-dispatch.mjs",
            "deploy/hostinger/supabase/upstream/volumes/functions/deno.jsonc",
            "supabase/functions/_shared/deno.lock",
            "supabase/functions/course-documents/deno.lock",
        ],
    ),
    (
        "all_edge_handlers_native",
        &[
            "supabase/functions/_shared/auth-admin.ts",
            "supabase/functions/_shared/auth-user.ts",
            "supabase/functions/_shared/bounded-body.ts",
            "supabase/functions/_shared/file-bytes.ts",
            "supabase/functions/_shared/file-evidence.ts",
            "supabase/functions/_shared/gateway.ts",
            "supabase/functions/_shared/invitation-availability.ts",
            "supabase/functions/_shared/invitation-delivery-rejection.ts",
            "supabase/functions/_shared/invitation-input.ts",
            "supabase/functions/_shared/native.ts",
            "supabase/functions/_shared/request-logging.ts",
            "supabase/functions/_shared/service-rpc.ts",
            "supabase/functions/_shared/storage.ts",
        ],
    ),
    (
        "direct_accounts",
        &[
            "supabase/functions/accounts/deletion-result.ts",
            "supabase/functions/accounts/handler.ts",
            "supabase/functions/accounts/index.ts",
            "supabase/functions/accounts/openapi.ts",
        ],
    ),
    (
        "portal",
        &[
            "supabase/functions/portal-api/handler.ts",
            "supabase/functions/portal-api/index.ts",
            "supabase/functions/portal-api/legacy-route.ts",
            "supabase/functions/portal-api/native-route.ts",
        ],
    ),
    (
        "mail_admin",
        &[
            "supabase/functions/mail-admin/handler.ts",
            "supabase/functions/mail-admin/index.ts",
        ],
    ),
    (
        "login",
        &[
            "supabase/functions/human-login/handler.ts",
            "supabase/functions/human-login/index.ts",
            "supabase/functions/human-login/legacy.ts",
        ],
    ),
    (
        "lti",
        &[
            "supabase/functions/learning-lti/advantage-edge.ts",
            "supabase/functions/learning-lti/advantage.ts",
            "supabase/functions/learning-lti/ags.ts",
        ],
    ),
    (
        "branding",
        &[
            "supabase/functions/files/academy-logo.ts",
            "supabase/functions/files/academy-pwa-icon.ts",
            "supabase/functions/files/avatar-download.ts",
            "supabase/functions/files/avatar-validation.ts",
            "supabase/functions/files/clamav.ts",
            "supabase/functions/files/deletion-lease.ts",
            "supabase/functions/files/download-release.ts",
            "supabase/functions/files/file-request.ts",
            "supabase/functions/files/file-validation-receipt.ts",
            "supabase/functions/files/index.ts",
            "supabase/functions/files/job-source.ts",
            "supabase/functions/files/native-evidence.ts",
            "supabase/functions/files/organisation-contract-download.ts",
            "supabase/functions/files/standard-download.ts",
            "supabase/functions/files/upload-input.ts",
            "supabase/functions/files/validation.ts",
        ],
    ),
    (
        "documents",
        &[
            "supabase/functions/course-documents/brand.ts",
            "supabase/functions/course-documents/handler.ts",
            "supabase/functions/course-documents/index.ts",
            "supabase/functions/course-documents/native-pdf.ts",
            "supabase/functions/course-documents/rust-facts.ts",
        ],
    ),
    (
        "lti_full",
        &[
            "supabase/functions/learning-lti/deep-link.ts",
            "supabase/functions/learning-lti/dynamic-registration.ts",
            "supabase/functions/learning-lti/handler.ts",
            "supabase/functions/learning-lti/index.ts",
            "supabase/functions/learning-lti/protocol.ts",
            "supabase/functions/learning-lti/service-claims.ts",
            "supabase/functions/learning-lti/tool-jwt.ts",
        ],
    ),
    (
        "invite",
        &[
            "supabase/functions/invite-lecturer/handler.ts",
            "supabase/functions/invite-lecturer/index.ts",
        ],
    ),
    (
        "integration",
        &["supabase/functions/company-integration/index.ts"],
    ),
    (
        "website",
        &[
            "supabase/functions/website-enquiries/handler.ts",
            "supabase/functions/website-enquiries/index.ts",
            "supabase/functions/website-enquiries/runtime.ts",
        ],
    ),
];
