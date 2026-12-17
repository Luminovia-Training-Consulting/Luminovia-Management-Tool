//! Offline reader installation only. Previous query text must never be executable.
//! SHA-256 over unmodified UTF-8 bytes from the 5fd07786 reader allowlists.
//! Retire a pin only after every consumer of its projection is upgraded.
use std::io;

const PREVIOUS: &[(&str, &[&str])] = &[
    (
        "academy_archive_sessions",
        &["d9a0f873b9ab87cf22accb8b10557bbd4014b0ef28c6516d09bc8a4b6e899126"],
    ),
    (
        "target_course_times",
        &["4992ea973a705b2e3920eb9a5e31c4d03645491ad67abfd2eb0c115a913cc4c1"],
    ),
    (
        "reader_release_session_times",
        &["710053e926513106f3278cf6dafce6643dcc441626c7e5ad5e24e98a514f67d4"],
    ),
    (
        "release_session_times",
        &["40a5c26b9d9d7dd61fd79955a69b097bbb28c9e5cd07df1a39e0108bc202a534"],
    ),
    (
        "swap_job_times",
        &["6e850dacb278c13cda9dbe4d6eaa7313be8770535218f962abe0345ab66c9de3"],
    ),
    (
        "library_offer_slots",
        &["5e3795c61a66135b7640d1006dc961877d3d7c339d1d4d301c5d67c99df84684"],
    ),
    (
        "analytics_job_times",
        &[
            "28a284b41c3f6fd0f293710260c343e271e8f305732c90043aa9e3f463120ffe",
            "16841ae0c4a201686ba12581ec1162fa33f939047b05e43775ccfc725223ed14",
        ],
    ),
    (
        "control_job_times",
        &[
            "06d001d0de2ee4668b31b94d67d1fae954f5350e5061862b27e7e461dcb01633",
            "04ca2ef02c4ff893d185f04599e471539563e997aead154e3c284941ef068994",
        ],
    ),
    (
        "analytics_revisions",
        &["2aa306a346510663a7c6cbbdc8a97b010f8207a98c9d0afc379fbcd2ee5b5928"],
    ),
    (
        "analytics_terms",
        &["be7801221a0158a31f3ac6cc70018ca28e2138f136613ffe7d18bc55eb12ce6e"],
    ),
    (
        "intake_detachment",
        &["e969a74b5200f373701bb89e1591a0a4f10fdb49e65d94c311edf1d707bc31c1"],
    ),
    (
        "organisation_course_claims",
        &[
            "3022a877ff05d2155288693893ac25e5265395117a45d44e81263a7f909c039f",
            "5bf4df29562f4e05bfd0011b4658c2d6414059d12c94d30a59656c299a559915",
        ],
    ),
    (
        "organisation_course_claim_times",
        &["5bf4df29562f4e05bfd0011b4658c2d6414059d12c94d30a59656c299a559915"],
    ),
    (
        "correction_active_assignment_sessions",
        &["490023d513401f1813e34be50bc609112481915c4911d5c5fc0d4b95bf291744"],
    ),
    (
        "block_offer_slots",
        &["bb629b59081c11f48e63fad5167ec809883969c1b9caeb092b5b2d049aedcf90"],
    ),
    (
        "block_prior_windows",
        &["5be70b290562994ac4cb89e77952d3913a628a2e2d9d6803c815b44a8088493a"],
    ),
    (
        "grading_attempt_history",
        &[
            "72989d174513c575fe424914994cdde745b41575fd5fd7f5117e2a121b22b7e1",
            "ebee2c59eb9340b03d5dc15542c475b3f730425dbce2702648625b3fbfb55674",
        ],
    ),
    (
        "paths_attempt_history",
        &[
            "511fe345a2ab77664de110f894cde15bebbf55d0c6b5593ff566b31d63ff3933",
            "11650801a54acabfa47a47de8b1cca7f0122bad13c4a8b7acad4cd6ca3b5e678",
        ],
    ),
    (
        "materials_source_versions",
        &["3fc9a9b55fc95e4caec15a012987a710c553adfedfab5f4cea7f0e55066f1c41"],
    ),
    (
        "materials_source_payload",
        &["187c1fc00af55c3dc2f5fbdacfb8e73c5ae09d1798f3a19e33cd3c39c69d36cd"],
    ),
    (
        "notice_removal_details",
        &["4f3895696f6c2e9f977e203c528dfa8418955e76a920308c2c428d25eb216af6"],
    ),
    (
        "reconcile_versions",
        &["a58a64c7613803024c9653df8d1d722795474e3d5dfb053005247a8a8574d67f"],
    ),
    (
        "reconcile_prices",
        &["34198b77e5fabcc033142b9d28587edbd9c67c56f6ecf2982023879eed36dd7f"],
    ),
    (
        "reconcile_terms",
        &["07374b5369a8bfb4b7429096c3a56829ee76b3397512f1d3ae1a8882402bfbbe"],
    ),
    (
        "reconcile_gross",
        &["07374b5369a8bfb4b7429096c3a56829ee76b3397512f1d3ae1a8882402bfbbe"],
    ),
    (
        "learning_grade_history",
        &[
            "71d7a5ea4bad4aa6e4d69c734db1041ea16efcedd047049d17e5684cc9601214",
            "a86e5c351ba5b0faeb49ff5f5c946f8bc606c7364190aaca55696dca5dce8869",
        ],
    ),
    (
        "learning_submission_history",
        &[
            "2db42415fc2d487c0401b87ec7cf1979f31e6618c496c59c2889b4caae8d4ec6",
            "5af99dd957b16df58e58fd5258bfee4386bdf9a86f1490f652f1c32eeefc2b07",
        ],
    ),
    (
        "learning_pin_numbers",
        &["1284afe172d3c2d4a58115031485c0a0f49c8c8ff27ba53982c41c6c432b1429"],
    ),
    (
        "learning_pinned_decisions",
        &["7208fe0074db2a72ce444206e28da6fc471cd46e1a306c86c783ddd3fe22aa83"],
    ),
    (
        "earning_versions",
        &["a25b16e4e896f7382d6e2dfe8f8ce0b475a330390f224e865db65b7977ae6ff8"],
    ),
    (
        "earning_terms",
        &["76d204f9bbf17aabd2b89b4b5af49d98cca6702c6ba4aa112d57d1b1db2d5929"],
    ),
    (
        "series_versions",
        &[
            "1233bc546fcfa1e9e807e487ceb16848d5bd8db0614cdcdd7fd1be0db35889f2",
            "ae22dbf7f0e7364ae22b66a9ad688250f46c6ce6c9e62c648296c59e635a2e73",
        ],
    ),
    (
        "series_terms",
        &[
            "7f59a60e6fbd5c1f19d181dacfa9d07ffe764d2cf71c8d71335ed9c245b06c3f",
            "a2855e4bae062e4f4fdd71599b649f8c46515baa47107c1d6737c65e48768779",
        ],
    ),
    (
        "correction_versions",
        &["7952386704bb1e19b3de4a36d1b84ebbb9f86a48994f67f45c26b33ad6dd9f5f"],
    ),
    (
        "correction_terms_v2",
        &["c1b7dfaceae4a672b5b519170c17cb04aac02db8c7fd1d253d0650fda3214981"],
    ),
    (
        "change_versions",
        &["5873eb768c9464aeb368337a49701812317af6226ee16c23dd92c391f24f3327"],
    ),
    (
        "change_source_v4",
        &["543a9dde9ff6d88887a137f41d2056b427ebf41cb71080eb4d677506e2c09fb5"],
    ),
];

