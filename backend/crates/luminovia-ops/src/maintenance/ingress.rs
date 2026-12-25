//! Verify the fixed gateway template supplied in the reviewed release. This
//! deliberately does not evaluate arbitrary Caddy syntax or environment input.
use luminovia_db::invoice_repository::routes;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Read},
};

#[cfg(unix)]
pub(crate) mod sync_routes {
    //! Developer-only regeneration. No database or production services involved.
    use super::{BAD, LIMIT, reference_text, routes_text};
    use std::{
        fs::{self, OpenOptions},
        io::{self, Read, Write},
        os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
        path::{Path, PathBuf},
    };

    #[derive(PartialEq)]
    struct Source {
        path: PathBuf,
        identity: (u64, u64, u32),
        text: String,
    }

    impl Source {
        fn read(path: PathBuf) -> io::Result<Self> {
            if fs::canonicalize(&path)? != path {
                return Err(io::Error::other("unexpected managed path"));
            }
            let file = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(&path)?;
            let meta = file.metadata()?;
            if !meta.is_file() || meta.nlink() != 1 || meta.len() > LIMIT {
                return Err(io::Error::other("unexpected managed file"));
            }
            let mut text = String::new();
            file.take(LIMIT + 1).read_to_string(&mut text)?;
            if text.len() as u64 != meta.len() {
                return Err(io::Error::other("managed file changed"));
            }
            Ok(Self {
                path,
                identity: (meta.dev(), meta.ino(), meta.mode()),
                text,
            })
        }
        fn unchanged(&self) -> io::Result<()> {
            if Self::read(self.path.clone())? != *self {
                return Err(io::Error::other("managed file changed"));
            }
            Ok(())
        }
        fn stage(&self, text: String) -> io::Result<Option<Pending<'_>>> {
            if text.is_empty() || text.len() as u64 > LIMIT {
                return Err(io::Error::other("invalid generated file"));
            }
            if text == self.text {
                return Ok(None);
            }
            let path = self
                .path
                .with_added_extension(format!("{}.tmp", std::process::id()));
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&path)?;
            let pending = Pending {
                source: self,
                temp: Some(path),
            };
            file.write_all(text.as_bytes())?;
            file.set_permissions(fs::Permissions::from_mode(self.identity.2 & 0o777))?;
            file.sync_all()?;
            Ok(Some(pending))
        }
    }

    struct Pending<'a> {
        source: &'a Source,
        temp: Option<PathBuf>,
    }
    impl Drop for Pending<'_> {
        fn drop(&mut self) {
            if let Some(path) = &self.temp {
                let _ = fs::remove_file(path);
            }
        }
    }

    fn sync(root: &Path) -> io::Result<()> {
        let gateway = Source::read(root.join("deploy/hostinger/Caddyfile"))?;
        let docs = Source::read(root.join("docs/NATIVE_API.md"))?;
        // Validate and stage the full set before publishing any individual file.
        let changes = [
            gateway.stage(routes_text(&gateway.text).map_err(io::Error::other)?)?,
            docs.stage(reference_text().map_err(io::Error::other)?)?,
        ];
        for input in [&gateway, &docs] {
            input.unchanged()?;
        }
        for mut change in changes.into_iter().flatten() {
            change.source.unchanged()?;
            fs::rename(
                change.temp.as_ref().ok_or_else(|| io::Error::other(BAD))?,
                &change.source.path,
            )?;
            change.temp = None;
        }
        Ok(())
    }

    pub(crate) fn run() -> Result<(), &'static str> {
        let root = crate::repo_root();
        sync(&root).map_err(|_| "Could not update managed routes. Check the checkout, matcher structure and concurrent changes.")
    }
}
use luminovia_domain::{database_mounts, native_compose, storage_gateway};
use storage_gateway::{BAD, prefix, switches};
const LIMIT: u64 = 512 * 1024;
const BOOTSTRAP: &[&str] = &[
    "/rest/v1/rpc/installation_capabilities",
    "/rest/v1/rpc/portal_access",
    "/rest/v1/rpc/portal_bootstrap",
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
    let post = storage_gateway::posts(&groups);
    if !luminovia_db::portal_route::covered_by(|path| post.contains(path)) {
        return Err(BAD);
    }
    Ok(groups)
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
    validate_native_compose(&raw)?;
    use sha2::{Digest, Sha256};
    println!(
        "native-compose-v1 {} {}",
        luminovia_domain::hex::encode_lower(&Sha256::digest(include_bytes!("native-gateway.yml"))),
        luminovia_domain::hex::encode_lower(&Sha256::digest(include_bytes!(
            "native-mail-admin.yml"
        )))
    );
    Ok(())
}

fn validate_native_compose(raw: &str) -> Result<(), &'static str> {
    verify_relay_text(raw)?;
    database_mounts::check_database_mounts(raw, true).map_err(|_| BAD)?;
    if !native_compose::reviewed_layout(raw) {
        return Err(BAD);
    }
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

