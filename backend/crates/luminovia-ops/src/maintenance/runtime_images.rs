//! Offline comparison of three image inventories. No Compose environment,
//! file descriptors for the staged tree, or access to the Docker socket.
use luminovia_domain::release_image;

use serde::Deserialize;
use std::{
    collections::BTreeMap,
    io::{self, Read},
};

type Inventory = Vec<(String, String)>;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Facts {
    declared: Inventory,
    candidate: Inventory,
    installed: Inventory,
    reviewed: bool,
    removal_accounts: bool,
}

pub(crate) fn run() -> Result<(), &'static str> {
    const MAX: u64 = 1024 * 1024;
    const INVALID: &str = "invalid_runtime_image_inventory";
    let mut bytes = Vec::new();
    io::stdin()
        .lock()
        .take(MAX + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| INVALID)?;
    if bytes.len() as u64 > MAX {
        return Err(INVALID);
    }
    let facts: Facts = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
    let (changed, database, services) = plan(facts)?;
    println!(
        "runtime-images-v1 {} {} {}",
        u8::from(changed),
        u8::from(database),
        services.join(",")
    );
    Ok(())
}

fn map(rows: Inventory) -> Result<BTreeMap<String, String>, &'static str> {
    if rows.is_empty() || rows.len() > 4096 {
        return Err("invalid_image_inventory");
    }
    let mut result = BTreeMap::new();
    for (service, image) in rows {
        if !service
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_lowercase)
            || !service
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err("invalid_image_inventory");
        }
        if !release_image::is_image(&image) || result.insert(service, image).is_some() {
            return Err("runtime_images_must_be_immutable");
        }
    }
    Ok(result)
}

pub(crate) const DISTROLESS_RUNTIME_IMAGE: &str = "gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd";

fn plan(facts: Facts) -> Result<(bool, bool, Vec<String>), &'static str> {
    let Facts {
        declared,
        candidate,
        installed,
        reviewed,
        removal_accounts,
    } = facts;
    let mut declared = map(declared)?;
    let candidate = map(candidate)?;
    let installed = map(installed)?;
    if removal_accounts {
        if declared.contains_key("removal-auth") {
            return Err("runtime_image_manifest_mismatch");
        }
        let runtime = declared
            .get("mail-relay")
            .cloned()
            .unwrap_or_else(|| DISTROLESS_RUNTIME_IMAGE.to_owned());
        declared.insert("removal-auth".to_owned(), runtime);
    }
    if candidate.contains_key("clamav") {
        return Err("retired_runtime_service");
    }
    if candidate != declared {
        return Err("runtime_image_manifest_mismatch");
    }
    let database = candidate.get("db").map(String::as_str).unwrap_or("");
    // map() has already verified the full digest and tag syntax.
    let valid_database = database
        .strip_prefix("supabase/postgres:17.")
        .and_then(|rest| rest.split_once("@sha256:"))
        .is_some_and(|(tag, _)| !tag.is_empty());
    if !valid_database {
        return Err("postgres_major_requires_manual_migration");
    }
    let changed = candidate != installed;
    let mut changed_services = candidate
        .iter()
        .filter_map(|(service, image)| {
            (installed.get(service) != Some(image)).then_some(service.clone())
        })
        .collect::<Vec<_>>();
    // Removed services also require full reconciliation, including a
    // handoff from the functions container to the native gateway.
    changed_services.extend(
        installed
            .keys()
            .filter(|k| !candidate.contains_key(*k))
            .cloned(),
    );
    changed_services.sort_unstable();
    if changed && !reviewed {
        return Err("runtime_change_requires_reviewed_bundle");
    }
    Ok((
        changed,
        candidate.get("db") != installed.get("db"),
        changed_services,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distroless_pin_matches_relay_and_removal_auth_manifests() {
        let relay = include_str!("native-relay.yml");
        let removal =
            include_str!("../../../../../deploy/hostinger/finance/native-removal-auth.yml");
        let expected_line = format!("image: {DISTROLESS_RUNTIME_IMAGE}");
        assert!(relay.lines().any(|line| line.trim() == expected_line));
        assert!(removal.lines().any(|line| line.trim() == expected_line));
    }

    #[test]
    fn removal_auth_uses_mail_relay_or_distroless_never_api_gw() {
        let h1 = "a".repeat(64);
        let h2 = "b".repeat(64);
        let db = format!("supabase/postgres:17.4.0@sha256:{h1}");
        let gw = format!("caddy:2-alpine@sha256:{h1}");
        let relay = format!("gcr.io/distroless/cc-debian13:nonroot@sha256:{h2}");

        let declared_no_relay = vec![
            ("db".to_owned(), db.clone()),
            ("api-gw".to_owned(), gw.clone()),
        ];
        let mut candidate_distroless = declared_no_relay.clone();
        candidate_distroless.push((
            "removal-auth".to_owned(),
            DISTROLESS_RUNTIME_IMAGE.to_owned(),
        ));
        assert_eq!(
            plan(Facts {
                declared: declared_no_relay.clone(),
                candidate: candidate_distroless.clone(),
                installed: candidate_distroless,
                reviewed: false,
                removal_accounts: true,
            }),
            Ok((false, false, vec![]))
        );

        let mut candidate_gw = declared_no_relay.clone();
        candidate_gw.push(("removal-auth".to_owned(), gw.clone()));
        assert_eq!(
            plan(Facts {
                declared: declared_no_relay,
                candidate: candidate_gw.clone(),
                installed: candidate_gw,
                reviewed: false,
                removal_accounts: true,
            }),
            Err("runtime_image_manifest_mismatch")
        );

        let declared_with_relay = vec![
            ("db".to_owned(), db),
            ("api-gw".to_owned(), gw.clone()),
            ("mail-relay".to_owned(), relay.clone()),
        ];
        let mut candidate_relay = declared_with_relay.clone();
        candidate_relay.push(("removal-auth".to_owned(), relay));
        assert_eq!(
            plan(Facts {
                declared: declared_with_relay.clone(),
                candidate: candidate_relay.clone(),
                installed: candidate_relay,
                reviewed: false,
                removal_accounts: true,
            }),
            Ok((false, false, vec![]))
        );

        let mut wrong_with_relay = declared_with_relay.clone();
        wrong_with_relay.push(("removal-auth".to_owned(), gw));
        assert_eq!(
            plan(Facts {
                declared: declared_with_relay,
                candidate: wrong_with_relay.clone(),
                installed: wrong_with_relay,
                reviewed: false,
                removal_accounts: true,
            }),
            Err("runtime_image_manifest_mismatch")
        );
    }
}