pub(super) fn predicate(view: &str, current: &[&str]) -> io::Result<Option<String>> {
    let old = PREVIOUS
        .iter()
        .find(|(name, _)| *name == view)
        .map(|(_, pins)| *pins)
        .unwrap_or_default();
    if current.is_empty() {
        if old.is_empty() {
            return Ok(None);
        }
        return Err(io::Error::other(format!(
            "missing current reader signatures for {view}"
        )));
    }
    query_predicate(view, current, old).map(Some)
}

pub(super) fn query_predicate(view: &str, current: &[&str], old: &[&str]) -> io::Result<String> {
    const DELIMITER: &str = "$revision$";
    if current.is_empty()
        || current
            .iter()
            .any(|q| q.is_empty() || q.contains(DELIMITER))
    {
        return Err(io::Error::other(format!(
            "unsafe reader signature for {view}"
        )));
    }
    let list = current.join("$revision$,$revision$");
    let exact = format!(r#"current_query() collate "C" in ($revision${list}$revision$)"#);
    if old.is_empty() {
        return Ok(exact);
    }
    if old
        .iter()
        .any(|s| s.len() != 64 || !s.bytes().all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f')))
    {
        return Err(io::Error::other(format!(
            "invalid historical signature for {view}"
        )));
    }
    let hashes = old.join("','");
    // Keep both branches inside the caller’s authorization gate.
    Ok(format!(
        r#"({exact} or encode(sha256(convert_to(current_query(),'UTF8')),'hex') collate "C" in ('{hashes}'))"#
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_digests_are_only_available_on_their_original_projection() {
        let mut seen = std::collections::BTreeMap::<&str, Vec<&str>>::new();
        let mut views = std::collections::BTreeSet::new();
        for &(name, hashes) in PREVIOUS {
            assert!(views.insert(name));
            let queries = luminovia_backend::invoice_repository::revision_statements(name);
            let expression = predicate(name, queries).unwrap().unwrap();
            assert!(expression.starts_with('(') && expression.ends_with(')'));
            assert!(predicate(name, &[]).is_err());
            for query in queries {
                assert!(expression.contains(query));
            }
            for hash in hashes {
                seen.entry(hash).or_default().push(name);
                assert!(expression.contains(hash));
            }
            for &(other, other_hashes) in PREVIOUS {
                if other != name {
                    for hash in other_hashes {
                        assert_eq!(expression.contains(hash), hashes.contains(hash));
                    }
                }
            }
        }
        // Only these two historical statements cross projection boundaries.
        let shared: std::collections::BTreeSet<_> = seen
            .values()
            .filter(|names| names.len() > 1)
            .cloned()
            .collect();
        assert_eq!(
            shared,
            std::collections::BTreeSet::from([
                vec![
                    "organisation_course_claims",
                    "organisation_course_claim_times"
                ],
                vec!["reconcile_terms", "reconcile_gross"],
            ])
        );
        assert_eq!(seen.values().filter(|names| names.len() > 1).count(), 2);
        assert_eq!(seen.len(), 44);
    }
    #[test]
    fn ordinary_guards_are_unchanged_and_reject_delimiter_collisions() {
        assert_eq!(predicate("other", &[]).unwrap(), None);
        assert!(predicate("other", &["broken$revision$"]).is_err());
        assert_eq!(
            predicate("other", &["a", "b"]).unwrap().unwrap(),
            r#"current_query() collate "C" in ($revision$a$revision$,$revision$b$revision$)"#
        );
    }
}

// Old fee reads cannot distinguish a zero internal fee from an amendment.
// Only grant the complete input shape consumed by the Rust resolver.
#[test]
fn discovery_fee_inputs_require_current_bound_queries() {
    for name in ["discovery_owned_amounts", "discovery_revision_fee"] {
        let current = luminovia_backend::invoice_repository::revision_statements(name);
        assert!(current.iter().all(|q| q.contains("internal_total")));
        let guard = predicate(name, current).unwrap().unwrap();
        assert!(!guard.contains("sha256"));
    }
}
