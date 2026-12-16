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
    const DELIMITER: &str = "$revision$";
    if current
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
        return Ok(Some(exact));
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
    // Both branches must remain inside the dashboard_reader authorization gate.
    Ok(Some(format!(
        r#"({exact} or encode(sha256(convert_to(current_query(),'UTF8')),'hex') collate "C" in ('{hashes}'))"#
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_digests_are_only_available_on_their_original_projection() {
        let mut seen = std::collections::BTreeSet::new();
        for &(name, hashes) in PREVIOUS {
            let queries = luminovia_backend::invoice_repository::revision_statements(name);
            let expression = predicate(name, queries).unwrap().unwrap();
            assert!(expression.starts_with('(') && expression.ends_with(')'));
            assert!(predicate(name, &[]).is_err());
            for query in queries {
                assert!(expression.contains(query));
            }
            for hash in hashes {
                assert!(seen.insert(hash));
                assert!(expression.contains(hash));
            }
            for &(other, other_hashes) in PREVIOUS {
                if other != name {
                    assert!(!other_hashes.iter().any(|h| expression.contains(h)));
                }
            }
        }
        assert_eq!(seen.len(), 12);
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