fn validate(raw: &str) -> Result<(), &'static str> {
    if storage_gateway::parse(raw)? != expected()? {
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
    document.push_str("See the [API reference](API_REFERENCE.md) for request formats and the [host guide](../deploy/hostinger/README.md) for activation.\n\n");
    let groups = expected()?;
    let functions = storage_gateway::function_routes(&groups)?;
    document.push_str("## Function routes in storage-only mode\n\nThe table groups gateway matchers by the former Edge entry point. The recovery endpoint returns HTTP 410. Use Supabase Auth for password recovery.\n\n| Function | Gateway matchers |\n| --- | --- |\n");
    for (name, matchers) in functions {
        let list = matchers
            .into_iter()
            .map(|m| format!("`{m}`"))
            .collect::<Vec<_>>()
            .join(", ");
        document.push_str(&format!("| `{name}` | {list} |\n"));
    }
    document.push_str("\n## RPC and calendar routes\n\n");
    let mut table = BTreeMap::new();
    for (group, paths) in groups {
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

    const TEMPLATE: &str = include_str!("../../../../../deploy/hostinger/Caddyfile");

    #[test]
    fn native_activation_requires_only_the_four_reviewed_initializers() {
        let base = include_str!("../../../../../deploy/hostinger/selfhost/compose.yml");
        let (_, db) = base.split_once("\n  db:\n").unwrap();
        let (db, _) = db.split_once("    healthcheck:\n").unwrap();
        let db = db
            .lines()
            .filter(|line| {
                !["webhooks.sql", "logs.sql", "pooler.sql"]
                    .iter()
                    .any(|name| line.contains(name))
            })
            .collect::<Vec<_>>()
            .join("\n");
        let native = format!(
            "name: luminovia-supabase\nservices:\n{}  # Transactional source\n  db:\n{db}\n{}      interval: 5s\n  auth:\n  rest:\n  realtime:\n  storage:\n  api-gw:\n  mailpit:\nnetworks:\n  backend:\nvolumes:\n  db-config: null\n",
            include_str!("native-relay.yml"),
            include_str!("native-health.yml")
        );
        assert_eq!(super::validate_native_compose(&native), Ok(()));
        for file in ["webhooks.sql", "logs.sql", "pooler.sql", "extra.sql"] {
            if file != "extra.sql" {
                assert_eq!(
                    super::validate_native_compose(&format!("{native}# {file}\n")),
                    Err(BAD)
                );
            }
            let changed = native.replace("/db/_supabase.sql:", &format!("/db/{file}:"));
            assert_eq!(super::validate_native_compose(&changed), Err(BAD));
        }
    }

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
            ("header_up X-Real-IP {remote_host}", "header_up -X-Real-IP"),
            ("header_up -CF-Connecting-IP", "header_up CF-Connecting-IP"),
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

    #[test]
    fn finance_sockets_set_real_ip_and_strip_cf_header_and_api_specs_return_404() {
        assert_eq!(validate(TEMPLATE), Ok(()));
        let mut finance_blocks = 0usize;
        let mut lines = TEMPLATE.lines().peekable();
        while let Some(line) = lines.next() {
            let trimmed = line.trim();
            if trimmed.starts_with("reverse_proxy ")
                && trimmed.ends_with("unix//srv/.platform-finance.sock {")
            {
                finance_blocks += 1;
                let indent = &line[..line.len() - line.trim_start().len()];
                let closing = format!("{indent}}}");
                let mut saw_real_ip = false;
                let mut saw_strip_cf = false;
                for inner in lines.by_ref() {
                    if inner == closing {
                        break;
                    }
                    let t = inner.trim();
                    if t == "header_up X-Real-IP {remote_host}" {
                        saw_real_ip = true;
                    } else if t == "header_up -CF-Connecting-IP" {
                        saw_strip_cf = true;
                    }
                }
                assert!(saw_real_ip, "missing X-Real-IP override in {trimmed}");
                assert!(saw_strip_cf, "missing CF-Connecting-IP strip in {trimmed}");
            }
        }
        assert_eq!(finance_blocks, 21);

        let api_specs_marker = "@apiSpecs path /api/openapi.json /api/explorer.json";
        let (_, tail) = TEMPLATE.split_once(api_specs_marker).unwrap();
        let (block, _) = tail.split_once("# Preserve SPA deep links").unwrap();
        assert!(block.contains(r#"header Cache-Control "no-store""#));
        assert!(block.contains(r#"header X-Content-Type-Options "nosniff""#));
        assert!(block.contains("try_files {path} =404"));
        assert!(block.contains("file_server"));
        assert!(
            block.find("try_files {path} =404").unwrap()
                > block.find(r#"header Cache-Control "no-store""#).unwrap()
        );
    }
}
